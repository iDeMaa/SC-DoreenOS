use super::*;
use crate::context::Context;
use crate::frames::{AnnunciatorState, FrameBuilder};
use crate::layout::Layouts;
use sc_telemetry_proto::v1::QuantumTravelState;

fn page(frame: &Frame, text: &str) -> PageView {
    build(Some(frame), Some(&Layout::parse(text).unwrap()))
}

fn readouts(view: &PageView) -> &[Readout] {
    match &view.panels[0] {
        Panel::Readouts { items, .. } => items,
        other => panic!("not readouts: {other:?}"),
    }
}

fn cutlass() -> FrameBuilder {
    FrameBuilder::in_ship("Cutlass Black", "Drake Interplanetary")
}

#[test]
fn speed_shows_in_metres_per_second() {
    let frame = cutlass().flying(212.46, 900.0).build();
    let view = page(
        &frame,
        "[[panel]]\nid = \"s\"\nkind = \"readouts\"\nitems = [{ field = \"speed\" }]",
    );
    let speed = &readouts(&view)[0];
    assert_eq!((speed.text.as_str(), speed.unit.as_str()), ("212.5", "m/s"));
}

#[test]
fn fuel_turns_warning_then_danger_with_a_bar() {
    let layout =
        "[[panel]]\nid = \"f\"\nkind = \"readouts\"\nitems = [{ field = \"h2_fuel\", bar = true }]";
    let at = |h2| readouts(&page(&cutlass().fuel(h2, 1.0).build(), layout))[0].clone();

    let full = at(0.9);
    assert_eq!((full.text.as_str(), full.unit.as_str()), ("90", "%"));
    assert_eq!(full.severity, Severity::Normal);
    assert_eq!(full.bar.unwrap().max, 100.0);
    assert_eq!(at(0.4).severity, Severity::Warning);
    assert_eq!(at(0.1).severity, Severity::Danger);
}

#[test]
fn missing_values_and_derived_values_show_no_data() {
    let layout = r#"
        [[panel]]
        id = "j"
        kind = "readouts"
        items = [{ field = "qt_eta" }, { derived = "range", label = "RANGE", unit = "km" }]
    "#;
    let view = page(&cutlass().build(), layout);
    for item in readouts(&view) {
        assert_eq!(
            (item.text.as_str(), item.severity),
            (NO_DATA, Severity::NoData)
        );
    }
}

#[test]
fn the_ship_strip_and_lamps_come_from_the_vehicle() {
    let frame = cutlass()
        .nav_mode(true, false)
        .prox_lamp(AnnunciatorState::MinorFlashing)
        .build();
    let view = build(Some(&frame), None);
    let ship = view.ship.unwrap();
    assert_eq!(ship.name, "Cutlass Black");
    assert_eq!(ship.maker, "Drake Interplanetary");
    assert_eq!(ship.role, "PILOT");
    assert_eq!((ship.mode.as_str(), ship.spooled), ("NAV", false));

    assert_eq!(view.annunciators.len(), 10);
    let prox = view
        .annunciators
        .iter()
        .find(|a| a.id == "ann_prox")
        .unwrap();
    assert_eq!((prox.severity, prox.flashing), (Severity::Warning, true));
    assert!(view.panels.is_empty());
}

#[test]
fn on_foot_or_without_a_frame_there_is_no_ship() {
    let view = build(Some(&FrameBuilder::on_foot().build()), None);
    assert!(view.ship.is_none() && view.annunciators.is_empty());
    let empty = build(None, None);
    assert!(empty.ship.is_none() && empty.panels.is_empty() && empty.player.is_empty());
    // The header's ATC button is on every page, even without a frame.
    assert_eq!(empty.header.len(), 1);
}

