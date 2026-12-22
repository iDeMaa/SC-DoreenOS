use super::*;

const SIZE: PhysicalSize<u32> = PhysicalSize::new(360, 480);

/// A 24 px icon with its top left corner at `x`, `y`.
fn icon(x: f64, y: f64) -> PhysicalRect<f64, f64> {
    PhysicalRect {
        position: PhysicalPosition::new(x, y),
        size: PhysicalSize::new(24.0, 24.0),
    }
}

fn area(x: i32, y: i32, width: u32, height: u32) -> PhysicalRect<i32, u32> {
    PhysicalRect {
        position: PhysicalPosition::new(x, y),
        size: PhysicalSize::new(width, height),
    }
}

fn placed(icon: PhysicalRect<f64, f64>, area: PhysicalRect<i32, u32>) -> (i32, i32) {
    place(icon, area, SIZE, 12.0).into()
}

#[test]
fn the_panel_sits_next_to_the_taskbar_on_any_side() {
    // A 1920x1080 screen with a 48 px taskbar.
    let bottom = placed(icon(1700.0, 1044.0), area(0, 0, 1920, 1032));
    let top = placed(icon(1700.0, 12.0), area(0, 48, 1920, 1032));
    let left = placed(icon(12.0, 1000.0), area(48, 0, 1872, 1080));
    let right = placed(icon(1884.0, 1000.0), area(0, 0, 1872, 1080));

    assert_eq!(bottom, (1532, 1032 - 12 - 480));
    assert_eq!(top, (1532, 48 + 12));
    assert_eq!(left, (48 + 12, 1080 - 12 - 480));
    assert_eq!(right, (1872 - 12 - 360, 1080 - 12 - 480));
}

#[test]
fn an_icon_in_the_corner_keeps_the_panel_on_the_screen() {
    let at = placed(icon(1890.0, 1044.0), area(0, 0, 1920, 1032));

    assert_eq!(at, (1920 - 12 - 360, 540));
}

#[test]
fn a_second_monitor_at_the_left_has_negative_positions() {
    let at = placed(icon(-100.0, 1044.0), area(-1920, 0, 1920, 1032));

    assert_eq!(at, (-12 - 360, 540));
}

#[test]
fn an_icon_among_the_hidden_ones_stays_uncovered() {
    let screen = area(0, 0, 1920, 1032);

    assert_eq!(placed(icon(1600.0, 950.0), screen).1, 950 - 12 - 480);
    // No room above, as with a taskbar at the top.
    assert_eq!(placed(icon(1600.0, 100.0), screen).1, 100 + 24 + 12);
}

#[test]
fn a_small_screen_keeps_the_top_of_the_panel_visible() {
    assert_eq!(placed(icon(300.0, 410.0), area(0, 0, 340, 400)), (12, 12));
}

#[test]
fn a_click_opens_the_panel_and_the_next_one_closes_it() {
    let mut clicks = Clicks::default();
    let now = Instant::now();

    clicks.press(false, now);
    assert!(clicks.release());

    clicks.press(true, now);
    assert!(!clicks.release());
}

#[test]
fn a_panel_closed_by_the_press_itself_does_not_open_again() {
    let mut clicks = Clicks::default();
    let now = Instant::now();
    clicks.closed(now);

    clicks.press(false, now + Duration::from_millis(20));

    // However long the button is held.
    assert!(!clicks.release());
}

#[test]
fn a_panel_closed_earlier_opens_again() {
    let mut clicks = Clicks::default();
    let now = Instant::now();
    clicks.closed(now);

    clicks.press(false, now + Duration::from_secs(1));

    assert!(clicks.release());
}
