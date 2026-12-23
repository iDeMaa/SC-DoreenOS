//! Page layouts: which panels a page shows and which catalog fields fill them.
//!
//! Each page has a TOML file. The built-in ones live in `layouts/` and are compiled in; a file
//! with the same name in the override folder (`%APPDATA%\DoreenOS\layouts`) replaces one at start.
//! Every field id is checked against the SDK field catalog when the file is read, so a typo
//! fails loudly instead of showing an empty panel.

use crate::context::Context;
use crate::journal::LogKind;
use sc_field_catalog::{FieldDef, Kind, Shape, field};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

use crate::view::Size;

/// A layout file that doesn't make sense. The message names the panel and the field.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum LayoutError {
    /// Not valid TOML, or a key DoreenOS doesn't know.
    #[error("{0}")]
    Toml(String),
    /// A panel or item that refers to something wrong.
    #[error("panel `{panel}`: {problem}")]
    Panel {
        /// The panel id.
        panel: String,
        /// What is wrong.
        problem: String,
    },
}

/// A checked layout for one page.
#[derive(Debug, Clone)]
pub struct Layout {
    /// Panels in the order the file lists them.
    pub panels: Vec<PanelSpec>,
}

/// One checked panel.
#[derive(Debug, Clone)]
pub struct PanelSpec {
    /// Panel id; the device uses it to place the panel.
    pub id: String,
    /// Title, may be empty.
    pub title: String,
    /// The panel only shows while this holds.
    pub show_when: Option<Condition>,
    /// What the panel holds.
    pub body: Body,
}

/// What a panel holds.
#[derive(Debug, Clone)]
pub enum Body {
    /// Labelled values.
    Readouts(Vec<Item>),
    /// State buttons.
    Toggles(Vec<ToggleSpec>),
    /// A checklist.
    Procedure {
        /// Shown above the title, such as "PROC 07".
        code: String,
        /// The rows.
        rows: Vec<RowSpec>,
    },
    /// A ribbon of enum states with the current one lit.
    Phases {
        /// The enum field.
        field: &'static FieldDef,
        /// State names, in order.
        steps: Vec<String>,
    },
    /// The ship's guns, one row for each kind.
    Guns,
    /// The session log (DoreenOS's own), newest first.
    Log {
        /// Only these kinds; every kind when empty.
        only: Vec<LogKind>,
        /// At most this many entries.
        limit: usize,
    },
}

/// One readout.
#[derive(Debug, Clone)]
pub enum Item {
    /// A catalog field.
    Field {
        /// The field.
        def: &'static FieldDef,
        /// Label override; the catalog label when `None`.
        label: Option<String>,
        /// How big to draw it.
        size: Size,
        /// Draw a bar (only for percentages and gauges).
        bar: bool,
        /// Show a gauge as a whole percentage of its maximum, such as "92 %".
        percent: bool,
        /// The bar's own scale (`bar_min`, `bar_max`) for a plain number, such as a heart rate.
        range: Option<(f64, f64)>,
    },
    /// A value DoreenOS works out itself. Shown as "—" until then.
    Derived {
        /// Id, such as `burn_rate`.
        id: String,
        /// Label.
        label: String,
        /// Unit.
        unit: String,
        /// How big to draw it.
        size: Size,
    },
}

/// One button: a setting with a state (`field`), or a game action with none (`action`).
#[derive(Debug, Clone)]
pub struct ToggleSpec {
    /// The field. `None` for an action button with no state, such as Request landing.
    pub def: Option<&'static FieldDef>,
    /// The game action a tap fires. Empty when the field has none.
    pub action: String,
    /// What the setting is; the catalog's long label when not set.
    pub label: String,
    /// The button word; the catalog label when not set.
    pub button: String,
    /// Two taps to fire. Defaults to `true` for power, doors and locks (see [`ARMED_FIELDS`]).
    pub arm: bool,
    /// Lit when the setting is off, such as DECOUPLE over `ifcs_coupled`.
    pub invert: bool,
}

/// Fields whose button needs two taps unless the layout says `arm = false`: one stray tap
/// mustn't cut power or open the ship.
pub const ARMED_FIELDS: &[&str] = &[
    "pwr_all",
    "pwr_engines",
    "pwr_shields",
    "pwr_weapons",
    "doors_open",
    "doors_lock",
];

