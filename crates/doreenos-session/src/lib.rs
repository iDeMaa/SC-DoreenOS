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
use doreenos_core::derive::Deriver;
use doreenos_core::downed::{DownedTracker, Life};
use doreenos_core::journal::Journal;
use doreenos_core::layout::Layouts;
use doreenos_core::protocol::View;
use doreenos_core::resolver::{Connection, ModeResolver, ResolverInput};
use doreenos_core::snapshot::{QuantumState, Snapshot};
use doreenos_core::takeover::{Takeover, TakeoverTracker};
use doreenos_core::view::{PageView, Panel};
use sc_telemetry_client::{ConnectionStatus, LifeEvent, Receivers};
use sc_telemetry_proto::v1::TriggerableAction;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tracing::info;

/// Runs the game loop: every 50 ms (20 Hz) it reads the SDK channels, asks the resolver which
/// page fits, fills that page from its layout, and publishes a new [`View`] only when something
/// the device shows changed: page, pin, game state or any formatted text (`rev` goes up by one).
///
/// `pins` carries the player's page choice from the device: `Some(page)` pins that page, `None`
/// follows the automatic pick. Only a new value counts, so the resolver's own unpin (on foot,
/// EVA) sticks until the player pins again.
///
/// Stops when every receiver of `views` is gone.
pub async fn run(
    receivers: Receivers,
    mut resolver: ModeResolver,
    layouts: watch::Receiver<Layouts>,
    views: watch::Sender<View>,
    mut pins: watch::Receiver<Option<Context>>,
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
    let mut takeovers = TakeoverTracker::default();
    let mut takeover = Takeover::default();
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
        if pins.has_changed().unwrap_or(false) {
            match *pins.borrow_and_update() {
                Some(page) => resolver.pin(page),
                None => resolver.unpin(),
            }
        }
        let shown = resolver.update(&input, now);
        // What opened Combat, once per kind and fight: the way to see which signals a ship sends.
        let signs = resolver.fight_signs();
        if signs.len() != signs_logged {
            signs_logged = signs.len();
            if !signs.is_empty() {
                info!(?signs, "fight");
            }
        }
        let pinned = resolver.is_pinned();
        let auto = resolver.current();
        let live = connection == Connection::Connected;
        let live_frame = frame.as_ref().filter(|_| live);
        let wall = unix_ms();
        deriver.update(live_frame, &snapshot, now, wall);
        if live_frame.is_some() {
            deriver.note_downed(downed, &place(live_frame), wall);
            deriver.note_eva(auto == Context::Eva, wall);
        }
        // The newest layouts: a saved override shows on the next tick (hot reload).
        let derived = deriver.values();
        let mut content = build_with(live_frame, layouts.borrow().get(shown), &derived);
        let before = takeover;
        takeover = takeovers.update(&input, live_frame, &resolver, &derived, now, wall);
        log_takeover(&before, &takeover);
        content.summary = deriver.summary(wall);
        if live {
            mark_pressable(&mut content, receivers.actions.borrow().as_deref());
            content.contract = receivers
                .contract
                .borrow()
                .current()
                .and_then(|c| c.details.as_deref())
                .map(contract);
        }

        if live {
            deriver.note_contract(content.contract.as_ref(), wall);
        }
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

        let quantum = snapshot.vehicle.as_ref().and_then(|v| v.quantum);
        let traveling = live && quantum == Some(QuantumState::Traveling);

        views.send_if_modified(|view| {
            if view.page == shown
                && view.pinned == pinned
                && view.auto == auto
                && view.game == connection
                && view.traveling == traveling
                && view.missile == takeover.missile
                && view.critical == takeover.critical
                && view.content == content
            {
                return false;
            }

            view.rev += 1;
            view.page = shown;
            view.pinned = pinned;
            view.auto = auto;
            view.game = connection;
            view.traveling = traveling;
            view.missile = takeover.missile;
            view.critical.clone_from(&takeover.critical);
            view.content = content;
            true
        });
    }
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
fn place(frame: Option<&sc_telemetry_proto::v1::TelemetryStreamResponse>) -> String {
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
