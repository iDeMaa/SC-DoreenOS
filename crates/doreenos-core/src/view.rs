//! What a page shows, already decided on the PC: every label, formatted text, severity and
//! toggle state. The device only draws it.

use crate::journal::LogEntry;
use serde::{Deserialize, Serialize};

/// How a value should look. The device turns each into a colour and a shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Within limits.
    Normal,
    /// Past the catalog's warning limit, or a minor annunciator.
    Warning,
    /// Past the danger limit, or a major annunciator.
    Danger,
    /// Past the critical limit. Shown like danger, blinking.
    Critical,
    /// Switched off (an annunciator whose system is off).
    Off,
    /// The frame has no value for this field.
    NoData,
    /// Better than normal: money earned, a smooth landing.
    Good,
}

/// How big a readout is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Size {
    /// Small, for secondary numbers.
    S,
    /// The normal size.
    #[default]
    M,
    /// Large.
    L,
    /// The page's main number.
    Xl,
}

/// The ship strip at the top of every page.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Ship {
    /// Ship name, such as "Cutlass Black".
    pub name: String,
    /// Manufacturer, such as "Drake Interplanetary". Picks the maker skin on the device.
    pub maker: String,
    /// The player's role in the seat, such as "PILOT".
    pub role: String,
    /// Master mode, such as "SCM" or "NAV".
    pub mode: String,
    /// Whether the master mode has finished spooling.
    pub spooled: bool,
}

/// One annunciator lamp (power, weapons, thrusters, ...).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Annunciator {
    /// Catalog id, such as `ann_prox`.
    pub id: String,
    /// Short label, such as "PROX".
    pub label: String,
    /// Off, normal, warning (minor) or danger (major).
    pub severity: Severity,
    /// The game flashes this lamp.
    pub flashing: bool,
}

/// A bar under a readout, in the readout's own units.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bar {
    /// The value shown.
    pub value: f64,
    /// Left (or bottom) end of the bar.
    pub min: f64,
    /// Right (or top) end of the bar.
    pub max: f64,
}

/// One labelled value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Readout {
    /// Catalog field id, or the derived id for values that come later.
    pub id: String,
    /// Label, such as "SPEED".
    pub label: String,
    /// The formatted value without its unit, or "—" for no data.
    pub text: String,
    /// The unit, such as "m/s". Empty when the text carries its own (a clock, "13.6 Gm").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    /// How the value should look.
    pub severity: Severity,
    /// How big to draw it.
    #[serde(default)]
    pub size: Size,
    /// An optional bar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar: Option<Bar>,
    /// For a clock value (such as the quantum arrival time): the moment as Unix ms. The device
    /// shows it in its own time zone; `text` is empty then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
    /// For a running timer (EVA time, downed for): when it started, as Unix ms. The device
    /// counts on from it; `text` is empty then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
}

/// A value low enough to raise the alert banner, whatever the page shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Alert {
    /// Catalog field id, such as `h2_fuel`.
    pub id: String,
    /// The value with its unit, such as "18 %".
    pub text: String,
    /// Warning, danger or critical.
    pub severity: Severity,
    /// How long it lasts at the current rate, such as "6:10". Empty when unknown.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub left: String,
}

/// Oxygen or fuel so low that it takes over the screen for a moment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Critical {
    /// Catalog field id: `oxygen`, `h2_fuel` or `qt_fuel`.
    pub id: String,
    /// When it warned, as Unix ms. A later warning about the same value has another one, so a
    /// device can tell which it has shown.
    pub at: i64,
    /// The value in %, such as "10".
    pub text: String,
    /// What to do and how long it lasts, as far as known: "TURN BACK", "~9 min left".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

/// One ship setting that a button flips, with its real state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Toggle {
    /// Catalog field id, such as `gear`.
    pub id: String,
    /// What the setting is, such as "Landing gear".
    pub label: String,
    /// The button's word, such as "GEAR".
    pub button: String,
    /// The state as a word, such as "DEPLOYED" or "OFF".
    pub text: String,
    /// Lit when on. `None` when the frame has no value.
    pub on: Option<bool>,
    /// `false` when the ship doesn't have this setting ("not installed").
    pub available: bool,
    /// The state needs attention (doors open, locks unlocked, ...).
    pub severity: Severity,
    /// A tap fires the game action now: the field has one, the game allows it and the game link
    /// is up. The session sets it; the builder always leaves it `false`.
    pub pressable: bool,
    /// The button needs two taps within 3 s (power, doors, locks), so one stray tap does nothing.
    pub arm: bool,
    /// A button with no state behind it (such as Request landing): a tap fires its action and
    /// there is nothing to wait for. `on` is always `None`.
    #[serde(default)]
    pub momentary: bool,
    /// The game action a tap fires. Empty when the field has none. Stays on the PC.
    #[serde(skip)]
    pub action: String,
    /// The game takes a hold time for this action (from its allowlist). Stays on the PC.
    #[serde(skip)]
    pub holdable: bool,
}

