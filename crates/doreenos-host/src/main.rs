//! DoreenOS tray app: runs DoreenOS in the background and lives in the Windows tray.
//! A left click on the icon opens the tray panel, a right click a short menu (`tray.rs`). The
//! window (`window.rs`) holds everything else.

// In release builds, don't open a console window next to the tray icon.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod failure;
mod tray;
mod updates;
mod vr;
mod window;

use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use doreenos::{Game, HostRequest, Running};
use doreenos_link::pairing::{PANEL, PairingStatus};
use qrcode::QrCode;
use qrcode::render::svg;
use sc_telemetry_client::ConnectionStatus;
use semver::Version;
use serde::Serialize;
use tauri::{
    AppHandle, Manager, RunEvent, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;
use updates::Updates;
use vr::Vr;
use window::StartChoice;

/// What the tray app keeps for its whole life: the running DoreenOS. `None` only for the
/// moment of a restart after a new passphrase.
struct Host {
    running: Mutex<Option<Running>>,
    /// The game from the command line. A restart keeps it, except that a live game picks up
    /// the newly saved passphrase.
    game: Game,
}

impl Host {
    /// Runs `f` on the running DoreenOS, or says it's restarting.
    fn with<T>(&self, f: impl FnOnce(&Running) -> T) -> Result<T, String> {
        let running = self.running.lock().unwrap();
        running
            .as_ref()
            .map(f)
            .ok_or_else(|| "DoreenOS is restarting, try again in a moment.".to_owned())
    }

    /// Stops DoreenOS and starts it again, so a new passphrase takes effect. Devices reconnect
    /// on their own. Retries for a few seconds while the old ports close.
    async fn restart(&self, app: &AppHandle) -> Result<(), String> {
        drop(self.running.lock().unwrap().take());
        let mut last_error = String::new();
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_millis(250)).await;
            match doreenos::start(self.game()).await {
                Ok(mut running) => {
                    listen(app, &mut running);
                    tell_new_address(app, &running);
                    app.state::<Vr>().let_in(&running.state);
                    *self.running.lock().unwrap() = Some(running);
                    tell_devices(app);
                    info!("DoreenOS restarted");
                    return Ok(());
                }
                Err(error) => last_error = failure::why(&error),
            }
        }
        error!(%last_error, "DoreenOS could not restart");
        Err(format!("DoreenOS could not restart: {last_error}"))
    }

    /// The fake game from the command line, otherwise the real one with the saved passphrase.
    fn game(&self) -> Game {
        match &self.game {
            Game::Live { record, .. } => Game::Live {
                passphrase: String::new(),
                record: record.clone(),
            },
            fake => fake.clone(),
        }
    }
}

