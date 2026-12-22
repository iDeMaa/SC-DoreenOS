use super::*;

fn problem(text: &str) -> String {
    Layout::parse(text).unwrap_err().to_string()
}

#[test]
fn every_built_in_layout_parses() {
    let layouts = Layouts::built_in();
    for page in [
        Context::Downed,
        Context::OnFoot,
        Context::Eva,
        Context::Quantum,
        Context::Turret,
        Context::Combat,
        Context::Missiles,
        Context::Mining,
        Context::Salvage,
        Context::Scanning,
        Context::Refuel,
        Context::Landed,
        Context::Approach,
        Context::Flight,
        Context::Crew,
    ] {
        assert!(!layouts.get(page).unwrap().panels.is_empty(), "{page:?}");
    }
    // These two are drawn by the device alone.
    assert!(layouts.get(Context::Offline).is_none());
    assert!(layouts.get(Context::NotInGame).is_none());
}

#[test]
fn unknown_fields_and_states_name_the_panel() {
    let unknown = r#"
        [[panel]]
        id = "fuel"
        kind = "readouts"
        items = [{ field = "h2_fual" }]
    "#;
    assert_eq!(problem(unknown), "panel `fuel`: unknown field `h2_fual`");

    let state = r#"
        [[panel]]
        id = "p"
        kind = "procedure"
        rows = [{ text = "Gear", when = { field = "gear", is = "DOWN" } }]
    "#;
    assert_eq!(problem(state), "panel `p`: `gear` can't be `DOWN`");
}

#[test]
fn bad_shapes_are_refused() {
    let bar = r#"
        [[panel]]
        id = "a"
        kind = "readouts"
        items = [{ field = "speed", bar = true }]
    "#;
    assert!(problem(bar).contains("can't have a bar"));

    let number = r#"
        [[panel]]
        id = "a"
        kind = "procedure"
        rows = [{ text = "x", when = { field = "gear", above = 1 } }]
    "#;
    assert!(problem(number).contains("is not a number"));

    let both = r#"
        [[panel]]
        id = "a"
        kind = "procedure"
        rows = [{ text = "x", check = true, when = { field = "lights", is = "on" } }]
    "#;
    assert!(problem(both).contains("exactly one of `when` or `check = true`"));

    let neither = r#"
        [[panel]]
        id = "a"
        kind = "readouts"
        items = [{ label = "X" }]
    "#;
    assert!(problem(neither).contains("exactly one of `field` or `derived`"));

    let not_a_toggle = r#"
        [[panel]]
        id = "a"
        kind = "toggles"
        items = [{ field = "speed" }]
    "#;
    assert!(problem(not_a_toggle).contains("not an on/off setting"));

    let phases = r#"
        [[panel]]
        id = "a"
        kind = "phases"
        field = "qt_state"
        steps = ["IDLE", "JUMPING"]
    "#;
    assert!(problem(phases).contains("has no state `JUMPING`"));
}

#[test]
fn typos_in_keys_and_duplicate_ids_are_refused() {
    assert!(matches!(
        Layout::parse("[[panel]]\nid = \"a\"\nkind = \"readouts\"\ntitel = \"x\""),
        Err(LayoutError::Toml(_))
    ));
    let twice =
        "[[panel]]\nid = \"a\"\nkind = \"readouts\"\n[[panel]]\nid = \"a\"\nkind = \"toggles\"";
    assert_eq!(problem(twice), "panel `a`: the id is used twice");
}

#[test]
fn toggles_take_catalog_labels_unless_overridden() {
    let layout = Layout::parse(
        r#"
        [[panel]]
        id = "t"
        kind = "toggles"
        items = [{ field = "gear" }, { field = "ifcs_coupled", label = "Coupled", button = "CPL" }]
    "#,
    )
    .unwrap();
    let Body::Toggles(items) = &layout.panels[0].body else {
        panic!("not toggles")
    };
    assert_eq!(
        (items[0].label.as_str(), items[0].button.as_str()),
        ("Landing Gear", "GEAR")
    );
    assert_eq!(
        (items[1].label.as_str(), items[1].button.as_str()),
        ("Coupled", "CPL")
    );
}