#[test]
fn toggles_show_state_and_availability() {
    let mut frame = cutlass().gear(true).build();
    let settings = frame
        .vehicle
        .as_mut()
        .unwrap()
        .state
        .as_mut()
        .unwrap()
        .flight
        .as_mut()
        .unwrap()
        .settings
        .as_mut()
        .unwrap();
    settings.ifcs_esp = Some(sc_telemetry_proto::v1::Availability {
        enabled: false,
        active: false,
    });
    // The game sends enabled: false for settings every ship has: the state still shows.
    settings.ifcs_coupled = Some(sc_telemetry_proto::v1::Availability {
        enabled: false,
        active: true,
    });

    let view = page(
        &frame,
        "[[panel]]\nid = \"t\"\nkind = \"toggles\"\nitems = [{ field = \"gear\" }, { field = \"ifcs_esp\" }, { field = \"doors_open\" }, { field = \"vtol\" }, { field = \"ifcs_coupled\" }]",
    );
    let Panel::Toggles { items, .. } = &view.panels[0] else {
        panic!()
    };
    assert_eq!(
        (items[0].text.as_str(), items[0].on),
        ("DEPLOYED", Some(true))
    );
    assert_eq!(
        (items[1].text.as_str(), items[1].on, items[1].available),
        ("OFF", Some(false), false)
    );
    assert_eq!(
        (items[2].text.as_str(), items[2].on),
        ("CLOSED", Some(false))
    );
    assert_eq!(items[3].on, Some(false));
    assert_eq!((items[4].text.as_str(), items[4].on), ("ON", Some(true)));
}

#[test]
fn procedure_rows_tick_from_telemetry() {
    let layout = r#"
        [[panel]]
        id = "p"
        kind = "procedure"
        code = "PROC 07"
        rows = [
          { text = "Gear down", when = { field = "gear", is = "DEPLOYED" }, value = "gear" },
          { text = "Slow", when = { field = "speed", below = 50 }, value = "speed" },
          { text = "Pad", check = true },
        ]
    "#;
    let view = page(&cutlass().gear(false).flying(80.0, 50.0).build(), layout);
    let Panel::Procedure { rows, code, .. } = &view.panels[0] else {
        panic!()
    };
    assert_eq!(code, "PROC 07");
    let states: Vec<_> = rows.iter().map(|r| (r.state, r.value.as_str())).collect();
    assert_eq!(
        states,
        [
            (RowState::Open, "RETRACTED"),
            (RowState::Open, "80.0 m/s"),
            (RowState::Check, "")
        ]
    );

    let view = page(&cutlass().gear(true).flying(20.0, 10.0).build(), layout);
    let Panel::Procedure { rows, .. } = &view.panels[0] else {
        panic!()
    };
    assert_eq!(
        (rows[0].state, rows[1].state),
        (RowState::Done, RowState::Done)
    );
}

#[test]
fn landed_sends_both_procedures_and_the_phase_to_open() {
    let layouts = Layouts::built_in();
    let landed = layouts.get(Context::Landed);
    let view = |engines| {
        let frame = cutlass().landed().power(engines, true, true).build();
        let mut d = crate::derive::Deriver::default();
        d.update(
            Some(&frame),
            &crate::snapshot::Snapshot::from_frame(&frame),
            std::time::Instant::now(),
            0,
        );
        build_with(Some(&frame), landed, &d.values())
    };
    let procedures = |v: &PageView| -> Vec<String> {
        v.panels
            .iter()
            .filter_map(|p| match p {
                Panel::Procedure { id, .. } => Some(id.clone()),
                _ => None,
            })
            .collect()
    };
    let phase = |v: &PageView| -> String {
        v.panels
            .iter()
            .find_map(|p| match p {
                Panel::Readouts { id, items, .. } if id == "phase" => Some(items[0].text.clone()),
                _ => None,
            })
            .unwrap()
    };
    // Nothing seen yet: engine power decides.
    let off = view(false);
    assert_eq!(procedures(&off), ["preflight", "shutdown"]);
    assert_eq!(phase(&off), "preflight");
    assert_eq!(phase(&view(true)), "shutdown");
}

