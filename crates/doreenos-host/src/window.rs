//! The DoreenOS window: Home, Devices, Checklists, Game link and Settings in one place.
//!
//! The page (`ui/index.html`) asks for [`WindowState`] once a second and draws it. Everything
//! you press there is a command in this file or in `main.rs`.

use std::path::{Path, PathBuf};

use doreenos::checklists::{ChecklistStore, ChecklistsPage, Edit};
use doreenos_core::context::Context;
use doreenos_core::protocol::Views;
use doreenos_link::pairing::{MAX_DEVICES, PANEL, PairingStatus};
use tauri::window::Color;
use tauri::{Emitter, Theme};

use super::*;

/// The window's label: Tauri's name for it, also in `capabilities/default.json`.
const LABEL: &str = "main";

/// Tells an open window to show another page.
const SHOW_PAGE: &str = "show-page";

/// The file in the settings folder that says you chose whether DoreenOS starts with Windows:
/// the last step of the first start. It's empty; only its existence counts.
const START_CHOSEN_FILE: &str = "start.chosen";

/// Shows `page` (`home`, `devices`, `pair`, `checklists`, `game`, `settings` or `update`) in the
/// window, and opens the window if needed.
pub fn open(app: &AppHandle, page: &str) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        let _ = window.emit(SHOW_PAGE, page);
        return;
    }
    let url = WebviewUrl::App(format!("index.html#{page}").into());
    let built = WebviewWindowBuilder::new(app, LABEL, url)
        .title("DoreenOS")
        .inner_size(960.0, 640.0)
        .min_inner_size(880.0, 540.0)
        .theme(Some(Theme::Dark))
        // The page's own background, so opening doesn't flash white.
        .background_color(Color(8, 9, 11, 255))
        // For the Paste button.
        .enable_clipboard_access()
        .center()
        .build();
    if let Err(error) = built {
        failure::show_aside(format!("The DoreenOS window can't open: {error}"));
    }
}

/// Whether the "start with Windows" choice was made, for the first start's last step.
pub struct StartChoice {
    file: PathBuf,
}

impl StartChoice {
    pub fn in_dir(dir: &Path) -> StartChoice {
        StartChoice {
            file: dir.join(START_CHOSEN_FILE),
        }
    }

    pub fn made(&self) -> bool {
        self.file.exists()
    }

    pub fn remember(&self) {
        if let Err(error) = std::fs::write(&self.file, "") {
            warn!(%error, "could not save {START_CHOSEN_FILE}");
        }
    }
}

/// Everything the window shows.
#[derive(Serialize)]
pub struct WindowState {
    version: String,
    address: AddressState,
    game: GameState,
    now: Now,
    devices: Vec<DeviceState>,
    max_devices: usize,
    pairing: PairingStatus,
    /// Newest first.
    presses: Vec<PressRow>,
    updates: UpdatesState,
    vr: VrState,
    start_with_windows: bool,
    /// You chose whether DoreenOS starts with Windows.
    start_chosen: bool,
}

/// Where devices open DoreenOS.
#[derive(Serialize)]
struct AddressState {
    url: String,
    /// It changed, and you haven't closed the notice yet.
    moved: bool,
    /// There is no network, so only this PC can open it.
    offline: bool,
}

#[derive(Serialize)]
struct GameState {
    link: Link,
    /// How many actions the game allows. `None` while it isn't linked.
    actions: Option<usize>,
    /// A passphrase is saved in Credential Manager.
    saved: bool,
}

/// The game link in the three states the window tells apart.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Link {
    Linked,
    /// The game isn't running, or DoreenOS is connecting to it.
    Waiting,
    Refused,
}

impl From<&ConnectionStatus> for Link {
    fn from(status: &ConnectionStatus) -> Link {
        match status {
            ConnectionStatus::Connected => Link::Linked,
            ConnectionStatus::Unauthenticated => Link::Refused,
            ConnectionStatus::Connecting
            | ConnectionStatus::Disconnected { .. }
            | ConnectionStatus::Stale => Link::Waiting,
        }
    }
}

