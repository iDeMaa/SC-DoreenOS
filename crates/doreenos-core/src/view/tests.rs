use super::*;
use serde_json::json;

#[test]
fn a_panel_carries_its_kind_and_skips_empty_units_and_bars() {
    let panel = Panel::Readouts {
        id: "fuel".into(),
        title: "Fuel".into(),
        items: vec![Readout {
            id: "location".into(),
            label: "LOCATION".into(),
            text: "Crusader".into(),
            unit: String::new(),
            severity: Severity::Normal,
            size: Size::Xl,
            bar: None,
            at: None,
            since: None,
        }],
    };
    assert_eq!(
        serde_json::to_value(&panel).unwrap(),
        json!({"kind": "readouts", "id": "fuel", "title": "Fuel", "items": [
            {"id": "location", "label": "LOCATION", "text": "Crusader",
             "severity": "normal", "size": "xl"}
        ]})
    );
}

#[test]
fn procedure_rows_and_phases_round_trip() {
    let panels = vec![
        Panel::Procedure {
            id: "procedure".into(),
            title: "Approach".into(),
            code: "PROC 07".into(),
            rows: vec![Row {
                id: "r0".into(),
                text: "Gear down".into(),
                state: RowState::Check,
                value: String::new(),
                press: String::new(),
            }],
        },
        Panel::Phases {
            id: "phases".into(),
            title: String::new(),
            steps: vec!["IDLE".into()],
            current: None,
        },
    ];
    let text = serde_json::to_string(&panels).unwrap();
    assert!(text.contains(r#""state":"check""#));
    assert!(text.contains(r#""kind":"phases""#));
    assert_eq!(serde_json::from_str::<Vec<Panel>>(&text).unwrap(), panels);
}

#[test]
fn an_empty_page_has_no_ship_key() {
    assert_eq!(
        serde_json::to_value(PageView::default()).unwrap(),
        json!({"annunciators": [], "panels": []})
    );
}
