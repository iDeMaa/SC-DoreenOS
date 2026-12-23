//! Fills a [`PageView`] from one telemetry frame and a page [`Layout`].
//!
//! All formatting happens here, on the PC, with the SDK catalog's rules, so the device only
//! draws text. Two DoreenOS rules on top of the catalog: speeds show in m/s (the catalog says
//! km/h), and values that need history show as "—".

use crate::derive::Derived;
use crate::layout::{Body, Condition, Item, Layout, RowKind, Test, ToggleSpec};
use crate::view::{
    Alert, Annunciator, Bar, Contract, Gun, PageView, Panel, Readout, Row, RowState, Severity,
    Ship, Size, Toggle,
};
use sc_field_catalog::{FieldDef, Limits, NO_DATA, Surface, Value, field, fixed_point, format};
use sc_telemetry_proto::v1::TelemetryStreamResponse as Frame;

/// The annunciator lamps, in the order the strip shows them.
const ANNUNCIATORS: [&str; 10] = [
    "ann_pwr", "ann_wpn", "ann_thr", "ann_shld", "ann_cool", "ann_qdrv", "ann_radr", "ann_prox",
    "ann_hit", "ann_misl",
];

/// Values that raise the alert banner on any page when they are low. Shields are left out
/// (by design): they drop in every fight.
const ALERTS: [&str; 5] = ["oxygen", "health", "hull", "h2_fuel", "qt_fuel"];

/// Fuel turns amber at the catalog's 50 %, but raises the banner only from here (by design).
const FUEL_ALERT: f64 = 25.0;

/// The catalog has no limits for the hull, so DoreenOS sets its own.
const HULL_LOW: Limits = Limits {
    warning: Some(50.0),
    danger: Some(25.0),
    critical: Some(10.0),
};

/// Builds what the page shows. With no frame, every value is "no data".
pub fn build(frame: Option<&Frame>, layout: Option<&Layout>) -> PageView {
    build_with(frame, layout, &Derived::default())
}

/// Like [`build`], with the values DoreenOS worked out itself (see [`crate::derive`]).
pub fn build_with(frame: Option<&Frame>, layout: Option<&Layout>, derived: &Derived) -> PageView {
    let ship = frame.and_then(ship);
    let annunciators = match (frame, &ship) {
        (Some(frame), Some(_)) => annunciators(frame),
        _ => Vec::new(),
    };
    let panels = layout
        .map(|layout| {
            layout
                .panels
                .iter()
                .filter(|p| p.show_when.as_ref().is_none_or(|c| holds(frame, c)))
                .map(|p| panel(frame, &p.id, &p.title, &p.body, derived))
                .collect()
        })
        .unwrap_or_default();
    PageView {
        player: frame.map(|f| word(f, "player_name")).unwrap_or_default(),
        ship,
        annunciators,
        alerts: alerts(frame, derived),
        panels,
        contract: None,
        summary: None,
        header: vec![atc()],
    }
}

/// The header's ATC button (by design): asks the station for landing, on every page.
fn atc() -> Toggle {
    Toggle {
        id: "atc".into(),
        label: "Request landing".into(),
        button: "ATC".into(),
        text: String::new(),
        on: None,
        available: true,
        severity: Severity::Normal,
        pressable: false,
        arm: false,
        momentary: true,
        holdable: false,
        action: "v_atc_request".into(),
    }
}

fn read<'a>(frame: Option<&'a Frame>, def: &FieldDef) -> Option<Value<'a>> {
    frame.and_then(|f| def.read(f))
}

pub(crate) fn word(frame: &Frame, id: &str) -> String {
    field(id)
        .and_then(|def| def.read(frame).map(|v| format(def, v, Surface::Title)))
        .unwrap_or_default()
}

fn ship(frame: &Frame) -> Option<Ship> {
    let name = field("veh_name")?;
    name.read(frame)?;
    let spooled = matches!(
        field("master_spooled").and_then(|d| d.read(frame)),
        Some(Value::Bool(true))
    );
    Some(Ship {
        name: word(frame, "veh_name"),
        maker: word(frame, "veh_manufacturer"),
        role: word(frame, "crew_role"),
        mode: match word(frame, "master_mode").as_str() {
            "NAVIGATION" => "NAV".to_string(),
            other => other.to_string(),
        },
        spooled,
    })
}