/// What the player is flying and where. The texts are empty when unknown.
#[derive(Debug, PartialEq, Serialize)]
struct Now {
    /// The player is in the universe, not in the menus or loading.
    in_game: bool,
    ship: String,
    /// Such as "Area18".
    place: String,
    /// Such as "Stanton". Empty when `place` already says it.
    system: String,
}

impl From<&Views> for Now {
    fn from(views: &Views) -> Now {
        let known = views.whereabouts.clone();
        Now {
            in_game: !matches!(views.auto.page, Context::Offline | Context::NotInGame),
            ship: known.ship,
            place: known.place,
            system: known.system,
        }
    }
}

#[derive(Serialize)]
struct DeviceState {
    #[serde(flatten)]
    row: DeviceRow,
    /// It has DoreenOS open right now.
    connected: bool,
    /// The page it shows. `None` while it isn't connected.
    page: Option<Context>,
    /// That page is pinned on the device, so it doesn't follow auto.
    pinned: bool,
}

fn device_state(row: DeviceRow, connected: bool, views: &Views) -> DeviceState {
    let view = views.of(row.id);
    DeviceState {
        connected,
        page: connected.then_some(view.page),
        pinned: connected && view.pinned,
        row,
    }
}

#[derive(Serialize)]
struct UpdatesState {
    /// "Check for updates" is on.
    enabled: bool,
    /// When the newest check ran, in seconds since 1970. `None` before the first.
    checked_at: Option<u64>,
    /// The newest check got no answer.
    failed: bool,
    available: Option<UpdateInfo>,
}

#[derive(Serialize)]
struct VrState {
    /// The switch.
    on: bool,
    state: vr::State,
    /// How many starts in a row there are at most.
    tries: u32,
    /// The panel in the list of devices. It takes none of the [`MAX_DEVICES`] places.
    panel: DeviceState,
}

/// Everything the window shows, asked for once a second. An error means DoreenOS is restarting.
#[tauri::command]
pub fn window_state(app: AppHandle, host: State<'_, Host>) -> Result<WindowState, String> {
    let saved = passphrase_saved();
    let updates = app.state::<Updates>();
    let last_check = updates.last_check();
    host.with(|running| {
        let views = running.views.borrow().clone();
        WindowState {
            version: app.package_info().version.to_string(),
            address: AddressState {
                url: running.app_url.clone(),
                moved: running.moved,
                offline: running.offline,
            },
            game: GameState {
                link: Link::from(&*running.game_status.borrow()),
                actions: running.game_actions.borrow().as_ref().map(|all| all.len()),
                saved,
            },
            now: Now::from(&views),
            devices: device_rows(running)
                .into_iter()
                .map(|row| {
                    let connected = running.state.is_connected(row.id);
                    device_state(row, connected, &views)
                })
                .collect(),
            max_devices: MAX_DEVICES,
            pairing: running.state.pairing_status(),
            presses: press_rows(running),
            updates: UpdatesState {
                enabled: updates.enabled(),
                checked_at: last_check.map(|check| seconds_since_1970(check.at)),
                failed: last_check.is_some_and(|check| !check.worked),
                available: available_update(&app),
            },
            vr: VrState {
                on: app.state::<Vr>().is_on(),
                state: app.state::<Vr>().state(),
                tries: vr::TRIES,
                panel: device_state(
                    DeviceRow {
                        id: PANEL,
                        name: PANEL_NAME.to_owned(),
                        paired_at: 0,
                    },
                    running.state.is_connected(PANEL),
                    &views,
                ),
            },
            start_with_windows: app.autolaunch().is_enabled().unwrap_or(false),
            start_chosen: app.state::<StartChoice>().made(),
        }
    })
}

/// "Got it" on the notice about the new address.
#[tauri::command]
pub fn dismiss_address_notice(host: State<'_, Host>) -> Result<(), String> {
    match host.running.lock().unwrap().as_mut() {
        Some(running) => running
            .dismiss_moved()
            .map_err(|error| format!("Could not save that: {error:#}")),
        None => Ok(()), // restarting: the notice stays for another click
    }
}

