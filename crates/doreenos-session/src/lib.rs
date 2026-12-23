//! DoreenOS session: the async loop between the game link and the rest of DoreenOS.
#![warn(missing_docs)]

/// The action gate: checks each press from a paired device and fires its game action.
pub mod gate;
/// Answers a device's Logbook page.
pub mod logbook;
/// Saves the session journal on the PC between restarts.
pub mod store;

pub use store::JournalStore;

use doreenos_core::builder::{IGNORED_BY_GAME, build_with, contract};
use doreenos_core::context::Context;
use doreenos_core::derive::{Deriver, Whereabouts};
use doreenos_core::device_page::DevicePage;
use doreenos_core::downed::{DownedTracker, Life};
use doreenos_core::journal::Journal;
use doreenos_core::layout::Layouts;
use doreenos_core::protocol::{View, Views};
use doreenos_core::resolver::{Connection, ModeResolver, ResolverInput};
use doreenos_core::snapshot::{QuantumState, Snapshot};
use doreenos_core::takeover::{Takeover, TakeoverTracker};
use doreenos_core::view::{PageView, Panel};
use doreenos_link::input::Choice;
use sc_telemetry_client::{ConnectionStatus, LifeEvent, Receivers};
use sc_telemetry_proto::v1::{TelemetryStreamResponse, TriggerableAction};
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tracing::info;

/// Runs the game loop: every 50 ms (20 Hz) it reads the SDK channels, asks the resolver which
/// page fits, fills every page a device shows from its layout, and publishes new [`Views`] only
/// when something a device shows changed: page, pin, game state or any formatted text (that view's
/// `rev` goes up by one).
///
/// `choices` carries what the player picks on a device: a page to pin there, or auto. It changes
/// only that device (see [`DevicePage`]) and holds until the session ends, also while the device
/// is away. The volatile cargo timer comes the same way, but all devices share it.
///
/// Stops when every receiver of `views` is gone.
pub async fn run(
    receivers: Receivers,
    mut resolver: ModeResolver,
    layouts: watch::Receiver<Layouts>,
    views: watch::Sender<Views>,
    mut choices: mpsc::Receiver<Choice>,
    store: JournalStore,
) {
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    let mut deaths = DownedTracker::default();
    let mut deriver = Deriver::default();
    deriver.restore(open_journal(&store, unix_ms()));
    let logbook = store.clone();
    tokio::task::spawn_blocking(move || logbook.prune_logbook(unix_ms()));
    let mut unsaved = false;
    let mut saving: Option<JoinHandle<()>> = None;
    let mut last_save = Instant::now();
    let mut signs_logged = 0;
    let mut guns_logged = Guns::new();
    let mut takeovers = TakeoverTracker::default();
    let mut takeover = Takeover::default();
    // Every device that pinned a page since the start. The others follow auto.
    let mut own_pages: BTreeMap<u32, DevicePage> = BTreeMap::new();
    // Only events from now on: an old death must not mark a new session as downed.
    let mut life_seq = receivers.life.borrow().seq;

    while !views.is_closed() {
        tick.tick().await;

        let connection = match *receivers.status.borrow() {
            ConnectionStatus::Connected => Connection::Connected,
            _ => Connection::NotConnected,
        };
        let frame = receivers.frames.borrow().clone();
        let snapshot = frame.as_ref().map(Snapshot::from_frame).unwrap_or_default();

        let now = Instant::now();
        let life = *receivers.life.borrow();
        if life.seq != life_seq {
            life_seq = life.seq;
            match life.last {
                Some(LifeEvent::Died) => deaths.on_event(Life::Died, &snapshot, now),
                Some(LifeEvent::Revived) => deaths.on_event(Life::Revived, &snapshot, now),
                None => {}
            }
        }
        let downed = deaths.is_downed(&snapshot, now);

        let input = ResolverInput {
            connection,
            downed,
            snapshot: &snapshot,
        };
        let wall = unix_ms();
        while let Ok(choice) = choices.try_recv() {
            match choice {
                Choice::Page(choice) => own_pages
                    .entry(choice.device)
                    .or_default()
                    .choose(choice.page),
                Choice::VolatileTimer(run) => deriver.run_volatile_timer(run, wall),
            }
        }
        let auto = resolver.update(&input, now);
        // What opened Combat, once per kind and fight: the way to see which signals a ship sends.
        let signs = resolver.fight_signs();
        if signs.len() != signs_logged {
            signs_logged = signs.len();
            if !signs.is_empty() {
                info!(?signs, "fight");
            }
        }
        let live = connection == Connection::Connected;
        let live_frame = frame.as_ref().filter(|_| live);
        log_guns(&mut guns_logged, live_frame);
        deriver.update(live_frame, &snapshot, now, wall);
        if live_frame.is_some() {
            deriver.note_downed(downed, &place(live_frame), wall);
            deriver.note_eva(auto == Context::Eva, wall);
        }
        let derived = deriver.values();
        let before = takeover;
        takeover = takeovers.update(&input, live_frame, &resolver, &derived, now, wall);
        log_takeover(&before, &takeover);
        let contract = receivers
            .contract
            .borrow()
            .current()
            .filter(|_| live)
            .and_then(|c| c.details.as_deref())
            .map(contract);
        if live {
            deriver.note_contract(contract.as_ref(), wall);
        }

        let volatile = deriver.journal().volatile_at(wall);
        let quantum = snapshot.vehicle.as_ref().and_then(|v| v.quantum);
        let traveling = live && quantum == Some(QuantumState::Traveling);
        // Each page is filled once, however many devices show it.
        let mut filled: HashMap<Context, PageView> = HashMap::new();
        let mut view_for = |own: DevicePage| {
            let page = own.shown(auto);
            let content = filled.entry(page).or_insert_with(|| {
                // The newest layouts: a saved override shows on the next tick (hot reload).
                let mut content = build_with(live_frame, layouts.borrow().get(page), &derived);
                content.summary = deriver.summary(wall);
                content.contract.clone_from(&contract);
                if live {
                    mark_pressable(&mut content, receivers.actions.borrow().as_deref());
                }
                content
            });
            View {
                rev: 0, // `show` counts it
                page,
                pinned: own.is_pinned(auto),
                pin: own.pin(),
                auto,
                game: connection,
                traveling,
                missile: takeover.missile,
                critical: takeover.critical_on(page).to_vec(),
                volatile,
                content: content.clone(),
            }
        };
        let auto_view = view_for(DevicePage::default());
        let own_views: Vec<(u32, View)> = own_pages
            .iter()
            .map(|(device, own)| (*device, view_for(*own)))
            .collect();
        let whereabouts = live_frame.map(Whereabouts::of).unwrap_or_default();

        // Save at once when something was logged, else every 30 s while the game is up
        // (totals tick all the time). One save at a time, so an older one never lands last.
        let due = live && now.duration_since(last_save) >= SAVE_EVERY;
        unsaved |= deriver.take_changed() || due;
        if unsaved && saving.as_ref().is_none_or(JoinHandle::is_finished) {
            unsaved = false;
            last_save = now;
            let (store, journal) = (store.clone(), deriver.journal().clone());
            saving = Some(tokio::task::spawn_blocking(move || store.save(&journal)));
        }

        views.send_if_modified(|views| {
            let mut changed = views.whereabouts != whereabouts;
            views.whereabouts = whereabouts;
            for (device, view) in own_views {
                // A device's first own view counts on from the one it saw until now.
                let shown = views.devices.entry(device);
                changed |= show(shown.or_insert_with(|| views.auto.clone()), view);
            }
            changed | show(&mut views.auto, auto_view)
        });
    }
}

