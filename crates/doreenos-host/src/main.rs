//! DoreenOS tray app: runs DoreenOS in the background and lives in the Windows tray.
//! Menu: Pair new device, Paired devices (rename, forget, recent presses), Game link
//! (passphrase), Open on this PC, Check for updates, Quit. A newer version adds "Update to …".

// In release builds, don't open a console window next to the tray icon.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod updates;

use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use doreenos::{Game, HostRequest, Running};
use doreenos_link::pairing::PairingStatus;
use qrcode::QrCode;
use qrcode::render::svg;
use sc_telemetry_client::ConnectionStatus;
use semver::Version;
use serde::Serialize;
use tauri::menu::{CheckMenuItem, IconMenuItem, Menu, MenuBuilder, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, RunEvent, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;
use updates::Updates;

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
                    *self.running.lock().unwrap() = Some(running);
                    tell_devices(app);
                    info!("DoreenOS restarted");
                    return Ok(());
                }
                Err(error) => last_error = format!("{error:#}"),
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

/// What the pairing window shows. The code goes to our own window only, never to a log.
#[derive(Serialize)]
struct PairingInfo {
    code: String,
    /// The address the QR code opens: the device app's pairing screen.
    url: String,
    /// The helper page, for a device that hasn't installed the certificate yet.
    setup_url: String,
    /// The QR code as an SVG drawing.
    qr_svg: String,
    /// How long the code stays valid.
    expires_in_secs: u64,
}

/// One row of the paired-devices window.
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

/// What the Game link window shows.
#[derive(Serialize)]
struct GameLink {
    status: String,
    connected: bool,
    /// A passphrase is saved in Credential Manager.
    saved: bool,
}

/// What the update window shows.
#[derive(Serialize)]
struct UpdateInfo {
    installed: String,
    version: String,
    /// As GitHub has it, such as `2027-01-04T18:30:00Z`.
    date: String,
    news: Vec<String>,
}

/// The tray menu and its "Update to …" line, which is only in the menu while there is one.
struct UpdateLine {
    menu: Menu<tauri::Wry>,
    line: IconMenuItem<tauri::Wry>,
    separator: PredefinedMenuItem<tauri::Wry>,
    shown: Mutex<bool>,
}