/// The window page a click on the newest Windows notification opens.
struct NotificationPage(Mutex<&'static str>);

/// Shows a Windows notification. A click on it opens `page`.
fn notify(app: &AppHandle, page: &'static str, title: String, body: String) {
    *app.state::<NotificationPage>().0.lock().unwrap() = page;
    let shown = app.notification().builder().title(title).body(body).show();
    if let Err(error) = shown {
        warn!(%error, page, "could not show the notification");
    }
}

/// Says that paired devices need the new address, once: at the start that took it. The window
/// keeps saying it until you close the notice there.
fn tell_new_address(app: &AppHandle, running: &Running) {
    if running.just_moved {
        let body = format!(
            "Open {} on your devices and pair them again.",
            running.app_url
        );
        notify(app, "devices", "This PC has a new address".to_owned(), body);
    }
}

/// What the pairing page shows. The code goes to our own window only, never to a log.
#[derive(Serialize)]
struct PairingInfo {
    code: String,
    /// The address the QR code opens: the device app's pairing screen.
    url: String,
    /// The QR code as an SVG drawing.
    qr_svg: String,
    /// How long the code stays valid.
    expires_in_secs: u64,
}

/// What the VR panel is called in the window.
const PANEL_NAME: &str = "VR panel";

/// One paired device.
#[derive(Serialize)]
struct DeviceRow {
    id: u32,
    name: String,
    /// Seconds since 1970, which JavaScript turns into a local date.
    paired_at: u64,
}

/// One line of the recent-presses list.
#[derive(Serialize)]
struct PressRow {
    /// Seconds since 1970.
    at: u64,
    device: String,
    button: String,
    outcome: String,
    sent: bool,
}

/// What the update page shows.
#[derive(Serialize)]
struct UpdateInfo {
    installed: String,
    version: String,
    /// As GitHub has it, such as `2027-01-04T18:30:00Z`.
    date: String,
    news: Vec<String>,
}

/// Whole seconds since 1 January 1970 (UTC), the form JavaScript's `Date` starts from.
/// A clock set before 1970 gives 0 instead of an error.
fn seconds_since_1970(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// The link inside the QR code: the pairing screen with the code already filled in.
/// The code goes after `#`, which the browser never sends to the server.
fn qr_link(app_url: &str, code: &str) -> String {
    format!("{app_url}/#pair={code}")
}

/// `text` as a QR code, drawn as SVG.
fn qr_drawing(text: &str) -> Result<String, String> {
    Ok(QrCode::new(text.as_bytes())
        .map_err(|error| error.to_string())?
        .render::<svg::Color>()
        .min_dimensions(240, 240)
        // Dark squares on a light background: some phone cameras can't read the inverse.
        .dark_color(svg::Color("#08090b"))
        .light_color(svg::Color("#dde6f0"))
        .build())
}

/// Opens `url` in the default browser. The error text is for people.
fn open_in_browser(app: &AppHandle, url: &str) -> Result<(), String> {
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|error| format!("Could not open the browser: {error}"))
}

/// Whether a game passphrase is saved in Credential Manager.
fn passphrase_saved() -> bool {
    doreenos_link::store::system_store()
        .map(|store| doreenos::has_saved_passphrase(store.as_ref()))
        .unwrap_or(false)
}

/// Makes a new pairing code (the old one stops working) and everything the page shows with it.
#[tauri::command]
fn new_pairing_code(host: State<'_, Host>) -> Result<PairingInfo, String> {
    let (code, app_url, status) = host.with(|running| {
        (
            running.state.start_pairing(),
            running.app_url.clone(),
            running.state.pairing_status(),
        )
    })?;
    let url = format!("{app_url}/#pair");
    let qr_svg = qr_drawing(&qr_link(&app_url, code.as_str()))?;

    let expires_in_secs = match status {
        PairingStatus::Open { expires_in_secs } => expires_in_secs,
        _ => 0,
    };

    Ok(PairingInfo {
        code: code.as_str().to_owned(),
        url,
        qr_svg,
        expires_in_secs,
    })
}

/// Every paired device, oldest first.
fn device_rows(running: &Running) -> Vec<DeviceRow> {
    running
        .state
        .devices()
        .into_iter()
        .map(|device| DeviceRow {
            id: device.id,
            name: device.name,
            paired_at: seconds_since_1970(device.paired_at),
        })
        .collect()
}

/// Forgets a device and disconnects it. `false` if it was already gone.
#[tauri::command]
fn forget_device(host: State<'_, Host>, id: u32) -> Result<bool, String> {
    host.with(|running| running.state.forget(id))
}

/// Gives a device a new name. The error text is shown on the Devices page as it is.
#[tauri::command]
fn rename_device(host: State<'_, Host>, id: u32, name: String) -> Result<(), String> {
    host.with(|running| running.state.rename(id, &name))?
        .map_err(|error| error.to_string())
}

/// The newest presses first, with device and button names for people.
fn press_rows(running: &Running) -> Vec<PressRow> {
    let devices = running.state.devices();
    let log = running.activity.lock().unwrap();
    log.iter()
        .rev()
        .map(|press| PressRow {
            at: seconds_since_1970(press.at),
            device: devices
                .iter()
                .find(|d| d.id == press.device)
                .map(|d| d.name.clone())
                .unwrap_or_else(|| match press.device {
                    PANEL => PANEL_NAME.to_owned(),
                    _ => "Forgotten device".to_owned(),
                }),
            button: doreenos::button_label(&press.item),
            outcome: doreenos::outcome_text(press.outcome).to_owned(),
            sent: press.outcome == doreenos_core::protocol::PressOutcome::Sent,
        })
        .collect()
}

/// Tries a passphrase on the running game without saving it.
#[tauri::command]
async fn test_passphrase(passphrase: String) -> Result<String, String> {
    // The port may have changed in Settings.
    let addr = doreenos_link::settings::default_dir()
        .and_then(|dir| doreenos_link::settings::Settings::load_or_create(&dir).ok())
        .map_or_else(|| doreenos::GAME_ADDR.to_owned(), |s| s.game_addr());
    let actions = doreenos::check_passphrase(&addr, &passphrase).await?;
    Ok(format!("The game accepts it and allows {actions} actions."))
}

/// Saves a passphrase in Credential Manager and restarts DoreenOS with it.
#[tauri::command]
async fn save_passphrase(
    app: AppHandle,
    host: State<'_, Host>,
    passphrase: String,
) -> Result<(), String> {
    let store = doreenos_link::store::system_store().map_err(|error| format!("{error:#}"))?;
    doreenos::save_passphrase(store.as_ref(), &passphrase)?;
    host.restart(&app).await
}

/// The newer version and what's new in it, if there is one.
fn available_update(app: &AppHandle) -> Option<UpdateInfo> {
    let release = app.state::<Updates>().found()?;
    Some(UpdateInfo {
        installed: app.package_info().version.to_string(),
        version: release.version.to_string(),
        date: release.date,
        news: release.news,
    })
}

/// Opens the release page in the browser, where you are signed in to GitHub.
#[tauri::command]
fn get_installer(app: AppHandle) -> Result<(), String> {
    open_in_browser(&app, &updates::release_page())
}

/// Looks for a newer version a minute after the start and then once a day, or right after
/// "Check for updates" is ticked. A check that fails shows nothing and waits for the next day.
async fn check_for_updates(app: AppHandle) {
    let updates = app.state::<Updates>();
    let mut wait = updates::FIRST_CHECK;
    loop {
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = updates.check_now.notified() => {}
        }
        wait = updates::NEXT_CHECK;
        if !updates.enabled() {
            continue;
        }
        let news = match look_for_update(&app, false).await {
            Ok(news) => news,
            Err(error) => {
                warn!("update check failed, next one in a day: {error:#}");
                continue;
            }
        };
        if let Some(version) = news {
            info!(%version, "a newer version is out");
            let title = format!("Version {version} is out");
            notify(
                &app,
                "update",
                title,
                "Click to see what is new.".to_owned(),
            );
        }
    }
}