#[test]
fn quantum_phases_light_the_current_state() {
    let layouts = Layouts::built_in();
    let frame = cutlass()
        .quantum(QuantumTravelState::Traveling, 1.0, 1.0)
        .jump("ArcCorp", Some((13_600_000_000.0, 75.0)))
        .build();
    let view = build(Some(&frame), layouts.get(Context::Quantum));
    let current = view.panels.iter().find_map(|p| match p {
        Panel::Phases { current, .. } => Some(*current),
        _ => None,
    });
    assert_eq!(current, Some(Some(2)));
}

#[test]
fn summarised_values_keep_their_own_unit() {
    let frame = cutlass()
        .quantum(QuantumTravelState::Traveling, 1.0, 1.0)
        .jump("ArcCorp", Some((13_600_000_000.0, 75.0)))
        .build();
    let layout = "[[panel]]\nid = \"j\"\nkind = \"readouts\"\nitems = [{ field = \"qt_dist\" }, { field = \"qt_eta\" }]";
    let view = page(&frame, layout);
    let items = readouts(&view);
    assert_eq!(
        (items[0].text.as_str(), items[0].unit.as_str()),
        ("13.60 Gm", "")
    );
    assert_eq!(
        (items[1].text.as_str(), items[1].unit.as_str()),
        ("1:15", "")
    );
}

#[test]
fn speed_without_data_still_says_metres_per_second() {
    let layout = "[[panel]]\nid = \"s\"\nkind = \"readouts\"\nitems = [{ field = \"speed\" }]";
    let view = build(None, Some(&Layout::parse(layout).unwrap()));
    assert_eq!(readouts(&view)[0].unit, "m/s");
}

#[test]
fn action_buttons_have_no_state_and_carry_their_action() {
    let frame = cutlass().build();
    let view = page(
        &frame,
        "[[panel]]\nid = \"t\"\nkind = \"toggles\"\nitems = [{ action = \"v_atc_request\", button = \"REQ LANDING\", label = \"Request landing\" }, { field = \"lights\" }]",
    );
    let Panel::Toggles { items, .. } = &view.panels[0] else {
        panic!()
    };
    let req = &items[0];
    assert_eq!(req.id, "v_atc_request");
    assert_eq!(req.action, "v_atc_request");
    assert!(req.momentary && req.on.is_none() && req.text.is_empty() && !req.arm);
    assert_eq!(
        (req.label.as_str(), req.button.as_str()),
        ("Request landing", "REQ LANDING")
    );
    assert!(!items[1].momentary);
    assert_eq!(items[1].action, "v_lights");
}

#[test]
fn the_contract_keeps_what_the_hud_shows() {
    let details = sc_telemetry_proto::v1::ContractDetails {
        contract_id: "x".into(),
        title: "Deliver cargo".into(),
        giver_name: "Covalex".into(),
        current_objective: Some(sc_telemetry_proto::v1::ContractObjective {
            text: "Pick up 3/5 boxes".into(),
        }),
        objectives_completed: 1,
        objectives_total: 3,
        ends_at_unix_ms: Some(1_800_000_000_000),
    };
    assert_eq!(
        contract(&details),
        Contract {
            title: "Deliver cargo".into(),
            giver: "Covalex".into(),
            objective: "Pick up 3/5 boxes".into(),
            done: 1,
            total: 3,
            ends_at_unix_ms: Some(1_800_000_000_000),
        }
    );
}

#[test]
fn low_fuel_raises_an_alert_on_a_page_that_does_not_show_it() {
    let alerts = |h2| build(Some(&cutlass().fuel(h2, 1.0).build()), None).alerts;
    assert!(alerts(0.9).is_empty());
    assert!(alerts(0.4).is_empty(), "amber, but no banner before 25 %");
    assert_eq!(alerts(0.25)[0].severity, Severity::Warning);
    let low = alerts(0.18);
    assert_eq!(low.len(), 1);
    assert_eq!(
        (low[0].id.as_str(), low[0].text.as_str(), low[0].severity),
        ("h2_fuel", "18 %", Severity::Danger)
    );
    assert!(low[0].left.is_empty());
}

