//! The tray icon. A left click opens the tray panel: a small window of our own at the icon
//! (`ui/tray.html`), with the status and the most used buttons. A right click opens a short menu
//! drawn by Windows, which also works if the panel ever fails.
//!
//! The panel is made on the click and removed when it closes, so it uses no memory while you play.

use std::time::Instant;

use tauri::menu::{MenuBuilder, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::Color;
use tauri::{LogicalSize, PhysicalPosition, PhysicalRect, PhysicalSize, Rect, Theme};

use super::*;

/// The panel's label: Tauri's name for it, also in `capabilities/default.json`.
const LABEL: &str = "tray";

/// The panel's width, and its height until the page says how tall it is.
const WIDTH: f64 = 360.0;
const FIRST_HEIGHT: f64 = 480.0;

/// The space between the panel and the taskbar or the edge of the screen.
const GAP: f64 = 12.0;

/// A press on the icon first takes the focus from an open panel, which closes it. A panel that
/// closed this recently was closed by that same press.
const SAME_PRESS: Duration = Duration::from_millis(300);

/// What a click on the icon has to know.
#[derive(Default)]
struct Panel {
    /// Where the icon was at the last click, in screen pixels.
    icon: Mutex<Option<PhysicalRect<f64, f64>>>,
    clicks: Mutex<Clicks>,
}

/// Tells a click that opens the panel from one that closes it.
#[derive(Debug, Default)]
struct Clicks {
    closed_at: Option<Instant>,
    /// The mouse button is down, and the panel was open when it went down.
    closing: bool,
}

impl Clicks {
    fn closed(&mut self, now: Instant) {
        self.closed_at = Some(now);
    }

    /// The mouse button went down on the icon. `open`: the panel is open now.
    fn press(&mut self, open: bool, now: Instant) {
        let just_closed = self
            .closed_at
            .is_some_and(|at| now.duration_since(at) < SAME_PRESS);
        self.closing = open || just_closed;
    }

    /// The mouse button went up. `true` if the panel should be open now.
    fn release(&mut self) -> bool {
        !std::mem::take(&mut self.closing)
    }
}

/// Builds the tray icon and its menu, and says what a click does.
pub fn build(app: &AppHandle) -> tauri::Result<()> {
    app.manage(Panel::default());
    let open = MenuItem::with_id(app, "open", "Open DoreenOS", true, None::<&str>)?;
    let pair = MenuItem::with_id(app, "pair", "Pair a device", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit DoreenOS", true, None::<&str>)?;
    let menu = MenuBuilder::new(app)
        .items(&[&open, &pair])
        .separator()
        .item(&quit)
        .build()?;

    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("DoreenOS")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => window::open(app, "home"),
            "pair" => window::open(app, "pair"),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                rect,
                button: MouseButton::Left,
                button_state,
                ..
            } = event
            {
                left_click(tray.app_handle(), rect, button_state);
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn left_click(app: &AppHandle, icon: Rect, button: MouseButtonState) {
    let panel = app.state::<Panel>();
    let open = app.get_webview_window(LABEL).is_some();
    match button {
        MouseButtonState::Down => panel.clicks.lock().unwrap().press(open, Instant::now()),
        MouseButtonState::Up => {
            let should_open = panel.clicks.lock().unwrap().release();
            if !should_open {
                close(app);
            } else if !open {
                // Windows gives screen pixels, so the scale doesn't matter.
                *panel.icon.lock().unwrap() = Some(PhysicalRect {
                    position: icon.position.to_physical(1.0),
                    size: icon.size.to_physical(1.0),
                });
                create(app);
            }
        }
    }
}

/// Makes the panel, still hidden: the page shows it with [`fit_tray_panel`] once it is drawn, so
/// you never see it empty or in the wrong place.
fn create(app: &AppHandle) {
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("tray.html".into()))
        .title("DoreenOS")
        .inner_size(WIDTH, FIRST_HEIGHT)
        .visible(false)
        .focused(false)
        .decorations(false)
        // Windows would draw round corners and a second border with it.
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .theme(Some(Theme::Dark))
        .background_color(Color(8, 9, 11, 255))
        .build();
    let window = match built {
        Ok(window) => window,
        Err(error) => {
            error!(%error, "could not open the tray panel");
            return;
        }
    };
    let app = app.clone();
    window.on_window_event(move |event| match event {
        // You clicked somewhere else. While it's still hidden, the focus says nothing.
        WindowEvent::Focused(false) if is_shown(&app) => close(&app),
        WindowEvent::Destroyed => {
            let panel = app.state::<Panel>();
            panel.clicks.lock().unwrap().closed(Instant::now());
        }
        _ => {}
    });
}

fn is_shown(app: &AppHandle) -> bool {
    app.get_webview_window(LABEL)
        .is_some_and(|window| window.is_visible().unwrap_or(false))
}

fn close(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.close();
    }
}

/// Gives the panel the height its page needs and puts it at the icon. The first time also shows
/// it. `async`, like the commands below: they wait for the main thread, so they can't run on it.
#[tauri::command(async)]
pub fn fit_tray_panel(app: AppHandle, window: WebviewWindow, height: f64) -> Result<(), String> {
    fit(&app, &window, height).map_err(|error| {
        error!(%error, "could not show the tray panel");
        error.to_string()
    })
}

fn fit(app: &AppHandle, window: &WebviewWindow, height: f64) -> tauri::Result<()> {
    let icon = *app.state::<Panel>().icon.lock().unwrap();
    let monitor = match icon.map(center) {
        Some(at) => app.monitor_from_point(at.x, at.y)?,
        None => None,
    };
    let monitor = match monitor {
        Some(monitor) => Some(monitor),
        None => app.primary_monitor()?,
    };
    if let (Some(icon), Some(monitor)) = (icon, monitor) {
        let scale = monitor.scale_factor();
        let area = monitor.work_area();
        let highest = f64::from(area.size.height) / scale - 2.0 * GAP;
        let size = LogicalSize::new(WIDTH, height.min(highest)).to_physical(scale);
        let at = place(icon, *area, size, GAP * scale);
        window.set_position(at)?;
        window.set_size(size)?;
        // Again: arriving on a monitor with another scale, Windows resizes and moves the panel.
        window.set_position(at)?;
    }
    if !window.is_visible()? {
        window.show()?;
        window.set_focus()?;
    }
    Ok(())
}

fn center(rect: PhysicalRect<f64, f64>) -> PhysicalPosition<f64> {
    PhysicalPosition::new(
        rect.position.x + rect.size.width / 2.0,
        rect.position.y + rect.size.height / 2.0,
    )
}

/// The panel's top left corner, all in screen pixels. `area` is the monitor without its taskbar.
///
/// The panel is centred on the icon and then moved into the area, which puts it next to the
/// taskbar on any side. An icon inside the area (the flyout with hidden icons, or a taskbar that
/// hides itself) would end up under the panel, so there it goes above the icon, or below it when
/// there's no room above.
fn place(
    icon: PhysicalRect<f64, f64>,
    area: PhysicalRect<i32, u32>,
    size: PhysicalSize<u32>,
    gap: f64,
) -> PhysicalPosition<i32> {
    let (width, height) = (f64::from(size.width), f64::from(size.height));
    let left = f64::from(area.position.x);
    let top = f64::from(area.position.y);
    let right = left + f64::from(area.size.width);
    let bottom = top + f64::from(area.size.height);
    let icon_center = center(icon);

    let inside = (left..right).contains(&icon_center.x) && (top..bottom).contains(&icon_center.y);
    let above = icon.position.y - gap - height;
    let y = if !inside {
        icon_center.y - height / 2.0
    } else if above >= top + gap {
        above
    } else {
        icon.position.y + icon.size.height + gap
    };
    let x = icon_center.x - width / 2.0;
    // `min` before `max`: in a very small area the top left corner stays visible.
    PhysicalPosition::new(
        x.min(right - gap - width).max(left + gap).round() as i32,
        y.min(bottom - gap - height).max(top + gap).round() as i32,
    )
}

/// Closes the panel, for Esc.
#[tauri::command(async)]
pub fn close_tray_panel(app: AppHandle) {
    close(&app);
}

/// Opens the DoreenOS window on `page` and closes the panel.
#[tauri::command(async)]
pub fn open_page(app: AppHandle, page: &str) {
    window::open(&app, page);
    close(&app);
}

#[tauri::command]
pub fn quit(app: AppHandle) {
    app.exit(0);
}

#[cfg(test)]
mod tests;
