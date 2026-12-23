use super::*;
use serde_json::{Value, json};

fn approach_view() -> View {
    View {
        rev: 7,
        page: Context::Approach,
        pinned: false,
        pin: None,
        auto: Context::Approach,
        game: Connection::Connected,
        traveling: false,
        missile: None,
        critical: Vec::new(),
        volatile: None,
        content: PageView::default(),
    }
}

/// Serialises any message and parses it back into a JSON value we can compare.
fn to_value<T: Serialize>(msg: &T) -> Value {
    serde_json::to_value(msg).expect("message serialises")
}

// ---- PC to tablet: the exact JSON shape the tablet relies on ----

#[test]
fn hello_has_the_documented_shape() {
    let msg = ServerMessage::Hello { protocol: 1 };
    assert_eq!(to_value(&msg), json!({"type": "hello", "protocol": 1}));
}

#[test]
fn view_is_flat_with_a_type_tag() {
    let msg = ServerMessage::View(approach_view());
    assert_eq!(
        to_value(&msg),
        json!({
            "type": "view",
            "rev": 7,
            "page": "approach",
            "pinned": false,
            "auto": "approach",
            "game": "connected",
            "annunciators": [],
            "panels": []
        })
    );
}

#[test]
fn traveling_is_sent_only_while_true() {
    let view = View {
        traveling: true,
        ..approach_view()
    };
    assert_eq!(to_value(&view)["traveling"], json!(true));
    assert!(to_value(&approach_view()).get("traveling").is_none());
}

#[test]
fn takeovers_and_the_volatile_timer_are_sent_only_while_on() {
    let view = View {
        missile: Some(1_797_945_000_000),
        critical: vec![Critical {
            id: "oxygen".into(),
            at: 1_797_945_000_500,
            text: "40".into(),
            notes: vec!["TURN BACK".into(), "~9 min left".into()],
        }],
        volatile: Some(1_797_945_100_000),
        ..approach_view()
    };
    let sent = to_value(&view);
    assert_eq!(sent["missile"], json!(1_797_945_000_000_i64));
    assert_eq!(
        sent["critical"],
        json!([{
            "id": "oxygen",
            "at": 1_797_945_000_500_i64,
            "text": "40",
            "notes": ["TURN BACK", "~9 min left"]
        }])
    );
    assert_eq!(sent["volatile"], json!(1_797_945_100_000_i64));
    let quiet = to_value(&approach_view());
    assert!(quiet.get("volatile").is_none());
    assert!(quiet.get("missile").is_none() && quiet.get("critical").is_none());
}

#[test]
fn heartbeat_has_the_documented_shape() {
    let msg = ServerMessage::Heartbeat { rev: 7 };
    assert_eq!(to_value(&msg), json!({"type": "heartbeat", "rev": 7}));
}

#[test]
fn multi_word_names_are_snake_case() {
    let view = View {
        rev: 1,
        page: Context::NotInGame,
        pinned: true,
        game: Connection::NotConnected,
        ..View::default()
    };
    let value = to_value(&view);
    assert_eq!(value["page"], "not_in_game");
    assert_eq!(value["game"], "not_connected");
}

#[test]
fn every_page_name_round_trips() {
    use Context::*;
    let pages = [
        Offline, NotInGame, Downed, OnFoot, Eva, Quantum, Turret, Combat, Missiles, Mining,
        Salvage, Scanning, Refuel, Landed, Approach, Flight, Crew,
    ];
    for page in pages {
        let text = serde_json::to_string(&page).unwrap();
        let back: Context = serde_json::from_str(&text).unwrap();
        assert_eq!(back, page, "{text} did not read back");
    }
}

// ---- Reading messages back ----

#[test]
fn view_reads_back_to_the_same_value() {
    let text = serde_json::to_string(&ServerMessage::View(approach_view())).unwrap();
    let back: ServerMessage = serde_json::from_str(&text).unwrap();
    match back {
        ServerMessage::View(view) => assert_eq!(view, approach_view()),
        _ => panic!("expected a view, got {text}"),
    }
}

