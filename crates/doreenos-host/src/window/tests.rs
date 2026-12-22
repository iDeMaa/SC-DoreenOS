use super::*;
use doreenos_core::view::{Severity, Size};

fn readout(id: &str, text: &str) -> Readout {
    Readout {
        id: id.to_owned(),
        label: String::new(),
        text: text.to_owned(),
        unit: String::new(),
        severity: Severity::Normal,
        size: Size::M,
        bar: None,
        at: None,
        since: None,
    }
}

fn location(place: &str, system: &str) -> Vec<Panel> {
    vec![Panel::Readouts {
        id: "location".to_owned(),
        title: String::new(),
        items: vec![
            readout("location", place),
            readout("location_system", system),
        ],
    }]
}

#[test]
fn a_place_names_its_star_system_once() {
    assert_eq!(place(&location("Area18", "Stanton")), "Area18, Stanton");
    assert_eq!(place(&location("Stanton", "Stanton")), "Stanton");
}

#[test]
fn an_unknown_place_is_left_out() {
    assert_eq!(place(&location("—", "Stanton")), "Stanton");
    assert_eq!(place(&location("—", "—")), "");
    assert_eq!(place(&[]), "");
}

#[test]
fn before_the_game_the_screen_has_no_ship_or_place() {
    let screen = Screen::from(&View::default());

    assert_eq!(screen.page, Context::Offline);
    assert_eq!(screen.ship, "");
    assert_eq!(screen.place, "");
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