#[test]
fn a_damaged_hull_raises_an_alert_without_catalog_limits() {
    let def = field("hull").unwrap();
    assert_eq!(severity(def, Value::F32(0.9)), Severity::Normal);
    assert_eq!(severity(def, Value::F32(0.4)), Severity::Warning);
    assert_eq!(severity(def, Value::F32(0.2)), Severity::Danger);
}

#[test]
fn no_frame_means_no_alerts() {
    assert!(build(None, None).alerts.is_empty());
}

/// The gun list of a frame with these guns (see [`FrameBuilder::guns`]).
fn gun_list(guns: &[(&str, usize, usize, usize, bool)]) -> Vec<Gun> {
    let frame = cutlass().guns(guns).build();
    gun_panel(&page(&frame, "[[panel]]\nid = \"g\"\nkind = \"guns\""))
}

fn gun_panel(view: &PageView) -> Vec<Gun> {
    match &view.panels[0] {
        Panel::Guns { items, .. } => items.clone(),
        other => panic!("not guns: {other:?}"),
    }
}

fn gun(name: &str, ready: usize, fitted: usize, unpowered: usize, in_preset: bool) -> Gun {
    Gun {
        name: name.into(),
        ready,
        fitted,
        unpowered,
        in_preset,
    }
}

#[test]
fn guns_with_one_name_share_a_row_in_the_games_order() {
    let list = gun_list(&[
        ("M5A Cannon", 1, 1, 0, true),
        ("CF-337 Panther", 2, 2, 0, true),
        // The same gun again further on, on its own mount and out of power.
        (" M5A Cannon ", 0, 1, 1, true),
    ]);
    assert_eq!(
        list,
        [
            gun("M5A Cannon", 1, 2, 1, true),
            gun("CF-337 Panther", 2, 2, 0, true),
        ]
    );
}

#[test]
fn guns_outside_the_preset_come_last_and_never_mix_with_those_in_it() {
    let list = gun_list(&[
        ("Suckerpunch-L Cannon", 2, 2, 0, false),
        ("M5A Cannon", 1, 1, 0, false),
        ("M5A Cannon", 1, 1, 0, true),
    ]);
    assert_eq!(
        list,
        [
            gun("M5A Cannon", 1, 1, 0, true),
            gun("Suckerpunch-L Cannon", 2, 2, 0, false),
            gun("M5A Cannon", 1, 1, 0, false),
        ]
    );
}

#[test]
fn guns_all_count_as_in_the_preset_when_none_is_marked() {
    let list = gun_list(&[("M5A Cannon", 0, 2, 0, false), ("", 1, 1, 0, false)]);
    assert_eq!(
        list,
        [
            gun("M5A Cannon", 0, 2, 0, true),
            gun("Unnamed gun", 1, 1, 0, true),
        ]
    );
}

#[test]
fn no_guns_give_an_empty_list() {
    let layout = Layout::parse("[[panel]]\nid = \"g\"\nkind = \"guns\"").unwrap();
    assert!(gun_list(&[]).is_empty());
    assert!(gun_panel(&build(Some(&cutlass().build()), Some(&layout))).is_empty());
    assert!(gun_panel(&build(None, Some(&layout))).is_empty());
}

#[test]
fn the_gun_list_adds_up_to_ready_and_fitted() {
    let frame = cutlass().guns(crate::scenarios::MANY_GUNS).build();
    let guns = gun_list(crate::scenarios::MANY_GUNS);
    let sum = |of: fn(&Gun) -> usize| guns.iter().map(of).sum::<usize>() as f64;
    assert_eq!(number(&frame, "wpn_ready_count"), Some(sum(|g| g.ready)));
    assert_eq!(number(&frame, "wpn_total_count"), Some(sum(|g| g.fitted)));
}