#[test]
fn power_doors_and_locks_arm_unless_the_layout_says_otherwise() {
    let layout = Layout::parse(
        r#"
        [[panel]]
        id = "t"
        kind = "toggles"
        items = [
          { field = "pwr_engines" },
          { field = "doors_lock", arm = false },
          { field = "lights" },
          { field = "gear", arm = true },
        ]
    "#,
    )
    .unwrap();
    let Body::Toggles(items) = &layout.panels[0].body else {
        panic!("not toggles")
    };
    let arms: Vec<bool> = items.iter().map(|t| t.arm).collect();
    assert_eq!(arms, [true, false, false, true]);
}

#[test]
fn every_built_in_button_has_a_game_action() {
    let layouts = Layouts::built_in();
    for (page, layout) in &layouts.pages {
        for panel in &layout.panels {
            // Chips only show a state; a button with no field is a design button whose
            // action isn't known yet (drawn, never pressable).
            if panel.id.ends_with("_chips") {
                continue;
            }
            if let Body::Toggles(items) = &panel.body {
                // The turret's light amp has no game action of its own in the catalog: its
                // button shows the state and waits for the allowlist.
                for item in items
                    .iter()
                    .filter(|i| i.def.is_some_and(|d| d.id != "turret_light_amp"))
                {
                    assert!(
                        !item.action.is_empty(),
                        "{page:?} {} has no action",
                        item.def.map(|d| d.id).unwrap_or_default()
                    );
                }
            }
        }
    }
}

#[test]
fn overrides_replace_built_ins_and_bad_ones_are_reported() {
    let dir = std::env::temp_dir().join(format!("doreenos-layouts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("flight.toml"),
        "[[panel]]\nid = \"only\"\nkind = \"readouts\"\nitems = [{ field = \"speed\" }]",
    )
    .unwrap();
    std::fs::write(dir.join("approach.toml"), "[[panel]]\nid = 3").unwrap();

    let (layouts, problems) = Layouts::with_overrides(&dir);
    std::fs::remove_dir_all(&dir).unwrap();

    assert_eq!(layouts.get(Context::Flight).unwrap().panels.len(), 1);
    assert!(layouts.get(Context::Approach).unwrap().panels.len() > 1);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("approach.toml"));
}

