//! DoreenOS startup, shared by the terminal program (`src/main.rs`) and the tray app
//! (`crates/doreenos-host`). Both call [`start`] and keep the [`Running`] it returns.
#![warn(missing_docs)]

/// The player's own checklists on disk, and the edits the PC app makes to them.
pub mod checklists;
mod device_settings;
pub use device_settings::{CLEAR_MARKER, HostRequest};

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use checklists::ChecklistStore;
use doreenos_core::builder::action_of;
use doreenos_core::protocol::{PressOutcome, UpdateCheck, Views};
use doreenos_core::resolver::ModeResolver;
use doreenos_core::scenarios;
use doreenos_link::input::LogbookRequest;
use doreenos_link::network;
use doreenos_link::server::LinkState;
use doreenos_link::settings::{self, Settings};
use doreenos_link::store::SecretStore;
use doreenos_link::tls::{CA_FILE, LocalCa};
use doreenos_session::gate::{ActivityLog, run_gate};
use doreenos_session::logbook::Logbook;
use sc_telemetry_client::stream::GameTask;
use sc_telemetry_client::{ClientError, ConnectionStatus, Passphrase, stream};
use sc_telemetry_mock::MockServer;
use tokio::sync::{mpsc, watch};
use tokio::task::AbortHandle;
use tracing::{info, warn};

/// Where the game's address is on this PC, unless Settings changed the port.
pub const GAME_ADDR: &str = "127.0.0.1:2942";

/// The argument Windows starts DoreenOS with at sign-in: start quietly, in the tray.
pub const AUTOSTART_ARG: &str = "--autostart";

/// The name the game passphrase is saved under in the secret store.
pub const PASSPHRASE_KEY: &str = "game-passphrase";

/// How fast `--mock` plays its frames: 20 per second, like the game.
const MOCK_INTERVAL: Duration = Duration::from_millis(50);

/// The folder inside the settings folder where fake games keep their session and logbook.
pub const TEST_DIR: &str = "test";

/// Where the telemetry comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Game {
    /// The real game on this PC, unlocked with the passphrase from its settings.
    Live {
        /// The passphrase, as pasted. Never logged. Empty means "the one saved in the secret
        /// store" (see [`save_passphrase`]), and no passphrase if none is saved.
        passphrase: String,
        /// `--record=<file>`: every frame the game sends is appended to this file, for
        /// `--replay` later. The file stays on this PC.
        record: Option<PathBuf>,
    },
    /// `--mock`: a fake game inside this process that plays every scenario in
    /// [`scenarios::ALL`], over and over.
    Mock,
    /// `--mock=<name>`: a fake game that plays one scenario and then holds its last frame.
    Scenario(String),
    /// `--replay=<file>`: a fake game that plays a recording and then holds its last frame.
    Replay(PathBuf),
}

impl Game {
    /// Reads the command line (see [`Game::parse`]).
    pub fn from_args() -> Game {
        Game::parse(std::env::args().skip(1))
    }

    /// Turns one argument into a [`Game`] (see [`Game::parse`]).
    pub fn from_arg(arg: Option<String>) -> Game {
        Game::parse(arg)
    }

    /// Turns command-line arguments into a [`Game`]: `--mock`, `--mock=<scenario>`,
    /// `--replay=<file>`, or the live game with an optional passphrase and `--record=<file>`.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Game {
        let mut passphrase = String::new();
        let mut record = None;
        for arg in args {
            if arg == AUTOSTART_ARG {
                continue; // not a game argument: Windows adds it at sign-in
            } else if arg == "--mock" {
                return Game::Mock;
            } else if let Some(name) = arg.strip_prefix("--mock=") {
                return Game::Scenario(name.to_owned());
            } else if let Some(file) = arg.strip_prefix("--replay=") {
                return Game::Replay(file.into());
            } else if let Some(file) = arg.strip_prefix("--record=") {
                record = Some(PathBuf::from(file));
            } else {
                passphrase = arg;
            }
        }
        Game::Live { passphrase, record }
    }

    /// True for the fake games (`--mock`, `--mock=<name>`, `--replay`).
    pub fn is_fake(&self) -> bool {
        !matches!(self, Game::Live { .. })
    }
}