/// One procedure row.
#[derive(Debug, Clone)]
pub struct RowSpec {
    /// Permanent row id, unique in its procedure: ticks on the devices and the player's own
    /// checklists point at it. A row without one in the file gets its position (`r0`).
    pub id: String,
    /// What to do.
    pub text: String,
    /// Ticked from telemetry, or a roleplay check.
    pub kind: RowKind,
    /// A button on the page (a toggle id, such as `lights`) the device repeats in the row while
    /// the row is open. Empty when none.
    pub press: String,
}

/// How a row gets ticked.
#[derive(Debug, Clone)]
pub enum RowKind {
    /// Done while the condition holds; `value` shows a live value beside it.
    When {
        /// The test.
        condition: Condition,
        /// Field shown beside the row.
        value: Option<&'static FieldDef>,
    },
    /// The player ticks it on the device.
    Check,
}

/// A test on one field.
#[derive(Debug, Clone)]
pub struct Condition {
    /// The field tested.
    pub def: &'static FieldDef,
    /// The test.
    pub test: Test,
}

/// The test of a [`Condition`]. Numbers are in the units the page shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Test {
    /// Equal to a state name (or `on` / `off`).
    Is(String),
    /// Equal to any of these state names (`is = ["IDLE", "ALIGNING"]`).
    AnyOf(Vec<String>),
    /// None of these state names (`not = ["TRAVELING", "COOLDOWN"]`); also holds while the
    /// field has no value.
    NoneOf(Vec<String>),
    /// Anything but this state name (or `on` / `off`).
    Not(String),
    /// Strictly above.
    Above(f64),
    /// Strictly above the EVA safe-return point from Settings (`above = "safe_return"`).
    AboveSafeReturn,
    /// Strictly below.
    Below(f64),
}