#[test]
fn action_buttons_need_a_game_action_and_a_button_word() {
    let parse = |items: &str| {
        Layout::parse(&format!(
            "[[panel]]\nid = \"t\"\nkind = \"toggles\"\nitems = [{items}]"
        ))
    };
    let ok = parse(r#"{ action = "v_atc_request", button = "REQ" }"#).unwrap();
    let Body::Toggles(items) = &ok.panels[0].body else {
        panic!("not toggles")
    };
    assert!(items[0].def.is_none());
    assert_eq!((items[0].label.as_str(), items[0].arm), ("REQ", false));

    for bad in [
        r#"{ action = "v_atc_request" }"#,
        r#"{ action = "atc_request", button = "REQ" }"#,
        r#"{ action = "atc_request", field = "gear", button = "REQ" }"#,
        r#"{ label = "REQ" }"#,
    ] {
        assert!(parse(bad).is_err(), "{bad} was accepted");
    }
}

#[test]
fn a_button_word_alone_is_a_design_button_with_no_action() {
    let layout = Layout::parse(
        "[[panel]]\nid = \"t\"\nkind = \"toggles\"\nitems = [{ button = \"DECOY\" }]",
    )
    .unwrap();
    let Body::Toggles(items) = &layout.panels[0].body else {
        panic!("not toggles")
    };
    assert!(items[0].def.is_none());
    assert_eq!(
        (items[0].button.as_str(), items[0].action.as_str()),
        ("DECOY", "")
    );
}

#[test]
fn percent_needs_a_gauge_and_a_bar_range_needs_both_ends() {
    let parse = |item: &str| {
        Layout::parse(&format!(
            "[[panel]]\nid = \"r\"\nkind = \"readouts\"\nitems = [{item}]"
        ))
    };
    assert!(parse(r#"{ field = "health", percent = true }"#).is_ok());
    assert!(parse(r#"{ field = "speed", percent = true }"#).is_err());
    assert!(parse(r#"{ field = "heart_rate", bar = true, bar_min = 0, bar_max = 200 }"#).is_ok());
    assert!(parse(r#"{ field = "heart_rate", bar = true }"#).is_err());
    assert!(parse(r#"{ field = "heart_rate", bar = true, bar_max = 200 }"#).is_err());
    assert!(parse(r#"{ field = "heart_rate", bar = true, bar_min = 9, bar_max = 2 }"#).is_err());
}

#[test]
fn a_field_with_an_action_keeps_its_state_and_fires_that_action() {
    let layout = Layout::parse(
        "[[panel]]\nid = \"t\"\nkind = \"toggles\"\nitems = [{ field = \"turret_light_amp\", action = \"v_light_amplification_toggle\", button = \"LIGHT AMP\" }]",
    )
    .unwrap();
    let Body::Toggles(items) = &layout.panels[0].body else {
        panic!("not toggles")
    };
    assert_eq!(items[0].def.map(|d| d.id), Some("turret_light_amp"));
    assert_eq!(items[0].action, "v_light_amplification_toggle");
}

#[test]
fn a_condition_can_name_several_states_and_rows_a_button() {
    let layout = Layout::parse(
        r#"
        [[panel]]
        id = "p"
        kind = "procedure"
        show_when = { field = "qt_state", is = ["TRAVELING", "COOLDOWN"] }
        rows = [{ text = "Lights", when = { field = "lights", is = "on" }, press = "lights" }]
    "#,
    )
    .unwrap();
    let p = &layout.panels[0];
    assert_eq!(
        p.show_when.as_ref().unwrap().test,
        Test::AnyOf(vec!["TRAVELING".into(), "COOLDOWN".into()])
    );
    let Body::Procedure { rows, .. } = &p.body else {
        panic!("not a procedure")
    };
    assert_eq!(rows[0].press, "lights");
    assert!(
        problem(
            "[[panel]]\nid = \"p\"\nkind = \"procedure\"\nrows = [{ text = \"x\", check = true, press = \"hull\" }]"
        )
        .contains("no button")
    );
    assert!(
        problem(
            "[[panel]]\nid = \"p\"\nkind = \"readouts\"\nshow_when = { field = \"qt_state\", is = [\"NOPE\"] }"
        )
        .contains("NOPE")
    );
}

#[test]
fn a_row_can_follow_the_safe_return_setting() {
    let named = |name: &str| {
        format!(
            "[[panel]]\nid = \"a\"\nkind = \"procedure\"\nrows = [{{ text = \"x\", when = {{ field = \"oxygen\", above = \"{name}\" }} }}]"
        )
    };
    let layout = Layout::parse(&named("safe_return")).unwrap();
    let Body::Procedure { rows, .. } = &layout.panels[0].body else {
        panic!("a procedure");
    };
    assert!(matches!(
        &rows[0].kind,
        RowKind::When { condition, .. } if condition.test == Test::AboveSafeReturn
    ));
    assert!(problem(&named("half")).contains("safe_return"));
}

#[test]
fn the_stamp_changes_when_an_override_is_saved() {
    let dir = std::env::temp_dir().join(format!("dos-stamp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let before = Layouts::stamp(&dir);
    assert!(before.iter().all(Option::is_none));
    std::fs::write(dir.join("flight.toml"), "# empty").unwrap();
    let after = Layouts::stamp(&dir);
    assert_ne!(before, after);
    let (layouts, problems) = Layouts::with_overrides(&dir);
    assert!(problems.is_empty(), "{problems:?}");
    assert!(
        layouts.get(Context::Flight).unwrap().panels.is_empty(),
        "the override wins"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn row_ids_come_from_the_file_or_the_position_and_are_unique() {
    let rows = |rows: &str| {
        Layout::parse(&format!(
            "[[panel]]\nid = \"p\"\nkind = \"procedure\"\nrows = [{rows}]"
        ))
    };
    let layout =
        rows(r#"{ id = "pad", text = "Pad", check = true }, { text = "x", check = true }"#)
            .unwrap();
    let Body::Procedure { rows: read, .. } = &layout.panels[0].body else {
        panic!("not a procedure")
    };
    assert_eq!((read[0].id.as_str(), read[1].id.as_str()), ("pad", "r1"));
    let twice =
        rows(r#"{ id = "a", text = "x", check = true }, { id = "a", text = "y", check = true }"#);
    assert!(twice.unwrap_err().to_string().contains("`a` is used twice"));
}