impl UpdateLine {
    /// Shows the line with `version`, or removes it. `shown`: it is in the menu now.
    fn show(&self, version: Option<&Version>, shown: bool) -> tauri::Result<()> {
        if let Some(version) = version {
            self.line.set_text(format!("Update to {version}…"))?;
            if !shown {
                self.menu.insert_items(&[&self.line, &self.separator], 0)?;
            }
        } else if shown {
            self.menu.remove(&self.line)?;
            self.menu.remove(&self.separator)?;
        }
        Ok(())
    }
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

/// Makes a new pairing code (the old one stops working) and everything the window shows with it.
#[tauri::command]
fn new_pairing_code(host: State<'_, Host>) -> Result<PairingInfo, String> {
    let (code, app_url, setup_url, status) = host.with(|running| {
        (
            running.state.start_pairing(),
            running.app_url.clone(),
            running.setup_url.clone(),
            running.state.pairing_status(),
        )
    })?;
    let url = format!("{app_url}/#pair");
    let qr_svg = QrCode::new(qr_link(&app_url, code.as_str()).as_bytes())
        .map_err(|error| error.to_string())?
        .render::<svg::Color>()
        .min_dimensions(240, 240)
        // Dark squares on a light background: some phone cameras can't read the inverse.
        .dark_color(svg::Color("#08090b"))
        .light_color(svg::Color("#dde6f0"))
        .build();

    let expires_in_secs = match status {
        PairingStatus::Open { expires_in_secs } => expires_in_secs,
        _ => 0,
    };

    Ok(PairingInfo {
        code: code.as_str().to_owned(),
        url,
        setup_url,
        qr_svg,
        expires_in_secs,
    })
}

/// Every paired device, oldest first.
#[tauri::command]
fn paired_devices(host: State<'_, Host>) -> Result<Vec<DeviceRow>, String> {
    host.with(|running| {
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
    })
}

/// Forgets a device and disconnects it. `false` if it was already gone.
#[tauri::command]
fn forget_device(host: State<'_, Host>, id: u32) -> Result<bool, String> {
    host.with(|running| running.state.forget(id))
}

/// Gives a device a new name. The error text is shown in the devices window as it is.
#[tauri::command]
fn rename_device(host: State<'_, Host>, id: u32, name: String) -> Result<(), String> {
    host.with(|running| running.state.rename(id, &name))?
        .map_err(|error| error.to_string())
}

/// The newest presses first, with device and button names for people.
#[tauri::command]
fn recent_presses(host: State<'_, Host>) -> Result<Vec<PressRow>, String> {
    host.with(|running| {
        let devices = running.state.devices();
        let log = running.activity.lock().unwrap();
        log.iter()
            .rev()
            .map(|press| PressRow {
                at: seconds_since_1970(press.at),
                device: devices
                    .iter()
                    .find(|d| d.id == press.device)
                    .map_or_else(|| "Forgotten device".to_owned(), |d| d.name.clone()),
                button: doreenos::button_label(&press.item),
                outcome: doreenos::outcome_text(press.outcome).to_owned(),
                sent: press.outcome == doreenos_core::protocol::PressOutcome::Sent,
            })
            .collect()
    })
}

/// The game link's state and whether a passphrase is saved.
#[tauri::command]
fn game_link(host: State<'_, Host>) -> Result<GameLink, String> {
    let status = host.with(|running| running.game_status.borrow().clone())?;
    let saved = doreenos_link::store::system_store()
        .map(|store| doreenos::has_saved_passphrase(store.as_ref()))
        .unwrap_or(false);
    Ok(GameLink {
        status: doreenos::describe(&status).to_owned(),
        connected: status == ConnectionStatus::Connected,
        saved,
    })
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

/// The newer version and what's new in it.
#[tauri::command]
fn update_info(app: AppHandle, updates: State<'_, Updates>) -> Result<UpdateInfo, String> {
    let release = updates.found().ok_or("There is no newer version.")?;
    Ok(UpdateInfo {
        installed: app.package_info().version.to_string(),
        version: release.version.to_string(),
        date: release.date,
        news: release.news,
    })
}

/// Opens the release page in the browser, where you are signed in to GitHub.
#[tauri::command]
fn get_installer(app: AppHandle) -> Result<(), String> {
    app.opener()
        .open_url(updates::release_page(), None::<&str>)
        .map_err(|error| format!("Could not open the browser: {error}"))
}

/// "Later": closes the window. The tray line stays.
#[tauri::command]
fn close_update(window: WebviewWindow) {
    let _ = window.close();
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
        let release = match updates::fetch(&updates::newest_release_url()).await {
            Ok(release) => release,
            Err(error) => {
                warn!("update check failed, next one in a day: {error:#}");
                continue;
            }
        };
        // Turned off while the answer was on its way.
        if !updates.enabled() {
            continue;
        }
        let version = release.version.clone();
        let notify = updates.take_in(release, &app.package_info().version);
        update_changed(&app);
        if notify {
            info!(%version, "a newer version is out");
            let shown = app
                .notification()
                .builder()
                .title(format!("Version {version} is out"))
                .body("Click to see what is new.")
                .show();
            if let Err(error) = shown {
                warn!(%error, "could not show the update notification");
            }
        }
    }
}

/// Shows what the update check knows now: in the tray menu and to devices.
fn update_changed(app: &AppHandle) {
    show_update_line(app);
    tell_devices(app);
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

/// Puts "Update to …" at the top of the tray menu, or takes it away when there is no update.
/// Runs on the main thread, where the menu lives, so two changes can't wait for each other.
fn show_update_line(app: &AppHandle) {
    let handle = app.clone();
    let asked = app.run_on_main_thread(move || {
        let tray = handle.state::<UpdateLine>();
        let mut shown = tray.shown.lock().unwrap();
        let found = handle.state::<Updates>().found();
        match tray.show(found.as_ref().map(|release| &release.version), *shown) {
            Ok(()) => *shown = found.is_some(),
            Err(error) => error!(%error, "could not change the tray menu"),
        }
    });
    if let Err(error) = asked {
        error!(%error, "could not change the tray menu");
    }
}

/// Acts on what the device's Settings page asks: restart DoreenOS after the session log or
/// its days changed. Ends with the `Running` it listens to.
fn listen(app: &AppHandle, running: &mut Running) {
    let Some(mut requests) = running.host_requests.take() else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // The new start gets its own listener.
        if let Some(HostRequest::Restart) = requests.recv().await {
            let _ = app.state::<Host>().restart(&app).await;
        }
    });
}

/// Brings a window forward, or opens it if it isn't open.
fn show_window(app: &AppHandle, label: &str, title: &str, page: &str, size: (f64, f64)) {
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    let built = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title(title)
        .inner_size(size.0, size.1)
        .resizable(false)
        .center()
        .build();
    if let Err(error) = built {
        error!(%error, label, "could not open window");
    }
}

fn open_pair_window(app: &AppHandle) {
    show_window(
        app,
        "pair",
        "DoreenOS · Pair new device",
        "pair.html",
        (520.0, 760.0),
    );
}

fn open_devices_window(app: &AppHandle) {
    show_window(
        app,
        "devices",
        "DoreenOS · Paired devices",
        "devices.html",
        (520.0, 720.0),
    );
}

fn open_game_window(app: &AppHandle) {
    show_window(
        app,
        "game",
        "DoreenOS · Game link",
        "game.html",
        (520.0, 600.0),
    );
}

/// Opens the update window, if there is an update to show.
fn open_update_window(app: &AppHandle) {
    if app.state::<Updates>().found().is_some() {
        show_window(
            app,
            "update",
            "DoreenOS update",
            "update.html",
            (520.0, 526.0),
        );
    }
}

