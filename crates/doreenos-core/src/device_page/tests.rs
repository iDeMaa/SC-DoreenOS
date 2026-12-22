use super::*;
use Context::{Combat, Downed, Eva, Flight, Landed, NotInGame, Offline, OnFoot, Quantum};

fn pinned(page: Context) -> DevicePage {
    let mut device = DevicePage::default();
    device.choose(Some(page));
    device
}

#[test]
fn without_a_pin_the_device_follows_auto() {
    let device = DevicePage::default();
    for auto in [Flight, Combat, OnFoot, Downed] {
        assert_eq!(device.shown(auto), auto);
        assert!(!device.is_pinned(auto));
    }
}

#[test]
fn a_pin_holds_in_the_seat_on_foot_and_in_eva() {
    let device = pinned(Quantum);
    for auto in [Flight, Combat, OnFoot, Eva, Landed] {
        assert_eq!(device.shown(auto), Quantum, "{auto:?}");
        assert!(device.is_pinned(auto));
    }
}

#[test]
fn urgent_pages_cover_the_pin_but_do_not_end_it() {
    let device = pinned(Quantum);
    for auto in [Downed, Offline, NotInGame] {
        assert_eq!(device.shown(auto), auto);
        assert!(!device.is_pinned(auto));
        assert_eq!(device.pin(), Some(Quantum));
    }
}

#[test]
fn another_page_or_auto_ends_the_pin() {
    let mut device = pinned(Quantum);
    device.choose(Some(Landed));
    assert_eq!(device.shown(Flight), Landed);
    device.choose(None);
    assert_eq!(device.shown(Flight), Flight);
}