// ---- raw TOML ----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLayout {
    #[serde(default, rename = "panel")]
    panels: Vec<RawPanel>,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum RawKind {
    Readouts,
    Toggles,
    Procedure,
    Phases,
    Guns,
    Log,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPanel {
    id: String,
    kind: RawKind,
    #[serde(default)]
    title: String,
    show_when: Option<RawCondition>,
    #[serde(default)]
    items: Vec<RawItem>,
    code: Option<String>,
    #[serde(default)]
    rows: Vec<RawRow>,
    field: Option<String>,
    #[serde(default)]
    steps: Vec<String>,
    #[serde(default)]
    only: Vec<LogKind>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawItem {
    field: Option<String>,
    derived: Option<String>,
    label: Option<String>,
    unit: Option<String>,
    button: Option<String>,
    #[serde(default)]
    size: Size,
    #[serde(default)]
    bar: bool,
    #[serde(default)]
    percent: bool,
    bar_min: Option<f64>,
    bar_max: Option<f64>,
    #[serde(default)]
    invert: bool,
    arm: Option<bool>,
    action: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRow {
    id: Option<String>,
    text: String,
    when: Option<RawCondition>,
    value: Option<String>,
    #[serde(default)]
    check: bool,
    press: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCondition {
    field: String,
    is: Option<OneOrMany>,
    not: Option<OneOrMany>,
    above: Option<Threshold>,
    below: Option<f64>,
}

/// A number, or the name of a setting (only `safe_return` so far).
#[derive(Deserialize)]
#[serde(untagged)]
enum Threshold {
    Number(f64),
    Setting(String),
}

impl Layout {
    /// Reads and checks a layout file.
    pub fn parse(text: &str) -> Result<Layout, LayoutError> {
        let raw: RawLayout = toml::from_str(text).map_err(|e| LayoutError::Toml(e.to_string()))?;
        let mut seen = std::collections::HashSet::new();
        let panels = raw
            .panels
            .into_iter()
            .map(|p| {
                if !seen.insert(p.id.clone()) {
                    return Err(LayoutError::Panel {
                        panel: p.id,
                        problem: "the id is used twice".into(),
                    });
                }
                check_panel(p)
            })
            .collect::<Result<_, _>>()?;
        Ok(Layout { panels })
    }
}

fn check_panel(p: RawPanel) -> Result<PanelSpec, LayoutError> {
    let id = p.id.clone();
    let fail = |problem: String| LayoutError::Panel {
        panel: id.clone(),
        problem,
    };
    let show_when = p
        .show_when
        .map(check_condition)
        .transpose()
        .map_err(&fail)?;

    let body = match p.kind {
        RawKind::Readouts => Body::Readouts(
            p.items
                .into_iter()
                .map(check_item)
                .collect::<Result<_, _>>()
                .map_err(&fail)?,
        ),
        RawKind::Toggles => Body::Toggles(
            p.items
                .into_iter()
                .map(check_toggle)
                .collect::<Result<_, _>>()
                .map_err(&fail)?,
        ),
        RawKind::Procedure => Body::Procedure {
            code: p.code.unwrap_or_default(),
            rows: p
                .rows
                .into_iter()
                .enumerate()
                .map(|(i, r)| check_row(i, r))
                .collect::<Result<_, _>>()
                .and_then(unique_rows)
                .map_err(&fail)?,
        },
        RawKind::Phases => {
            let name = p.field.ok_or_else(|| fail("phases need `field`".into()))?;
            let def = lookup(&name).map_err(&fail)?;
            let states = def
                .states()
                .ok_or_else(|| fail(format!("`{name}` is not an enum")))?;
            for step in &p.steps {
                if !states.iter().any(|s| s.name == step) {
                    return Err(fail(format!("`{name}` has no state `{step}`")));
                }
            }
            Body::Phases {
                field: def,
                steps: p.steps,
            }
        }
        RawKind::Guns => Body::Guns,
        RawKind::Log => Body::Log {
            only: p.only,
            limit: p.limit.unwrap_or(8),
        },
    };
    Ok(PanelSpec {
        id: p.id,
        title: p.title,
        show_when,
        body,
    })
}

fn lookup(id: &str) -> Result<&'static FieldDef, String> {
    field(id).ok_or_else(|| format!("unknown field `{id}`"))
}

fn check_item(raw: RawItem) -> Result<Item, String> {
    match (raw.field, raw.derived) {
        (Some(id), None) => {
            let def = lookup(&id)?;
            let range = match (raw.bar_min, raw.bar_max) {
                (Some(min), Some(max)) if max > min => Some((min, max)),
                (None, None) => None,
                _ => return Err(format!("`{id}`: bar_min must be below bar_max, both set")),
            };
            if raw.bar && range.is_none() && !matches!(def.kind, Kind::Ratio01 | Kind::Gauge) {
                return Err(format!(
                    "`{id}` can't have a bar (not a percentage or gauge)"
                ));
            }
            if raw.percent && def.kind != Kind::Gauge {
                return Err(format!("`{id}` can't be a percent (not a gauge)"));
            }
            Ok(Item::Field {
                def,
                label: raw.label,
                size: raw.size,
                bar: raw.bar,
                percent: raw.percent,
                range,
            })
        }
        (None, Some(id)) => Ok(Item::Derived {
            label: raw.label.unwrap_or_else(|| id.to_uppercase()),
            unit: raw.unit.unwrap_or_default(),
            size: raw.size,
            id,
        }),
        _ => Err("each item needs exactly one of `field` or `derived`".into()),
    }
}

fn check_toggle(raw: RawItem) -> Result<ToggleSpec, String> {
    // A field with an `action` keeps the field's state but fires that action (for settings the
    // catalog has no toggle action for, such as the turret's light amplification).
    let (id, action) = match (raw.field, raw.action) {
        (Some(id), action) => (id, action),
        (None, Some(action)) => return check_action(action, raw.label, raw.button, raw.arm),
        // A button from the design whose game action isn't known yet: drawn, never pressable.
        (None, None) if raw.button.is_some() => {
            let button = raw.button.unwrap_or_default();
            return Ok(ToggleSpec {
                def: None,
                action: String::new(),
                label: raw.label.unwrap_or_else(|| button.clone()),
                button,
                arm: false,
                invert: false,
            });
        }
        _ => return Err("each button needs one of `field`, `action` or `button`".into()),
    };
    let def = lookup(&id)?;
    if !matches!(
        def.shape,
        Shape::Bool | Shape::Availability | Shape::Enum(_)
    ) {
        return Err(format!("`{id}` is not an on/off setting"));
    }
    Ok(ToggleSpec {
        label: raw
            .label
            .unwrap_or_else(|| def.long_label.unwrap_or(def.label).to_string()),
        button: raw.button.unwrap_or_else(|| def.label.to_string()),
        arm: raw.arm.unwrap_or(ARMED_FIELDS.contains(&def.id)),
        action: match action {
            Some(action) => check_action_name(&action).map(|()| action)?,
            None => crate::builder::action_of(def.id)
                .unwrap_or_default()
                .to_string(),
        },
        invert: raw.invert,
        def: Some(def),
    })
}

/// An action button with no state: needs a game action name, a label and a button word.
fn check_action(
    action: String,
    label: Option<String>,
    button: Option<String>,
    arm: Option<bool>,
) -> Result<ToggleSpec, String> {
    check_action_name(&action)?;
    let button = button.ok_or_else(|| format!("action `{action}` needs `button`"))?;
    Ok(ToggleSpec {
        def: None,
        label: label.unwrap_or_else(|| button.clone()),
        button,
        arm: arm.unwrap_or(false),
        invert: false,
        action,
    })
}

fn check_row(index: usize, raw: RawRow) -> Result<RowSpec, String> {
    let kind = match (raw.when, raw.check) {
        (Some(when), false) => RowKind::When {
            condition: check_condition(when)?,
            value: raw.value.as_deref().map(lookup).transpose()?,
        },
        (None, true) => RowKind::Check,
        _ => {
            return Err(format!(
                "row `{}` needs exactly one of `when` or `check = true`",
                raw.text
            ));
        }
    };
    let press = match raw.press {
        Some(field) => {
            let def = lookup(&field)?;
            if crate::builder::action_of(def.id).is_none() {
                return Err(format!("`{field}` has no button to press"));
            }
            field
        }
        None => String::new(),
    };
    Ok(RowSpec {
        id: raw.id.unwrap_or_else(|| format!("r{index}")),
        text: raw.text,
        kind,
        press,
    })
}

/// Refuses two rows with one id: a tick on one would tick both.
fn unique_rows(rows: Vec<RowSpec>) -> Result<Vec<RowSpec>, String> {
    let mut seen = std::collections::HashSet::new();
    match rows.iter().find(|r| !seen.insert(r.id.as_str())) {
        Some(twice) => Err(format!("the row id `{}` is used twice", twice.id)),
        None => Ok(rows),
    }
}

/// `is = "X"` or `is = ["X", "Y"]`.
#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

fn check_condition(raw: RawCondition) -> Result<Condition, String> {
    let def = lookup(&raw.field)?;
    let name = &raw.field;
    let is_above = raw.above.is_some();
    let test = match (raw.is, raw.not, raw.above, raw.below) {
        (Some(OneOrMany::One(w)), None, None, None) => Test::Is(check_word(def, w)?),
        (Some(OneOrMany::Many(words)), None, None, None) => Test::AnyOf(
            words
                .into_iter()
                .map(|w| check_word(def, w))
                .collect::<Result<_, _>>()?,
        ),
        (None, Some(OneOrMany::One(w)), None, None) => Test::Not(check_word(def, w)?),
        (None, Some(OneOrMany::Many(words)), None, None) => Test::NoneOf(
            words
                .into_iter()
                .map(|w| check_word(def, w))
                .collect::<Result<_, _>>()?,
        ),
        (None, None, Some(Threshold::Setting(s)), None) if s == "safe_return" => {
            Test::AboveSafeReturn
        }
        (None, None, Some(Threshold::Setting(s)), None) => {
            return Err(format!(
                "`above = \"{s}\"`: the only named value is \"safe_return\""
            ));
        }
        (None, None, Some(Threshold::Number(n)), None) | (None, None, None, Some(n)) => {
            if !matches!(
                def.shape,
                Shape::F32 | Shape::I32 | Shape::I64 | Shape::U32 | Shape::Gauge
            ) {
                return Err(format!("`{name}` is not a number"));
            }
            if is_above {
                Test::Above(n)
            } else {
                Test::Below(n)
            }
        }
        _ => {
            return Err(format!(
                "condition on `{name}` needs exactly one of is, not, above, below"
            ));
        }
    };
    Ok(Condition { def, test })
}

fn check_word(def: &'static FieldDef, word: String) -> Result<String, String> {
    let ok = match def.shape {
        Shape::Bool | Shape::Availability => word == "on" || word == "off",
        Shape::Enum(states) => states.iter().any(|s| s.name == word),
        Shape::Str => true,
        _ => false,
    };
    if ok {
        Ok(word)
    } else {
        Err(format!("`{}` can't be `{word}`", def.id))
    }
}

/// The layouts of all pages that have one.
#[derive(Debug, Clone, Default)]
pub struct Layouts {
    pages: HashMap<Context, Layout>,
}

/// Built-in layouts, as (page, file name, text). Missiles shares the Combat file.
const BUILT_IN: [(Context, &str, &str); 15] = [
    (
        Context::Flight,
        "flight.toml",
        include_str!("../layouts/flight.toml"),
    ),
    (
        Context::Approach,
        "approach.toml",
        include_str!("../layouts/approach.toml"),
    ),
    (
        Context::Landed,
        "landed.toml",
        include_str!("../layouts/landed.toml"),
    ),
    (
        Context::Quantum,
        "quantum.toml",
        include_str!("../layouts/quantum.toml"),
    ),
    (
        Context::OnFoot,
        "on_foot.toml",
        include_str!("../layouts/on_foot.toml"),
    ),
    (
        Context::Eva,
        "eva.toml",
        include_str!("../layouts/eva.toml"),
    ),
    (
        Context::Downed,
        "downed.toml",
        include_str!("../layouts/downed.toml"),
    ),
    (
        Context::Combat,
        "combat.toml",
        include_str!("../layouts/combat.toml"),
    ),
    (
        Context::Missiles,
        "combat.toml",
        include_str!("../layouts/combat.toml"),
    ),
    (
        Context::Turret,
        "turret.toml",
        include_str!("../layouts/turret.toml"),
    ),
    (
        Context::Crew,
        "crew.toml",
        include_str!("../layouts/crew.toml"),
    ),
    (
        Context::Mining,
        "mining.toml",
        include_str!("../layouts/mining.toml"),
    ),
    (
        Context::Salvage,
        "salvage.toml",
        include_str!("../layouts/salvage.toml"),
    ),
    (
        Context::Scanning,
        "scanning.toml",
        include_str!("../layouts/scanning.toml"),
    ),
    (
        Context::Refuel,
        "refuel.toml",
        include_str!("../layouts/refuel.toml"),
    ),
];

impl Layouts {
    /// The built-in layouts. Panics if one doesn't parse; a test checks they all do.
    pub fn built_in() -> Layouts {
        let pages = BUILT_IN
            .iter()
            .map(|(page, name, text)| {
                let layout = Layout::parse(text)
                    .unwrap_or_else(|e| panic!("built-in layout {name} is broken: {e}"));
                (*page, layout)
            })
            .collect();
        Layouts { pages }
    }

    /// The built-in layouts, with any file of the same name in `dir` used instead.
    /// Returns a message for each override that couldn't be used (the built-in one stays).
    pub fn with_overrides(dir: &Path) -> (Layouts, Vec<String>) {
        let mut layouts = Layouts::built_in();
        let mut problems = Vec::new();
        for (page, name, _) in BUILT_IN {
            let path = dir.join(name);
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            match Layout::parse(&text) {
                Ok(layout) => {
                    layouts.pages.insert(page, layout);
                }
                Err(e) => problems.push(format!("{}: {e}", path.display())),
            }
        }
        (layouts, problems)
    }

    /// When each override file in `dir` last changed, and its size (`None` while missing). Two
    /// different stamps mean a file was added, removed or saved, so it's time to reload.
    pub fn stamp(dir: &Path) -> Vec<Option<(std::time::SystemTime, u64)>> {
        BUILT_IN
            .iter()
            .map(|(_, name, _)| {
                let meta = std::fs::metadata(dir.join(name)).ok()?;
                Some((meta.modified().ok()?, meta.len()))
            })
            .collect()
    }

    /// The layout for a page, if it has one.
    pub fn get(&self, page: Context) -> Option<&Layout> {
        self.pages.get(&page)
    }

    /// The layout for a page, to change it.
    pub(crate) fn get_mut(&mut self, page: Context) -> Option<&mut Layout> {
        self.pages.get_mut(&page)
    }
}

#[cfg(test)]
mod tests;

/// Game action names start with `v_` and have no spaces.
fn check_action_name(action: &str) -> Result<(), String> {
    if !action.starts_with("v_") || action.contains(char::is_whitespace) {
        return Err(format!(
            "`{action}` is not a game action name (they start with `v_`)"
        ));
    }
    Ok(())
}