/// Builds the tray icon and its menu, and says what each entry does.
fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let pair = MenuItem::with_id(app, "pair", "Pair new device", true, None::<&str>)?;
    let devices = MenuItem::with_id(app, "devices", "Paired devices", true, None::<&str>)?;
    let game = MenuItem::with_id(app, "game", "Game link…", true, None::<&str>)?;
    let open = MenuItem::with_id(app, "open", "Open on this PC", true, None::<&str>)?;
    // Off until you tick it (by design); Windows then starts DoreenOS in the tray at sign-in.
    let at_sign_in = app.autolaunch().is_enabled().unwrap_or(false);
    let autostart = CheckMenuItem::with_id(
        app,
        "autostart",
        "Start with Windows",
        true,
        at_sign_in,
        None::<&str>,
    )?;
    let check_updates = CheckMenuItem::with_id(
        app,
        "check-updates",
        "Check for updates",
        true,
        app.state::<Updates>().enabled(),
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Quit DoreenOS", true, None::<&str>)?;
    let menu = MenuBuilder::new(app)
        .items(&[&pair, &devices, &game, &open])
        .separator()
        .items(&[&autostart, &check_updates])
        .separator()
        .item(&quit)
        .build()?;
    // Not in the menu yet: see show_update_line.
    app.manage(UpdateLine {
        menu: menu.clone(),
        line: IconMenuItem::with_id(
            app,
            "update",
            "Update",
            true,
            Some(tauri::include_image!("icons/menu-dot.png")),
            None::<&str>,
        )?,
        separator: PredefinedMenuItem::separator(app)?,
        shown: Mutex::new(false),
    });

    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("DoreenOS")
        .menu(&menu)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "pair" => open_pair_window(app),
            "devices" => open_devices_window(app),
            "game" => open_game_window(app),
            "open" => {
                let Ok(url) = app.state::<Host>().with(|running| running.app_url.clone()) else {
                    return;
                };
                if let Err(error) = app.opener().open_url(url, None::<&str>) {
                    error!(%error, "could not open the browser");
                }
            }
            "autostart" => set_autostart(app, &autostart),
            "update" => open_update_window(app),
            "check-updates" => {
                let on = check_updates.is_checked().unwrap_or(false);
                app.state::<Updates>().set_enabled(on);
                update_changed(app);
                if !on && let Some(window) = app.get_webview_window("update") {
                    let _ = window.close();
                }
            }
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Turns starting at sign-in on or off, as the tray checkbox now shows.
fn set_autostart(app: &AppHandle, item: &CheckMenuItem<tauri::Wry>) {
    let on = item.is_checked().unwrap_or(false);
    let done = if on {
        app.autolaunch().enable()
    } else {
        app.autolaunch().disable()
    };
    match done {
        Ok(()) => info!(on, "start with Windows changed"),
        Err(error) => {
            error!(%error, "could not change start with Windows");
            let _ = item.set_checked(!on);
        }
    }
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let app = tauri::Builder::default()
        // First: a second copy of the app hands over to this one and quits.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            info!("DoreenOS is already running; opening the pairing window");
            open_pair_window(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![doreenos::AUTOSTART_ARG]),
        ))
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![
            new_pairing_code,
            paired_devices,
            forget_device,
            rename_device,
            recent_presses,
            game_link,
            test_passphrase,
            save_passphrase,
            update_info,
            get_installer,
            close_update
        ])
        .setup(|app| {
            let dir = doreenos_link::settings::default_dir().ok_or("APPDATA is not set")?;
            app.manage(Updates::load(&dir));
            // Start DoreenOS on Tauri's own tokio runtime, and wait for it to be up.
            let game = Game::from_args();
            let mock = game.is_fake();
            let typed = matches!(&game, Game::Live { passphrase, .. } if !passphrase.is_empty());
            let mut running = tauri::async_runtime::block_on(doreenos::start(game.clone()))?;
            listen(app.handle(), &mut running);
            app.manage(Host {
                running: Mutex::new(Some(running)),
                game,
            });
            tell_devices(app.handle());
            build_tray(app.handle())?;
            // Our only notification is the update one, so any click on it opens the window.
            let handle = app.handle().clone();
            app.notification()
                .on_action(move |_| open_update_window(&handle))?;
            tauri::async_runtime::spawn(check_for_updates(app.handle().clone()));
            // First run: no passphrase anywhere, so ask for it.
            let saved = doreenos_link::store::system_store()
                .map(|store| doreenos::has_saved_passphrase(store.as_ref()))
                .unwrap_or(false);
            // Started at sign-in: stay quiet in the tray.
            let quiet = std::env::args().any(|arg| arg == doreenos::AUTOSTART_ARG);
            if !mock && !typed && !saved && !quiet {
                open_game_window(app.handle());
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("DoreenOS could not start");

    app.run(|_app, event| {
        // Closing the last window must not end the app: it lives on in the tray.
        // Quit from the menu calls exit(0), which comes with a code and goes through.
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