/// Everything DoreenOS runs, while it runs. Dropping it stops every background task.
pub struct Running {
    /// The link server's state: start pairing, list and forget devices.
    pub state: LinkState,
    /// The newest view of every device, for the PC app and anyone who wants to watch page changes.
    pub views: watch::Receiver<Views>,
    /// The newest presses and what happened to them, newest last.
    pub activity: ActivityLog,
    /// The game link's state, for the tray app's status line.
    pub game_status: watch::Receiver<ConnectionStatus>,
    /// The actions the game allows, or `None` while it isn't linked.
    pub game_actions: stream::ActionsReceiver,
    /// The device app's address, such as `https://192.168.1.42:7322`.
    pub app_url: String,
    /// The helper page's address, such as `http://192.168.1.42:7321`.
    pub setup_url: String,
    /// This PC had to take a new network address, so paired devices need [`Running::app_url`].
    /// Stays, also over restarts, until [`Running::dismiss_moved`].
    pub moved: bool,
    /// This very start took the new address.
    pub just_moved: bool,
    /// No network was found: only this PC can open DoreenOS. It moves on its own once there is one.
    pub offline: bool,
    /// The settings folder, for [`Running::dismiss_moved`].
    settings_dir: PathBuf,
    /// What the device's Settings page asks of the app that runs DoreenOS (restart, open the
    /// pairing window), and a restart after this PC's network address changed. Take it once and act on each request.
    pub host_requests: Option<mpsc::UnboundedReceiver<HostRequest>>,
    /// What the device's Settings page says about updates. Starts as `Off`: the app that runs
    /// DoreenOS does the looking and sends each change here.
    pub update: watch::Sender<UpdateCheck>,
    /// The player's checklists: read and change them here. A change shows on the devices at once.
    pub checklists: ChecklistStore,
    /// The SDK task that talks to the game, stopped on drop.
    game: GameTask,
    /// Our own background tasks, stopped on drop.
    tasks: Vec<AbortHandle>,
    /// Keeps the fake game alive in `--mock` mode. It stops when dropped.
    _mock: Option<MockServer>,
}