#[test]
fn client_hello_reads_from_tablet_json() {
    let msg: ClientMessage = serde_json::from_str(r#"{"type":"hello","client":"tablet"}"#).unwrap();
    let ClientMessage::Hello { client } = msg else {
        panic!("not a hello")
    };
    assert_eq!(client, "tablet");
}

#[test]
fn client_hello_writes_the_documented_shape() {
    let msg = ClientMessage::Hello {
        client: "tablet".into(),
    };
    assert_eq!(to_value(&msg), json!({"type": "hello", "client": "tablet"}));
}

// ---- Bad input is refused, not guessed ----

#[test]
fn unknown_message_type_is_an_error() {
    let result = serde_json::from_str::<ClientMessage>(r#"{"type":"tap","button":3}"#);
    assert!(result.is_err());
}

#[test]
fn missing_type_tag_is_an_error() {
    let result = serde_json::from_str::<ClientMessage>(r#"{"client":"tablet"}"#);
    assert!(result.is_err());
}

#[test]
fn unknown_page_name_is_an_error() {
    let result = serde_json::from_str::<Context>(r#""warp_drive""#);
    assert!(result.is_err());
}

// ---- Presses ----

#[test]
fn press_has_the_documented_shape() {
    let msg: ClientMessage = serde_json::from_value(
        json!({"type": "press", "seq": 12, "page": "flight", "item": "lights"}),
    )
    .expect("a press parses");
    assert_eq!(
        msg,
        ClientMessage::Press {
            seq: 12,
            page: Context::Flight,
            item: "lights".into(),
            hold_ms: None,
        }
    );
}

#[test]
fn a_held_press_carries_its_hold_time() {
    let msg: ClientMessage = serde_json::from_value(json!(
        {"type": "press", "seq": 3, "page": "scanning", "item": "v_invoke_ping", "hold_ms": 1500}
    ))
    .expect("a held press parses");
    assert!(matches!(
        msg,
        ClientMessage::Press {
            hold_ms: Some(1500),
            ..
        }
    ));
}

#[test]
fn press_result_has_the_documented_shape() {
    let sent = ServerMessage::PressResult {
        seq: 12,
        outcome: PressOutcome::Sent,
    };
    assert_eq!(
        to_value(&sent),
        json!({"type": "press_result", "seq": 12, "outcome": "sent"})
    );
    let refused = ServerMessage::PressResult {
        seq: 13,
        outcome: PressOutcome::StalePage,
    };
    assert_eq!(to_value(&refused)["outcome"], "stale_page");
}

#[test]
fn a_press_without_an_item_is_rejected() {
    let parsed: Result<ClientMessage, _> =
        serde_json::from_value(json!({"type": "press", "seq": 1, "page": "flight"}));
    assert!(parsed.is_err());
}

#[test]
fn pin_and_follow_auto_parse() {
    let pin: ClientMessage = serde_json::from_str(r#"{"type":"pin","page":"quantum"}"#).unwrap();
    assert_eq!(
        pin,
        ClientMessage::Pin {
            page: Context::Quantum
        }
    );
    let auto: ClientMessage = serde_json::from_str(r#"{"type":"follow_auto"}"#).unwrap();
    assert_eq!(auto, ClientMessage::FollowAuto);
}

#[test]
fn contract_is_sent_with_the_view_and_left_out_when_none() {
    let mut view = approach_view();
    assert!(
        to_value(&ServerMessage::View(view.clone()))
            .get("contract")
            .is_none()
    );

    view.content.contract = Some(crate::view::Contract {
        title: "Deliver cargo".into(),
        giver: String::new(),
        objective: "Pick up 3 boxes".into(),
        done: 1,
        total: 4,
        ends_at_unix_ms: None,
    });
    assert_eq!(
        to_value(&ServerMessage::View(view))["contract"],
        json!({"title": "Deliver cargo", "objective": "Pick up 3 boxes", "done": 1, "total": 4})
    );
}

#[test]
fn a_settings_ask_reads() {
    let read: ClientMessage =
        serde_json::from_value(json!({"type": "settings", "seq": 1, "ask": {"do": "read"}}))
            .unwrap();
    assert_eq!(
        read,
        ClientMessage::Settings {
            seq: 1,
            ask: SettingsAsk::Read
        }
    );
}

#[test]
fn a_device_cannot_pair_or_touch_the_game_link() {
    // By design: pairing, forgetting devices, the passphrase, the port, the link test and
    // setup stay on the PC. The protocol has no such asks, so the PC drops them unread.
    for ask in [
        r#"{"do":"pair_new"}"#,
        r#"{"do":"forget","id":1}"#,
        r#"{"do":"set_passphrase","passphrase":"x"}"#,
        r#"{"do":"set_port","port":2950}"#,
        r#"{"do":"test_link"}"#,
        r#"{"do":"run_setup"}"#,
    ] {
        assert!(serde_json::from_str::<SettingsAsk>(ask).is_err(), "{ask}");
    }
}

#[test]
fn a_settings_reply_is_flat() {
    let reply = SettingsReply {
        ok: true,
        text: "SAVED".into(),
        ..SettingsReply::default()
    };
    let msg = ServerMessage::Settings { seq: 2, reply };
    assert_eq!(
        to_value(&msg),
        json!({"type": "settings", "seq": 2, "ok": true, "text": "SAVED"})
    );
}

#[test]
fn logbook_asks_and_answers_have_the_documented_shape() {
    let ask = |ask: Value| {
        let msg = json!({"type": "logbook", "seq": 4, "ask": ask});
        match serde_json::from_value(msg).expect("a logbook ask parses") {
            ClientMessage::Logbook { seq: 4, ask } => ask,
            other => panic!("not a logbook ask: {other:?}"),
        }
    };
    assert_eq!(
        ask(json!({"what": "sessions"})),
        LogbookAsk::Sessions { before: None }
    );
    assert_eq!(
        ask(json!({"what": "sessions", "before": 9})),
        LogbookAsk::Sessions { before: Some(9) }
    );
    assert_eq!(
        ask(json!({"what": "session", "started": 9})),
        LogbookAsk::Session { started: 9 }
    );
    assert_eq!(
        ask(json!({"what": "trends", "last": 10})),
        LogbookAsk::Trends { last: 10 }
    );
    let reply = LogbookReply::Failed {
        text: "SESSION NOT FOUND".into(),
    };
    assert_eq!(
        to_value(&ServerMessage::Logbook { seq: 4, reply }),
        json!({
            "type": "logbook",
            "seq": 4,
            "reply": {"what": "failed", "text": "SESSION NOT FOUND"}
        })
    );
}