/// Puts `next` in place of `view` and counts `rev` up, if a device would see a difference.
fn show(view: &mut View, next: View) -> bool {
    let next = View {
        rev: view.rev,
        ..next
    };
    if *view == next {
        return false;
    }
    *view = next;
    view.rev += 1;
    true
}

/// Logs each new warning once: the way to see in the game how the missile lamp and the oxygen
/// value behave.
fn log_takeover(before: &Takeover, now: &Takeover) {
    match (before.missile, now.missile) {
        (a, Some(b)) if a != Some(b) => info!("missile warning on"),
        (Some(_), None) => info!("missile warning off"),
        _ => {}
    }
    for low in &now.critical {
        if !before
            .critical
            .iter()
            .any(|b| b.id == low.id && b.at == low.at)
        {
            info!(what = %low.id, percent = %low.text, "critically low");
        }
    }
}

/// How many guns a ship has of each name, exactly as the game sends the names.
type Guns = BTreeMap<String, usize>;

fn guns(frame: &TelemetryStreamResponse) -> Guns {
    let mut guns = Guns::new();
    for gun in frame.weapons.iter().flat_map(|w| &w.weapons) {
        *guns.entry(gun.name.clone()).or_default() += 1;
    }
    guns
}

/// Logs the ship's guns once each time the list changes, not when one is merely ready or not: the
/// way to see the names the game sends. Being without guns for a while (out of the seat) is no change.
fn log_guns(logged: &mut Guns, frame: Option<&TelemetryStreamResponse>) {
    let Some(frame) = frame else { return };
    let now = guns(frame);
    if now.is_empty() || now == *logged {
        return;
    }
    for (name, fitted) in &now {
        info!(?name, fitted, "gun");
    }
    *logged = now;
}

/// The saved journal, ready to go on with. A session that ended while DoreenOS was off (or
/// crashed) goes to the logbook now.
fn open_journal(store: &JournalStore, now_ms: i64) -> Journal {
    let mut journal = store.load();
    journal.end_unrecorded();
    journal.end_stale(now_ms);
    journal.prune(now_ms, store.keep_days());
    store.save(&journal);
    journal
}

/// How often the running totals are saved while the game is up.
const SAVE_EVERY: Duration = Duration::from_secs(30);

/// Where the player is, for log lines.
fn place(frame: Option<&TelemetryStreamResponse>) -> String {
    frame
        .and_then(|f| {
            f.actor
                .as_ref()?
                .state
                .as_ref()?
                .location
                .as_ref()?
                .hierarchy
                .last()
                .cloned()
        })
        .map(|p| p.display_name)
        .unwrap_or_default()
}

/// The wall clock as Unix ms (0 if the clock is before 1970).
pub fn unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Lights up the buttons a tap can fire: the field has an action, the game's allowlist has it,
/// and the game really carries it out (see [`IGNORED_BY_GAME`]). Without an allowlist (no game
/// session) nothing is pressable.
fn mark_pressable(content: &mut PageView, allowed: Option<&[TriggerableAction]>) {
    let Some(allowed) = allowed else { return };
    let panels = content.panels.iter_mut().flat_map(|panel| match panel {
        Panel::Toggles { items, .. } => items.as_mut_slice(),
        _ => &mut [],
    });
    for toggle in panels.chain(content.header.iter_mut()) {
        let action = toggle.action.as_str();
        let listed = allowed.iter().find(|a| a.action_name == action);
        toggle.pressable =
            !action.is_empty() && !IGNORED_BY_GAME.contains(&action) && listed.is_some();
        toggle.holdable = listed.is_some_and(|a| a.holdable);
    }
}

#[cfg(test)]
mod tests;