/// The [`ALERTS`] past a limit, for the banner. Independent of the page's layout, so low fuel
/// still shows on Combat.
fn alerts(frame: Option<&Frame>, derived: &Derived) -> Vec<Alert> {
    ALERTS
        .iter()
        .filter_map(|id| {
            let item = Item::Field {
                def: field(id)?,
                label: None,
                size: Size::default(),
                bar: false,
                percent: true,
                range: None,
            };
            if id.ends_with("_fuel") && number(frame?, id)? > FUEL_ALERT {
                return None;
            }
            let r = readout(frame, &item, derived);
            // How long it lasts, when known: "TO EMPTY 6:10".
            let left = match *id {
                "h2_fuel" => derived.get("time_to_empty"),
                "oxygen" => derived.get("o2_left"),
                _ => None,
            };
            matches!(
                r.severity,
                Severity::Warning | Severity::Danger | Severity::Critical
            )
            .then(|| Alert {
                id: r.id,
                text: format!("{} {}", r.text, r.unit).trim_end().to_string(),
                severity: r.severity,
                left: left.map(|v| v.text.clone()).unwrap_or_default(),
            })
        })
        .collect()
}

fn annunciators(frame: &Frame) -> Vec<Annunciator> {
    ANNUNCIATORS
        .iter()
        .filter_map(|id| {
            let def = field(id)?;
            let Value::Enum {
                name: Some(state), ..
            } = def.read(frame)?
            else {
                return None;
            };
            let severity = match state {
                "NOMINAL" => Severity::Normal,
                "OFF" => Severity::Off,
                "MINOR_ON" | "MINOR_FLASHING" => Severity::Warning,
                "MAJOR_ON" | "MAJOR_FLASHING" => Severity::Danger,
                _ => return None,
            };
            Some(Annunciator {
                id: def.id.to_string(),
                label: def.label.to_string(),
                severity,
                flashing: state.ends_with("_FLASHING"),
            })
        })
        .collect()
}

/// The number as the page shows it: transformed, but km/h stays m/s.
/// A field's value as the device shows it (percent, m/s, ...), for DoreenOS's own maths.
pub(crate) fn number(frame: &Frame, id: &str) -> Option<f64> {
    let def = field(id)?;
    shown_number(def, def.read(frame)?)
}

/// A gauge as a percentage of its maximum (hunger, thirst), else the number as shown.
pub(crate) fn percent(frame: &Frame, id: &str) -> Option<f64> {
    let def = field(id)?;
    match def.read(frame)? {
        Value::Gauge { current, max } if max > 0.0 => {
            Some(f64::from(current) / f64::from(max) * 100.0)
        }
        v => shown_number(def, v),
    }
}

fn shown_number(def: &FieldDef, value: Value<'_>) -> Option<f64> {
    let raw = match value {
        Value::F32(v) => f64::from(v),
        Value::I32(v) => f64::from(v),
        Value::U32(v) => f64::from(v),
        #[allow(clippy::cast_precision_loss)]
        Value::I64(v) => v as f64,
        Value::Gauge { current, .. } => f64::from(current),
        _ => return None,
    };
    if is_kmh(def) {
        return Some(raw);
    }
    Some(def.transform.map_or(raw, |t| raw * t.multiply))
}

fn is_kmh(def: &FieldDef) -> bool {
    def.unit == Some("km/h")
}

fn severity(def: &FieldDef, value: Value<'_>) -> Severity {
    let Some(n) = shown_number(def, value) else {
        return Severity::Normal;
    };
    let level = |limits: &Limits, past: &dyn Fn(f64) -> bool| {
        if limits.critical.is_some_and(past) {
            Some(Severity::Critical)
        } else if limits.danger.is_some_and(past) {
            Some(Severity::Danger)
        } else if limits.warning.is_some_and(past) {
            Some(Severity::Warning)
        } else {
            None
        }
    };
    let low = if def.id == "hull" {
        &HULL_LOW
    } else {
        &def.low
    };
    level(low, &|limit| n <= limit)
        .or_else(|| level(&def.high, &|limit| n >= limit))
        .unwrap_or(Severity::Normal)
}