impl Drop for Running {
    fn drop(&mut self) {
        // Dropping a task handle doesn't stop the task, so stop each one explicitly.
        self.game.abort();
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// Starts DoreenOS: the game link, the session, the HTTPS app and the helper page.
/// Settings come from `%APPDATA%\DoreenOS`, secrets from Windows Credential Manager.
///
/// Must be called inside a tokio runtime, because it spawns tasks.
pub async fn start(game: Game) -> anyhow::Result<Running> {
    // Settings live in %APPDATA%\DoreenOS. The first run picks the network address and saves it.
    let settings_dir = settings::default_dir().context("APPDATA is not set")?;
    // Paired devices and the CA key live in Windows Credential Manager.
    let store = doreenos_link::store::system_store()?;
    start_in(game, &settings_dir, store).await
}

/// Like [`start`], but with the settings folder and the secret store chosen by the caller.
/// Tests use a temporary folder and a [`MemoryStore`](doreenos_link::store::MemoryStore).
pub async fn start_in(
    game: Game,
    settings_dir: &Path,
    store: Arc<dyn SecretStore>,
) -> anyhow::Result<Running> {
    start_with_mock_interval(game, settings_dir, store, MOCK_INTERVAL).await
}

/// Like [`start_in`], with `--mock` playing its frames every `interval`. Tests play the whole
/// mock flight in a few seconds this way.
#[doc(hidden)]
pub async fn start_with_mock_interval(
    game: Game,
    settings_dir: &Path,
    store: Arc<dyn SecretStore>,
    interval: Duration,
) -> anyhow::Result<Running> {
    // Mock flights and replays keep their own session and logbook, so they never mix with (or
    // overwrite, or clear) what really happened.
    let journal_dir = if game.is_fake() {
        settings_dir.join(TEST_DIR)
    } else {
        settings_dir.to_owned()
    };
    // With --mock, a fake game runs in this process. It allows every action a button can
    // fire, but its frames are scripted, so a press changes nothing on screen.
    let fake = match &game {
        Game::Live { .. } => None,
        // Every scenario; at the end the stream closes and the link starts it again.
        Game::Mock => Some((scenarios::all_frames(), true)),
        Game::Scenario(name) => {
            let scenario = scenarios::find(name).with_context(|| {
                let names: Vec<&str> = scenarios::ALL
                    .iter()
                    .chain(scenarios::CHECKS)
                    .map(|s| s.name)
                    .collect();
                format!("no scenario `{name}`; try one of: {}", names.join(", "))
            })?;
            Some(((scenario.frames)(), false))
        }
        Game::Replay(file) => {
            let frames = sc_telemetry_mock::capture::read_file(file)
                .with_context(|| format!("could not read the recording {}", file.display()))?;
            info!(file = %file.display(), frames = frames.len(), "replaying a recording");
            Some((frames, false))
        }
    };
    let mock = match fake {
        Some((frames, again)) => {
            let builder = MockServer::builder()
                .frames(frames)
                .interval(interval)
                .actions(button_actions().map(|action| (action, "vehicle")))
                .passphrase("mock");
            let builder = if again { builder.end_stream() } else { builder };
            Some(builder.start().await)
        }
        None => None,
    };
    let mut settings = Settings::load_or_create(settings_dir)?;
    info!(dir = %settings_dir.display(), "settings loaded");
    doreenos_core::derive::set_safe_return(settings.safe_return);
    let (addr, pasted, record) = match (&mock, game) {
        (Some(mock), _) => (mock.addr().to_string(), "mock".to_owned(), None),
        (None, Game::Live { passphrase, record }) if passphrase.is_empty() => {
            let saved = store.get(PASSPHRASE_KEY).unwrap_or_else(|error| {
                warn!("could not read the saved game passphrase: {error}");
                None
            });
            (settings.game_addr(), saved.unwrap_or_default(), record)
        }
        (None, Game::Live { passphrase, record }) => (settings.game_addr(), passphrase, record),
        (None, _) => unreachable!("fake games always have a mock server"),
    };
    if pasted.is_empty() {
        warn!("no game passphrase: paste it under Game link in the DoreenOS window");
    }

    // The task connects, streams frames and reconnects after a failure.
    let (senders, receivers) = stream::channels();
    // The gate fires actions on the game task's current session; the tray shows its status.
    let channel = receivers.channel.clone();
    let game_status = receivers.status.clone();
    let game_actions = receivers.actions.clone();
    let allowlist = tokio::spawn(log_allowlist(receivers.actions.clone()));
    let recorder = match record {
        Some(path) => Some(tokio::spawn(record_frames(path, receivers.frames.clone()))),
        None => None,
    };
    let game_task = stream::spawn(
        stream::Dial {
            addr: addr.clone(),
            passphrase: Passphrase::parse(&pasted)?,
            after_rejection: false,
            fast_until: None,
        },
        senders,
    );

    // Page layouts: built in, or a file of the same name in the settings' layouts folder.
    // The player's own checklists go on top.
    let (checklists, layouts) = ChecklistStore::new(settings_dir);
    // Hot reload: a saved file shows on the devices within a second or so.
    let reload = tokio::spawn(watch_layouts(checklists.clone()));

    // The session reads the SDK channels and publishes new Views whenever what a device
    // shows changes.
    let (tx, rx) = watch::channel(Views::default());
    // What the player chooses on a device: a page to pin there, auto, or the volatile timer.
    let (choices, choices_rx) = mpsc::channel(32);
    // "Clear session log" from Settings: drop the session and the logbook before they load.
    let marker = journal_dir.join(CLEAR_MARKER);
    if marker.exists() {
        match doreenos_session::store::clear(&journal_dir) {
            Ok(()) => info!("session log and logbook cleared"),
            Err(error) => warn!(%error, "session log and logbook not fully cleared"),
        }
        let _ = std::fs::remove_file(&marker);
    }
    let journal_store = doreenos_session::JournalStore::in_dir(&journal_dir, settings.log_days);
    let (logbook, logbook_rx) = mpsc::channel(32);
    let logbook_task = tokio::spawn(answer_logbook(logbook_rx, journal_store.clone()));
    let session = tokio::spawn(doreenos_session::run(
        receivers,
        ModeResolver::default(),
        layouts,
        tx,
        choices_rx,
        journal_store,
    ));

    // Listen only on one network address, not on every network card. The router may have given
    // this PC another one since the last start.
    let before = settings.link_ip;
    let pick = settings.use_current_address(&network::addresses());
    let new_address = settings.link_ip != before;
    let listen_on = Settings {
        link_ip: Some(pick.ip),
        ..settings.clone()
    };
    let link_addr = listen_on.link_addr();
    let helper_addr = listen_on.helper_addr();
    // Open both ports first, so a busy port stops the program with a clear message.
    let listener = doreenos_link::server::bind(link_addr).await?;
    let helper_listener = doreenos_link::server::bind(helper_addr).await?;
    // The ports actually opened. They differ from the settings only when a setting says 0
    // ("any free port"), which tests use so they never clash with a running DoreenOS.
    let link_addr = listener.local_addr()?;
    let helper_addr = helper_listener.local_addr()?;
    // The local CA: key in the secret store, certificate in the settings folder.
    let ca = LocalCa::load_or_create(store.as_ref(), settings_dir)?;
    // A fresh server certificate for this start, for the address we listen on.
    let server_cert = ca.server_cert(link_addr.ip())?;
    info!(ca = %settings_dir.join(CA_FILE).display(), "certificates ready");
    // The action gate: the only way a press reaches the game.
    let (presses, gate_rx) = mpsc::channel(8);
    let activity = ActivityLog::default();
    let gate = tokio::spawn(run_gate(gate_rx, rx.clone(), channel, activity.clone()));
    let (asks, asks_rx) = mpsc::channel(4);
    let (host_tx, host_requests) = mpsc::unbounded_channel();
    let (update, update_rx) = watch::channel(UpdateCheck::Off);
    let state = LinkState::new(rx.clone(), store.clone())?
        .with_presses(presses)
        .with_choices(choices)
        .with_settings(asks)
        .with_logbook(logbook);
    if new_address {
        info!(address = %pick.ip, "this PC has a new network address");
        if state.devices().is_empty() {
            settings.old_link_ip = None; // nobody to tell
        }
        settings.save(settings_dir)?;
    }
    let moved = settings.old_link_ip.is_some();
    let address_task = tokio::spawn(watch_address(pick.ip, settings.link_ip, host_tx.clone()));
    let settings_task = tokio::spawn(device_settings::run(
        asks_rx,
        device_settings::Ctx {
            dir: settings_dir.to_owned(),
            journal_dir,
            host: host_tx,
            update: update_rx,
            checklists: checklists.clone(),
        },
    ));

    // A server that stops with an error must say so: nobody awaits these tasks.
    let link = tokio::spawn(log_if_it_fails(
        "link server",
        doreenos_link::server::serve_tls(listener, state.clone(), server_cert),
    ));
    let helper = tokio::spawn(log_if_it_fails(
        "setup helper",
        doreenos_link::helper::serve_helper(helper_listener, ca.cert_pem().to_owned(), link_addr),
    ));

    let app_url = format!("https://{link_addr}");
    let setup_url = format!("http://{helper_addr}");
    info!(app = %app_url, "DoreenOS is up");
    info!(setup = %setup_url, "first time on a device? open this");

    Ok(Running {
        state,
        views: rx,
        activity,
        game_status,
        game_actions,
        app_url,
        setup_url,
        moved,
        just_moved: moved && new_address,
        offline: pick.ip.is_loopback() && !pick.sure,
        settings_dir: settings_dir.to_owned(),
        host_requests: Some(host_requests),
        update,
        checklists,
        game: game_task,
        tasks: [
            session.abort_handle(),
            gate.abort_handle(),
            settings_task.abort_handle(),
            logbook_task.abort_handle(),
            reload.abort_handle(),
            address_task.abort_handle(),
            allowlist.abort_handle(),
            link.abort_handle(),
            helper.abort_handle(),
        ]
        .into_iter()
        .chain(recorder.map(|task| task.abort_handle()))
        .collect(),
        _mock: mock,
    })
}

impl Running {
    /// Closes the notice that this PC's address changed ([`Running::moved`]).
    pub fn dismiss_moved(&mut self) -> anyhow::Result<()> {
        let mut settings = Settings::load_or_create(&self.settings_dir)?;
        settings.old_link_ip = None;
        settings.save(&self.settings_dir)?;
        self.moved = false;
        Ok(())
    }

    /// What `--mock`'s fake game has fired so far, by action name. `None` with the real game.
    pub fn mock_trigger_calls(&self) -> Option<Vec<String>> {
        self._mock
            .as_ref()
            .map(|mock| mock.counters().trigger_calls)
    }

    /// How many frames `--mock` has sent so far. `None` with the real game.
    pub fn mock_frames_sent(&self) -> Option<usize> {
        self._mock.as_ref().map(|mock| mock.counters().frames_sent)
    }
}

/// How often this PC's network address is checked.
const ADDRESS_POLL: Duration = Duration::from_secs(5);

/// Asks for a restart when this PC should listen on another address than `used`: the router gave
/// it a new one, or the network came up after DoreenOS. Two checks in a row must agree, because
/// an address can be gone for a moment.
async fn watch_address(
    used: IpAddr,
    saved: Option<IpAddr>,
    host: mpsc::UnboundedSender<HostRequest>,
) {
    let mut last = None;
    loop {
        tokio::time::sleep(ADDRESS_POLL).await;
        let found = tokio::task::spawn_blocking(network::addresses)
            .await
            .unwrap_or_default();
        let next = network::moved(used, saved, &found);
        if let Some(address) = next
            && next == last
        {
            info!(%address, "this PC's network address changed: restarting");
            let _ = host.send(HostRequest::Restart);
            return;
        }
        last = next;
    }
}

/// Answers every Logbook ask, one at a time, until the link server goes away. Reading files
/// happens off the async threads, so a big logbook never holds up the views.
async fn answer_logbook(
    mut asks: mpsc::Receiver<LogbookRequest>,
    store: doreenos_session::JournalStore,
) {
    let mut logbook = Logbook::new(store);
    while let Some(request) = asks.recv().await {
        let done = tokio::task::spawn_blocking(move || {
            let reply = logbook.answer(request.ask(), doreenos_session::unix_ms());
            request.answer(reply);
            logbook
        });
        match done.await {
            Ok(back) => logbook = back,
            Err(error) => {
                tracing::error!(%error, "the logbook stopped answering");
                return;
            }
        }
    }
}

/// How often the layouts folder and the checklists file are looked at for changes.
const LAYOUT_POLL: Duration = Duration::from_secs(1);

/// Reloads the layouts whenever an override file or the checklists file is added, saved or
/// removed. A file with a problem keeps the built-in version and says why in the log.
async fn watch_layouts(checklists: ChecklistStore) {
    let mut seen = checklists.stamp();
    let mut every = tokio::time::interval(LAYOUT_POLL);
    loop {
        every.tick().await;
        if checklists.stamp() == seen {
            continue;
        }
        // An editor may still be writing: wait a moment, then read what is there.
        tokio::time::sleep(Duration::from_millis(200)).await;
        seen = checklists.stamp();
        checklists.reload();
        info!("layouts reloaded");
    }
}

/// Checks a pasted passphrase and saves it in the secret store. It's used from the next start.
pub fn save_passphrase(store: &dyn SecretStore, pasted: &str) -> Result<(), String> {
    let passphrase = Passphrase::parse(pasted).map_err(|error| error.to_string())?;
    let text = passphrase.map(|_| pasted.trim()).unwrap_or_default();
    store
        .set(PASSPHRASE_KEY, text)
        .map_err(|error| error.to_string())
}

/// Tries a passphrase against the game at `addr` without saving it. Returns how many actions
/// the game allows, or what went wrong in plain words.
pub async fn check_passphrase(addr: &str, pasted: &str) -> Result<usize, String> {
    let passphrase = Passphrase::parse(pasted).map_err(|error| error.to_string())?;
    let link = sc_telemetry_client::connect(addr, passphrase.as_ref())
        .await
        .map_err(|_| "Game not running: start Star Citizen first".to_owned())?;
    match sc_telemetry_client::list_triggerable_actions(&link).await {
        Ok(actions) => Ok(actions.len()),
        Err(ClientError::Unauthenticated) => Err(sc_telemetry_client::PASSPHRASE_HINT.to_owned()),
        Err(error) => Err(format!("The game didn't answer: {error}")),
    }
}

/// Whether a game passphrase is saved in the store.
pub fn has_saved_passphrase(store: &dyn SecretStore) -> bool {
    store
        .get(PASSPHRASE_KEY)
        .ok()
        .flatten()
        .is_some_and(|saved| !saved.is_empty())
}

/// A button's name for people, such as "Landing Gear" for `gear`.
pub fn button_label(field_id: &str) -> String {
    sc_field_catalog::field(field_id).map_or_else(
        || field_id.to_owned(),
        |def| def.long_label.unwrap_or(def.label).to_owned(),
    )
}

/// A press outcome in a few words, for the tray app's activity list.
pub fn outcome_text(outcome: PressOutcome) -> &'static str {
    match outcome {
        PressOutcome::Sent => "Sent",
        PressOutcome::NotAllowed => "Not allowed",
        PressOutcome::StalePage => "Page had changed",
        PressOutcome::GameOffline => "Game offline",
        PressOutcome::TooFast => "Too fast",
        PressOutcome::Blocked => "Blocked by the game",
        PressOutcome::GameError => "Game error",
    }
}

/// Appends every new frame to `path`, in the SDK's capture format (`--replay` reads it).
/// A write error stops the recording with a warning; DoreenOS keeps running.
#[doc(hidden)]
pub async fn record_frames(path: PathBuf, mut frames: sc_telemetry_client::stream::FrameReceiver) {
    use std::io::Write;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path);
    let mut out = match file {
        Ok(file) => std::io::BufWriter::new(file),
        Err(error) => {
            warn!(file = %path.display(), %error, "could not open the recording");
            return;
        }
    };
    info!(file = %path.display(), "recording every game frame");
    let mut count: u64 = 0;
    while frames.changed().await.is_ok() {
        let frame = frames.borrow_and_update().clone();
        let Some(frame) = frame else { continue };
        let written = sc_telemetry_mock::capture::write_frame(&mut out, &frame)
            // Flush about once a second, so a crash loses little.
            .and_then(|()| {
                if count % 20 == 19 {
                    out.flush()
                } else {
                    Ok(())
                }
            });
        if let Err(error) = written {
            warn!(file = %path.display(), %error, "recording stopped");
            return;
        }
        count += 1;
    }
    let _ = out.flush();
}