/// Asks GitHub once and shows what it says. Gives the version when it's newer and you haven't
/// been told about it yet. `asked`: you pressed Check now, which works with the daily check off.
async fn look_for_update(app: &AppHandle, asked: bool) -> anyhow::Result<Option<Version>> {
    let updates = app.state::<Updates>();
    let answer = updates::fetch(&updates::newest_release_url()).await;
    updates.checked(answer.is_ok());
    let release = answer?;
    // Turned off while the answer was on its way.
    if !asked && !updates.enabled() {
        return Ok(None);
    }
    let version = release.version.clone();
    let tell = updates.take_in(release, &app.package_info().version);
    tell_devices(app);
    Ok(tell.then_some(version))
}

/// Hands the update state to DoreenOS, for the line in Settings on devices. Each start of
/// DoreenOS begins without it.
fn tell_devices(app: &AppHandle) {
    let state = app.state::<Updates>().state();
    // An error means it's restarting, and the restart tells the new one.
    let _ = app
        .state::<Host>()
        .with(|running| running.update.send_replace(state));
}

/// Keeps the VR panel running while its switch is on.
async fn run_vr_panel(app: AppHandle) {
    let vr = app.state::<Vr>();
    // An error means DoreenOS is restarting, and the restart lets the panel in.
    let let_in = || {
        let _ = app
            .state::<Host>()
            .with(|running| vr.let_in(&running.state));
    };
    vr.watch_over(let_in).await;
}

/// Restarts DoreenOS when it asks for it: a device's Settings page changed the session log or its
/// days, or this PC's network address changed. Ends with the `Running` it listens to.
fn listen(app: &AppHandle, running: &mut Running) {
    let Some(mut requests) = running.host_requests.take() else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // The new start gets its own listener.
        if let Some(HostRequest::Restart) = requests.recv().await
            && let Err(error) = app.state::<Host>().restart(&app).await
        {
            failure::show_aside(error);
        }
    });
}