/// Text and unit for a value, with the unit split off so the device can style it.
fn text_and_unit(def: &FieldDef, value: Value<'_>) -> (String, String) {
    if is_kmh(def)
        && let Some(n) = shown_number(def, value)
    {
        return (
            fixed_point(n, def.precision.unwrap_or(0), true),
            "m/s".into(),
        );
    }
    let text = format(def, value, Surface::Title);
    // Split "62 %" into "62" and "%", but leave "13.60 Gm" or "1:15" whole: there the
    // catalog has already replaced the unit.
    if let Some(unit) = def.unit
        && let Some(number) = text.strip_suffix(unit).map(str::trim_end)
        && number.ends_with(|c: char| c.is_ascii_digit())
    {
        return (number.to_string(), unit.to_string());
    }
    (text, String::new())
}

fn shown_unit(def: &FieldDef) -> &'static str {
    if is_kmh(def) {
        "m/s"
    } else {
        def.unit.unwrap_or_default()
    }
}

fn readout(frame: Option<&Frame>, item: &Item, derived: &Derived) -> Readout {
    match item {
        Item::Derived {
            id,
            label,
            unit,
            size,
        } => match derived.get(id) {
            Some(v) => Readout {
                id: id.clone(),
                label: label.clone(),
                text: v.text.clone(),
                unit: if v.unit.is_empty() {
                    unit.clone()
                } else {
                    v.unit.clone()
                },
                severity: v.severity,
                size: *size,
                bar: None,
                at: v.at_unix_ms,
                since: v.since_unix_ms,
            },
            None => Readout {
                id: id.clone(),
                label: label.clone(),
                text: NO_DATA.into(),
                unit: unit.clone(),
                severity: Severity::NoData,
                size: *size,
                bar: None,
                at: None,
                since: None,
            },
        },
        Item::Field {
            def,
            label,
            size,
            bar,
            percent,
            range,
        } => {
            let label = label.clone().unwrap_or_else(|| def.label.to_string());
            let Some(value) = read(frame, def) else {
                return Readout {
                    id: def.id.into(),
                    label,
                    text: NO_DATA.into(),
                    unit: shown_unit(def).into(),
                    severity: Severity::NoData,
                    size: *size,
                    bar: None,
                    at: None,
                    since: None,
                };
            };
            let (text, unit) = match (percent, value) {
                (true, Value::Gauge { current, max }) if max > 0.0 => (
                    format!("{:.0}", f64::from(current) / f64::from(max) * 100.0),
                    "%".to_string(),
                ),
                _ => text_and_unit(def, value),
            };
            let bar = if !bar {
                None
            } else if let Some((min, max)) = range {
                shown_number(def, value).map(|v| Bar {
                    value: (v * 100.0).round() / 100.0,
                    min: *min,
                    max: *max,
                })
            } else {
                bar_for(def, value)
            };
            Readout {
                id: def.id.into(),
                label,
                text,
                unit,
                severity: severity(def, value),
                size: *size,
                bar,
                at: None,
                since: None,
            }
        }
    }
}

fn bar_for(def: &FieldDef, value: Value<'_>) -> Option<Bar> {
    let value_shown = shown_number(def, value)?;
    let max = match value {
        Value::Gauge { max, .. } => def
            .transform
            .map_or(f64::from(max), |t| f64::from(max) * t.multiply),
        _ => def.transform.map_or(1.0, |t| t.multiply),
    };
    // Two decimals: enough for a bar, and it hides f32 noise such as 62.00000047.
    Some(Bar {
        value: (value_shown * 100.0).round() / 100.0,
        min: 0.0,
        max,
    })
}