/// Logs the game's allowlist once per session: which button actions it has, and whether
/// each is holdable. Action names only, nothing secret. Helps when a press does nothing.
async fn log_allowlist(mut actions: sc_telemetry_client::stream::ActionsReceiver) {
    loop {
        let list = actions.borrow_and_update().clone();
        if let Some(list) = list {
            let ours: Vec<&str> = button_actions().collect();
            let shown: Vec<String> = list
                .iter()
                .filter(|a| ours.contains(&a.action_name.as_str()))
                .map(|a| {
                    let hold = if a.holdable { " (holdable)" } else { "" };
                    format!("{}{hold}", a.action_name)
                })
                .collect();
            info!(
                total = list.len(),
                buttons = %shown.join(", "),
                "game allowlist"
            );
            let all: Vec<&str> = list.iter().map(|a| a.action_name.as_str()).collect();
            info!(actions = %all.join(", "), "game allowlist, every action");
        }
        if actions.changed().await.is_err() {
            return;
        }
    }
}

/// Every action a DoreenOS button can fire, from the field catalog.
fn button_actions() -> impl Iterator<Item = &'static str> {
    sc_field_catalog::FIELDS
        .iter()
        .filter_map(|def| action_of(def.id))
}

/// Runs a background server and logs its error if it stops with one.
///
/// A spawned task's result only reaches whoever awaits its handle, and nobody awaits these,
/// so without this an error would vanish and the tray app would look fine while serving
/// nothing. `{:#}` prints the whole chain, such as "link server stopped: could not load the
/// server certificate: <the reason>".
async fn log_if_it_fails<E>(what: &str, server: impl Future<Output = Result<(), E>>)
where
    E: std::error::Error + Send + Sync + 'static,
{
    if let Err(error) = server.await {
        tracing::error!("{what} stopped: {:#}", anyhow::Error::new(error));
    }
}

#[cfg(test)]
mod tests;