/// Turns starting at sign-in on or off. Counts as the choice the first start asks for.
fn change_autostart(app: &AppHandle, on: bool) -> Result<(), String> {
    let autolaunch = app.autolaunch();
    let done = match on {
        _ if on == autolaunch.is_enabled().unwrap_or(false) => Ok(()), // Windows calls removing a missing entry an error
        true => autolaunch.enable(),
        false => autolaunch.disable(),
    };
    match done {
        Ok(()) => {
            info!(on, "start with Windows chosen");
            app.state::<StartChoice>().remember();
            Ok(())
        }
        Err(error) => {
            error!(%error, "could not change start with Windows");
            Err(format!("Windows didn't allow the change: {error}"))
        }
    }
}

/// Turns the daily update check on or off. Off also takes away the update it found.
fn change_update_checks(app: &AppHandle, on: bool) {
    app.state::<Updates>().set_enabled(on);
    tell_devices(app);
}

/// Starts everything the app keeps running. The error ends the app.
fn set_up(app: &tauri::App) -> anyhow::Result<()> {
    let dir = doreenos_link::settings::default_dir().context("APPDATA is not set")?;
    app.manage(Updates::load(&dir));
    app.manage(Vr::load(&dir));
    let start_choice = StartChoice::in_dir(&dir);
    // Start DoreenOS on Tauri's own tokio runtime, and wait for it to be up.
    let game = Game::from_args();
    let mut running = tauri::async_runtime::block_on(doreenos::start(game.clone()))?;
    listen(app.handle(), &mut running);
    let saved = passphrase_saved();
    // Set up before this version, or started at sign-in: nothing left to choose.
    let was_set_up = saved && !running.state.devices().is_empty();
    if !start_choice.made() && (was_set_up || app.autolaunch().is_enabled().unwrap_or(false)) {
        start_choice.remember();
    }
    app.manage(start_choice);
    app.manage(NotificationPage(Mutex::new("home")));
    tell_new_address(app.handle(), &running);
    app.manage(Host {
        running: Mutex::new(Some(running)),
        game,
    });
    tell_devices(app.handle());
    tray::build(app.handle())?;
    let handle = app.handle().clone();
    app.notification().on_action(move |_| {
        let page = *handle.state::<NotificationPage>().0.lock().unwrap();
        window::open(&handle, page);
    })?;
    tauri::async_runtime::spawn(check_for_updates(app.handle().clone()));
    tauri::async_runtime::spawn(run_vr_panel(app.handle().clone()));
    // Show the window, so it's clear that DoreenOS is running. Started at sign-in: stay
    // quiet in the tray.
    let quiet = std::env::args().any(|arg| arg == doreenos::AUTOSTART_ARG);
    if !quiet {
        window::open(app.handle(), "home");
    }
    Ok(())
}

/// Says why DoreenOS can't start and ends it.
fn quit_with(error: &anyhow::Error) -> ! {
    failure::show(&format!("DoreenOS can't start.\n\n{}", failure::why(error)));
    std::process::exit(1)
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let app = tauri::Builder::default()
        // First: a second copy of the app hands over to this one and quits.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // Still starting, or showing why it can't.
            if app.try_state::<Host>().is_none() {
                return;
            }
            info!("DoreenOS is already running; showing its window");
            window::open(app, "home");
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![doreenos::AUTOSTART_ARG]),
        ))
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![
            new_pairing_code,
            forget_device,
            rename_device,
            test_passphrase,
            save_passphrase,
            get_installer,
            window::window_state,
            window::dismiss_address_notice,
            window::certificate_info,
            window::checklists,
            window::edit_checklist,
            window::dismiss_damaged_checklists,
            window::open_on_this_pc,
            window::open_link,
            window::set_start_with_windows,
            window::set_update_checks,
            window::set_vr_panel,
            window::restart_vr_panel,
            window::check_for_update_now,
            tray::fit_tray_panel,
            tray::close_tray_panel,
            tray::open_page,
            tray::quit
        ])
        .setup(|app| {
            if let Err(error) = set_up(app) {
                quit_with(&error);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .unwrap_or_else(|error| quit_with(&error.into()));

    app.run(|_app, event| {
        // Closing the last window must not end the app: it lives on in the tray.
        // Quit calls exit(0), which comes with a code and goes through.
        if let RunEvent::ExitRequested {
            code: None, api, ..
        } = event
        {
            api.prevent_exit();
        }
    });
}

#[cfg(test)]
mod tests;