/// The address of the certificate page and its QR code. Makes no pairing code.
#[derive(Serialize)]
pub struct CertificateInfo {
    url: String,
    qr_svg: String,
}

#[tauri::command]
pub fn certificate_info(host: State<'_, Host>) -> Result<CertificateInfo, String> {
    let url = host.with(|running| running.setup_url.clone())?;
    Ok(CertificateInfo {
        qr_svg: qr_drawing(&url)?,
        url,
    })
}

/// Every checklist, for the Checklists page. This and the two commands below read and write
/// files, so they run outside the main thread (`async`) and don't hold up the window.
#[tauri::command(async)]
pub fn checklists(host: State<'_, Host>) -> Result<ChecklistsPage, String> {
    checklist_store(&host)?
        .page()
        .map_err(|error| format!("Could not read the checklists: {error}"))
}

/// Makes one change to a checklist, saves it and shows it on every device.
#[tauri::command(async)]
pub fn edit_checklist(host: State<'_, Host>, edit: Edit) -> Result<ChecklistsPage, String> {
    checklist_store(&host)?
        .edit(&edit)
        .map_err(|error| error.to_string())
}

/// OK on "Checklist file damaged": goes on with the originals.
#[tauri::command(async)]
pub fn dismiss_damaged_checklists(host: State<'_, Host>) -> Result<ChecklistsPage, String> {
    checklist_store(&host)?
        .dismiss_damaged()
        .map_err(|error| error.to_string())
}

fn checklist_store(host: &Host) -> Result<ChecklistStore, String> {
    host.with(|running| running.checklists.clone())
}

/// Opens DoreenOS in this PC's browser. With `pair`, on the pairing screen with a new code
/// filled in.
#[tauri::command]
pub fn open_on_this_pc(app: AppHandle, host: State<'_, Host>, pair: bool) -> Result<(), String> {
    let url = host.with(|running| {
        if pair {
            qr_link(&running.app_url, running.state.start_pairing().as_str())
        } else {
            running.app_url.clone()
        }
    })?;
    open_in_browser(&app, &url)
}

/// Opens one of the links under Settings › About. The page only names it, so it can't open
/// anything else.
#[tauri::command]
pub fn open_link(app: AppHandle, name: &str) -> Result<(), String> {
    let repository = updates::repository_page();
    let url = match name {
        "github" => repository,
        "privacy" => format!("{repository}/blob/main/PRIVACY.md"),
        "licences" => format!("{repository}#licences"),
        _ => return Err(format!("There is no link called {name}.")),
    };
    open_in_browser(&app, &url)
}

/// Turns starting at sign-in on or off, and remembers that you chose.
#[tauri::command]
pub fn set_start_with_windows(app: AppHandle, on: bool) -> Result<(), String> {
    change_autostart(&app, on)
}

/// Turns the daily look for a newer version on or off.
#[tauri::command]
pub fn set_update_checks(app: AppHandle, on: bool) {
    change_update_checks(&app, on);
}

/// Turns the VR panel on or off, and remembers it.
#[tauri::command]
pub fn set_vr_panel(vr: State<'_, Vr>, on: bool) -> Result<(), String> {
    vr.turn(on)
}

/// "Try again" on a VR panel that crashed too often.
#[tauri::command]
pub fn restart_vr_panel(vr: State<'_, Vr>) {
    vr.try_again();
}

/// Looks for a newer version now, also while the daily check is off. The answer is in the next
/// [`WindowState`].
#[tauri::command]
pub async fn check_for_update_now(app: AppHandle) -> Result<(), String> {
    look_for_update(&app, true)
        .await
        .map(drop)
        .map_err(|error| {
            warn!("update check failed: {error:#}");
            "GitHub didn't answer. Try again later.".to_owned()
        })
}

#[cfg(test)]
mod tests;