fn toggle(frame: Option<&Frame>, spec: &ToggleSpec) -> Toggle {
    let Some(def) = spec.def else {
        // An action button: nothing to read, nothing to wait for.
        // A design button with no known action gets an id from its word.
        let id = if spec.action.is_empty() {
            format!("todo_{}", spec.button.to_lowercase().replace(' ', "_"))
        } else {
            spec.action.clone()
        };
        return Toggle {
            id,
            label: spec.label.clone(),
            button: spec.button.clone(),
            text: String::new(),
            on: None,
            available: true,
            severity: Severity::Normal,
            pressable: false,
            arm: spec.arm,
            momentary: true,
            holdable: false,
            action: spec.action.clone(),
        };
    };
    let value = read(frame, def);
    let (on, available) = match value {
        Some(Value::Bool(v)) => (Some(v), true),
        // The game sends `enabled: false` for settings every ship has (coupled, cruise, G-safe),
        // so it can't mean "not installed". The state shown is `active` alone; `available`
        // keeps the raw flag for the log.
        Some(Value::Availability { enabled, active }) => (Some(active), enabled),
        Some(Value::Enum { name, .. }) => (
            Some(matches!(
                name,
                Some("DEPLOYED" | "DEPLOYING" | "OPENED" | "LOCKED" | "ON" | "ENABLED")
            )),
            true,
        ),
        _ => (None, true),
    };
    let on = if spec.invert { on.map(|v| !v) } else { on };
    Toggle {
        id: def.id.into(),
        label: spec.label.clone(),
        button: spec.button.clone(),
        // ON or OFF from `active`, never the catalog's "N/I" (see above).
        text: match value {
            None => NO_DATA.into(),
            Some(_) if spec.invert => if on == Some(true) { "ON" } else { "OFF" }.into(),
            Some(Value::Availability { active, .. }) => if active { "ON" } else { "OFF" }.into(),
            Some(v) => format(def, v, Surface::Title),
        },
        on,
        available,
        severity: if value.is_some() {
            Severity::Normal
        } else {
            Severity::NoData
        },
        pressable: false,
        arm: spec.arm,
        momentary: false,
        holdable: false,
        action: spec.action.clone(),
    }
}

/// The tracked contract as the device shows it.
pub fn contract(details: &sc_telemetry_proto::v1::ContractDetails) -> Contract {
    Contract {
        title: details.title.clone(),
        giver: details.giver_name.clone(),
        objective: details
            .current_objective
            .as_ref()
            .map(|o| o.text.clone())
            .unwrap_or_default(),
        done: details.objectives_completed,
        total: details.objectives_total,
        ends_at_unix_ms: details.ends_at_unix_ms,
    }
}

/// Actions the game accepts through the API but doesn't carry out (it answers OK and nothing
/// changes), though the same keybinds work. Seen in Arena Commander, December 2026. Their
/// buttons stay visible but can't be pressed; take an action off this list once a game update
/// fixes it.
///
/// TEMPORARILY EMPTY (2026-12-21) so the game's answers for ESP, proximity assist and stability
/// can be logged. Put them back if the log confirms the game ignores them:
/// "v_ifcs_toggle_esp", "v_ifcs_proximity_assist_toggle", "v_ifcs_stability_toggle".
pub const IGNORED_BY_GAME: &[&str] = &[];

/// The game action that flips a field, such as `v_lights` for `lights`. `None` for read-only
/// fields and for fields stepped by two actions (not used by any button yet).
pub fn action_of(field_id: &str) -> Option<&'static str> {
    match sc_field_catalog::field(field_id)?.access {
        sc_field_catalog::Access::Toggle { action, .. } => Some(action),
        _ => None,
    }
}

/// Whether a condition holds. No data never holds.
pub(crate) fn holds(frame: Option<&Frame>, condition: &Condition) -> bool {
    let def = condition.def;
    let Some(value) = read(frame, def) else {
        return matches!(condition.test, Test::NoneOf(_));
    };
    let word = || -> Option<&str> {
        match value {
            Value::Bool(v) | Value::Availability { active: v, .. } => {
                Some(if v { "on" } else { "off" })
            }
            Value::Enum { name, .. } => name,
            Value::Str(s) => Some(s),
            _ => None,
        }
    };
    match &condition.test {
        Test::Is(w) => word() == Some(w.as_str()),
        Test::AnyOf(ws) => word().is_some_and(|x| ws.iter().any(|w| w == x)),
        Test::NoneOf(ws) => word().is_none_or(|x| ws.iter().all(|w| w != x)),
        Test::Not(w) => word().is_some_and(|x| x != w),
        Test::Above(n) => shown_number(def, value).is_some_and(|x| x > *n),
        Test::AboveSafeReturn => {
            shown_number(def, value).is_some_and(|x| x > crate::derive::safe_return())
        }
        Test::Below(n) => shown_number(def, value).is_some_and(|x| x < *n),
    }
}

