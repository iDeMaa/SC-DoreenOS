use super::*;
use doreenos_core::derive::Whereabouts;
use doreenos_core::protocol::View;

fn on(page: Context) -> View {
    View {
        page,
        ..View::default()
    }
}

fn row(id: u32) -> DeviceRow {
    DeviceRow {
        id,
        name: "Test".to_owned(),
        paired_at: 0,
    }
}

#[test]
fn each_connected_device_has_its_own_page() {
    let mut views = Views::from(on(Context::Flight));
    let quantum = View {
        pinned: true,
        ..on(Context::Quantum)
    };
    views.devices.insert(2, quantum);

    let follows = device_state(row(1), true, &views);
    let pinned = device_state(row(2), true, &views);
    let away = device_state(row(2), false, &views);

    assert_eq!(
        (follows.page, follows.pinned),
        (Some(Context::Flight), false)
    );
    assert_eq!((pinned.page, pinned.pinned), (Some(Context::Quantum), true));
    assert_eq!((away.page, away.pinned), (None, false));
}

#[test]
fn before_the_game_there_is_no_ship_or_place() {
    let now = Now::from(&Views::default());

    assert!(!now.in_game);
    assert_eq!((now.ship.as_str(), now.place.as_str()), ("", ""));
}

#[test]
fn in_the_game_the_ship_and_place_show_on_any_page() {
    let mut views = Views::from(on(Context::Combat));
    views.whereabouts = Whereabouts {
        ship: "Cutlass Black".to_owned(),
        place: "Area18".to_owned(),
        system: "Stanton".to_owned(),
    };

    let now = Now::from(&views);

    assert!(now.in_game);
    assert_eq!(now.ship, "Cutlass Black");
    assert_eq!(
        (now.place.as_str(), now.system.as_str()),
        ("Area18", "Stanton")
    );
}

#[test]
fn only_a_refused_passphrase_counts_as_refused() {
    let lost = ConnectionStatus::Disconnected {
        last_error: Some("gone".to_owned()),
    };

    assert_eq!(Link::from(&ConnectionStatus::Connected), Link::Linked);
    assert_eq!(Link::from(&ConnectionStatus::Connecting), Link::Waiting);
    assert_eq!(Link::from(&lost), Link::Waiting);
    assert_eq!(
        Link::from(&ConnectionStatus::Unauthenticated),
        Link::Refused
    );
}

#[test]
fn the_start_choice_is_remembered_for_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let choice = StartChoice::in_dir(dir.path());
    assert!(!choice.made());

    choice.remember();

    assert!(StartChoice::in_dir(dir.path()).made());
}

#[test]
fn the_page_can_send_every_kind_of_change() {
    // As ui/pages/checklists.js writes them.
    for edit in [
        r#"{"do":"add","list":"eva","text":"Wave"}"#,
        r#"{"do":"reword","list":"eva","step":"a","text":"Wave"}"#,
        r#"{"do":"delete","list":"eva","step":"a"}"#,
        r#"{"do":"restore","list":"eva","step":"a","text":"Wave","to":2}"#,
        r#"{"do":"move","list":"eva","step":"a","to":0}"#,
        r#"{"do":"set_hidden","list":"eva","step":"a","hidden":true}"#,
        r#"{"do":"reset","list":"eva"}"#,
    ] {
        let read = serde_json::from_str::<Edit>(edit);

        assert!(read.is_ok(), "{edit}: {read:?}");
    }
}