/// The contract the player tracks, as the HUD shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contract {
    /// Contract title.
    pub title: String,
    /// Who gave it. Empty when none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub giver: String,
    /// The objective at the top of the HUD list. Empty when none is visible.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub objective: String,
    /// Objectives done.
    pub done: u32,
    /// Objectives shown (done or active).
    pub total: u32,
    /// When it times out, in ms since 1970 (UTC). `None` without a time limit. The device
    /// counts down itself, so the PC doesn't resend every second.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends_at_unix_ms: Option<i64>,
}

/// Where a procedure row stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowState {
    /// Telemetry says it's done.
    Done,
    /// Telemetry says it's not done yet.
    Open,
    /// A roleplay step the player ticks on the device. Not a game action.
    Check,
    /// The frame has no value to tell.
    NoData,
}

/// One procedure row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Row {
    /// Stable id within the procedure, so the device can remember its CHECK ticks.
    pub id: String,
    /// What to do, such as "Landing gear down".
    pub text: String,
    /// Done, open or a roleplay check.
    pub state: RowState,
    /// The live value next to the row, such as "DEPLOYED" or "11". Empty when none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    /// The id of a button elsewhere on the page that fixes this row, shown in the row while it
    /// is open. Empty when none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub press: String,
}

/// All guns of one kind. The game gives a gun no id or place, so guns with the same name can't
/// be told apart and share a row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gun {
    /// The gun's name, such as "CF-337 Panther Repeater".
    pub name: String,
    /// How many are ready to fire.
    pub ready: usize,
    /// How many the ship has.
    pub fitted: usize,
    /// How many have no power.
    pub unpowered: usize,
    /// Whether they are in the active preset. Also true when the game marks no gun at all.
    pub in_preset: bool,
}

/// One panel of a page. The device picks its look from `kind` and its place from `id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Panel {
    /// Labelled values.
    Readouts {
        /// Panel id from the layout, such as `fuel`.
        id: String,
        /// Panel title. May be empty.
        title: String,
        /// The values.
        items: Vec<Readout>,
    },
    /// State buttons.
    Toggles {
        /// Panel id from the layout.
        id: String,
        /// Panel title.
        title: String,
        /// The settings.
        items: Vec<Toggle>,
    },
    /// A checklist.
    Procedure {
        /// Panel id from the layout.
        id: String,
        /// Title, such as "Approach & landing".
        title: String,
        /// Number shown above the title, such as "PROC 07".
        code: String,
        /// The rows.
        rows: Vec<Row>,
    },
    /// A ribbon of steps with the current one lit.
    Phases {
        /// Panel id from the layout.
        id: String,
        /// Panel title.
        title: String,
        /// The steps, in order.
        steps: Vec<String>,
        /// Index of the current step. `None` when it is none of them.
        current: Option<usize>,
    },
    /// The ship's guns by kind: those in the active preset first, then in the game's order.
    Guns {
        /// Panel id from the layout.
        id: String,
        /// Panel title.
        title: String,
        /// The kinds of guns. Empty when the game sends none.
        items: Vec<Gun>,
    },
    /// The session log, newest first.
    Log {
        /// Panel id from the layout.
        id: String,
        /// Panel title.
        title: String,
        /// The entries.
        entries: Vec<LogEntry>,
    },
}

/// The content of the page on screen.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PageView {
    /// The player's handle, for the header when not in a vehicle. Empty when unknown.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub player: String,
    /// Ship strip; `None` when not in a vehicle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ship: Option<Ship>,
    /// Annunciator lamps; empty when not in a vehicle.
    #[serde(default)]
    pub annunciators: Vec<Annunciator>,
    /// Low fuel, hull, oxygen or health; empty when all is well.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alerts: Vec<Alert>,
    /// Panels in layout order.
    #[serde(default)]
    pub panels: Vec<Panel>,
    /// The tracked contract; `None` when none is tracked or the game is not linked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract: Option<Contract>,
    /// Buttons in the header, on every page (ATC: request landing).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub header: Vec<Toggle>,
    /// This session (or the last one) in short, for Offline and Not in game. The device keeps
    /// the latest copy for when the PC goes away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<Summary>,
}

/// A session in short: totals and its last events.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// When it started, as Unix ms.
    pub started: i64,
    /// When the game was last seen, as Unix ms, to the minute.
    pub ended: i64,
    /// Whether it is still going (the game was seen less than 15 min ago).
    pub live: bool,
    /// Time in the universe, "2:48" (h:mm).
    pub play: String,
    /// Flights finished.
    pub flights: u32,
    /// Quantum jumps finished.
    pub jumps: u32,
    /// Distance flown, such as "96.2".
    pub distance: String,
    /// Its unit, such as "Gm".
    pub distance_unit: String,
    /// Wallet change, such as "+18,400". Empty when the game sent no wallet.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub uec: String,
    /// How the wallet change should look (good when up, danger when down).
    pub uec_severity: Severity,
    /// The best touchdown grade. Empty before the first landing.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub best_landing: String,
    /// The ship of the first boarding, for "Session start". Empty when none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub first_ship: String,
    /// The last events, newest first.
    pub log: Vec<LogEntry>,
}

#[cfg(test)]
mod tests;