/// The ship's guns, one entry for each name, in the game's order. Guns outside the active preset
/// come last. If the game marks no gun as in the preset, they all count as in it.
fn guns(frame: Option<&Frame>) -> Vec<Gun> {
    let weapons = frame
        .and_then(|f| f.weapons.as_ref())
        .map_or(&[][..], |w| &w.weapons);
    let none_marked = weapons.iter().all(|w| !w.contained_in_preset);
    let mut guns: Vec<Gun> = Vec::new();
    for w in weapons {
        let name = match w.name.trim() {
            "" => "Unnamed gun",
            name => name,
        };
        let in_preset = none_marked || w.contained_in_preset;
        let at = guns
            .iter()
            .position(|g| g.name == name && g.in_preset == in_preset)
            .unwrap_or_else(|| {
                guns.push(Gun {
                    name: name.to_owned(),
                    ready: 0,
                    fitted: 0,
                    unpowered: 0,
                    in_preset,
                });
                guns.len() - 1
            });
        let gun = &mut guns[at];
        gun.fitted += 1;
        gun.ready += usize::from(w.ready_to_fire);
        gun.unpowered += usize::from(!w.is_powered);
    }
    guns.sort_by_key(|g| !g.in_preset);
    guns
}

fn panel(frame: Option<&Frame>, id: &str, title: &str, body: &Body, derived: &Derived) -> Panel {
    let (id, title) = (id.to_string(), title.to_string());
    match body {
        Body::Readouts(items) => Panel::Readouts {
            id,
            title,
            items: items.iter().map(|i| readout(frame, i, derived)).collect(),
        },
        Body::Toggles(specs) => Panel::Toggles {
            id,
            title,
            items: specs.iter().map(|s| toggle(frame, s)).collect(),
        },
        Body::Guns => Panel::Guns {
            id,
            title,
            items: guns(frame),
        },
        Body::Log { only, limit } => Panel::Log {
            id,
            title,
            entries: derived
                .log
                .iter()
                .rev()
                .filter(|e| only.is_empty() || only.contains(&e.kind))
                .take(*limit)
                .cloned()
                .collect(),
        },
        Body::Procedure { code, rows } => Panel::Procedure {
            id,
            title,
            code: code.clone(),
            rows: rows
                .iter()
                .map(|r| {
                    let (state, value) = match &r.kind {
                        RowKind::Check => (RowState::Check, String::new()),
                        RowKind::When { condition, value } => {
                            let state = if read(frame, condition.def).is_none() {
                                RowState::NoData
                            } else if holds(frame, condition) {
                                RowState::Done
                            } else {
                                RowState::Open
                            };
                            let value = value
                                .and_then(|def| {
                                    read(frame, def).map(|v| {
                                        let (t, u) = text_and_unit(def, v);
                                        if u.is_empty() { t } else { format!("{t} {u}") }
                                    })
                                })
                                .unwrap_or_default();
                            (state, value)
                        }
                    };
                    Row {
                        id: r.id.clone(),
                        text: r.text.clone(),
                        state,
                        value,
                        press: r.press.clone(),
                    }
                })
                .collect(),
        },
        Body::Phases { field, steps } => {
            let current = match read(frame, field) {
                Some(Value::Enum {
                    name: Some(name), ..
                }) => steps.iter().position(|s| s == name),
                _ => None,
            };
            Panel::Phases {
                id,
                title,
                steps: steps.iter().map(|s| s.replace('_', " ")).collect(),
                current,
            }
        }
    }
}

#[cfg(test)]
mod tests;
