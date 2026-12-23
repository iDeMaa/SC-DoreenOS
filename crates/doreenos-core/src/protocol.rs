use crate::context::Context;
use crate::derive::Whereabouts;
use crate::logbook::{LogbookAsk, LogbookReply};
use crate::resolver::Connection;
use crate::view::{Critical, PageView};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The protocol version the PC sends in `Hello`. Bump it when a message changes shape,
/// and update `web/src/protocol.ts` to match.
pub const PROTOCOL_VERSION: u32 = 10;

/// What one device should show right now. The PC sends a new one each time it changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct View {
    /// Goes up by one each time the view changes, so the device can skip one it already drew.
    pub rev: u64,
    /// The page to show.
    pub page: Context,
    /// True when the player picked this page by hand and auto-switching is paused.
    pub pinned: bool,
    /// The page the player pinned on this device, also while an urgent page such as
    /// Downed covers it. Left out without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<Context>,
    /// The page the PC would pick by itself. Differs from `page` only while pinned.
    pub auto: Context,
    /// Whether the PC is connected to the game.
    pub game: Connection,
    /// True only while the ship travels through quantum (not aligning, not cooling down), on
    /// every page, so the jump effect runs whichever page is open. Left out when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub traveling: bool,
    /// When the missile warning under way began, as Unix ms: the red frame. Left out without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missile: Option<i64>,
    /// Oxygen and fuel that take over the screen, the most important first. Empty (and left out)
    /// while nothing may cover the page, such as in a fight.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub critical: Vec<Critical>,
    /// When the volatile cargo timer was started, as Unix ms: one timer for all devices, shown on
    /// every page. Left out while it's stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volatile: Option<i64>,
    /// What the page shows: ship strip, annunciators and panels. Flattened into the message.
    #[serde(flatten)]
    pub content: PageView,
}

impl Default for View {
    fn default() -> Self {
        View {
            rev: 0,
            page: Context::Offline,
            pinned: false,
            pin: None,
            auto: Context::Offline,
            game: Connection::NotConnected,
            traveling: false,
            missile: None,
            critical: Vec::new(),
            volatile: None,
            // Offline still draws the header (its ATC button), so start from an empty build.
            content: crate::builder::build(None, None),
        }
    }
}

/// What every device should show right now. Stays on the PC: each device gets only its own view.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Views {
    /// The view of every device that has no page of its own.
    pub auto: View,
    /// The view of each device that pinned a page since the start, by device id.
    pub devices: BTreeMap<u32, View>,
    /// The ship and the place, for the PC app.
    pub whereabouts: Whereabouts,
}

impl Views {
    /// The view `device` should show.
    pub fn of(&self, device: u32) -> &View {
        self.devices.get(&device).unwrap_or(&self.auto)
    }
}

impl From<View> for Views {
    /// The same view on every device.
    fn from(auto: View) -> Views {
        Views {
            auto,
            ..Views::default()
        }
    }
}

/// A message from the PC to the device.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
// Each message lives only until it is sent, so boxing the view would buy nothing.
#[allow(clippy::large_enum_variant)]
pub enum ServerMessage {
    /// The first message on a new connection. Says which protocol version the PC speaks.
    Hello {
        /// The protocol version, see [`PROTOCOL_VERSION`].
        protocol: u32,
    },
    /// The current view. Sent right after `Hello`, then again every time the view changes.
    View(View),
    /// Sent every 2 seconds so the device can tell the link is still alive.
    Heartbeat {
        /// The `rev` of the newest view, so the device can spot one it missed.
        rev: u64,
    },
    /// The answer to one [`ClientMessage::Press`], sent only to the device that pressed.
    PressResult {
        /// The press's `seq`.
        seq: u64,
        /// Whether the action went to the game, or why not.
        outcome: PressOutcome,
    },
    /// The answer to one [`ClientMessage::Settings`], sent only to the device that asked.
    Settings {
        /// The ask's `seq`.
        seq: u64,
        /// The answer.
        #[serde(flatten)]
        reply: SettingsReply,
    },
    /// The answer to one [`ClientMessage::Logbook`], sent only to the device that asked.
    Logbook {
        /// The ask's `seq`.
        seq: u64,
        /// The answer.
        reply: LogbookReply,
    },
}

/// What happened to a press. Only `Sent` reached the game; the rest say why it didn't.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PressOutcome {
    /// The game took the action. The button's state changes when the next frames show it.
    Sent,
    /// The page shows no such button, or it has no action the game allows.
    NotAllowed,
    /// The device pressed on a page the PC has already left.
    StalePage,
    /// The PC isn't connected to the game.
    GameOffline,
    /// The same action fired less than 300 ms ago, or the game said "too soon".
    TooFast,
    /// The game blocks the action right now (menu, cutscene, pilot incapacitated, ...).
    Blocked,
    /// The game call failed.
    GameError,
}

/// A message from the device to the PC.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    /// The first message from the device after it connects.
    Hello {
        /// A short name for the device, such as "device". Only used in logs.
        client: String,
    },
    /// The player tapped a button (the second tap, for buttons that arm).
    Press {
        /// Picked by the device, echoed in [`ServerMessage::PressResult`].
        seq: u64,
        /// The page the button was on.
        page: Context,
        /// The button's id: its field id, such as `lights`, or its action for buttons with no
        /// state.
        item: String,
        /// For hold actions (such as a charged ping): how long to hold, in milliseconds.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hold_ms: Option<u32>,
    },
    /// Show this page and stay on it, whatever the PC would pick (urgent pages still win).
    Pin {
        /// The page to keep.
        page: Context,
    },
    /// Go back to picking the page automatically.
    FollowAuto,
    /// Start or stop the volatile cargo timer. The game is not touched.
    VolatileTimer {
        /// `true` starts it (one already running goes on), `false` stops it.
        run: bool,
    },
    /// Read or change a PC setting from the device's Settings page.
    Settings {
        /// Picked by the device, echoed in [`ServerMessage::Settings`].
        seq: u64,
        /// What to do.
        ask: SettingsAsk,
    },
    /// Read from the logbook, for the device's Logbook page.
    Logbook {
        /// Picked by the device, echoed in [`ServerMessage::Logbook`].
        seq: u64,
        /// What to read.
        ask: LogbookAsk,
    },
}

/// What a device's Settings page asks the PC. Settings are never game actions, and a device
/// can't pair, forget devices or touch the game link (by design): those stay on the PC.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum SettingsAsk {
    /// Just send the current settings.
    Read,
    /// Days of session log to keep; 0 keeps everything.
    SetLogDays {
        /// The days.
        days: u32,
    },
    /// Forget the session log and totals.
    ClearLog,
    /// The EVA safe-return point, in % of suit oxygen.
    SetSafeReturn {
        /// The percent (10–90).
        percent: u32,
    },
}

/// The PC's answer to one [`ClientMessage::Settings`].
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct SettingsReply {
    /// Whether it worked.
    pub ok: bool,
    /// What happened, for the device to show, such as "SAVED".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The settings after the change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<PcSettings>,
}

/// The PC's settings as the device's Settings page shows them. Only what a device may change,
/// plus the update line: the game link and pairing stay on the PC (by design).
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct PcSettings {
    /// Days of session log kept; 0 keeps everything.
    pub log_days: u32,
    /// The EVA safe-return point, in % of suit oxygen.
    pub safe_return: u32,
    /// Whether the PC looks for a newer DoreenOS, and what it found. Changed only on the PC.
    #[serde(default)]
    pub update: UpdateCheck,
    /// How many checklists the player changed. They are edited only on the PC.
    #[serde(default)]
    pub checklists: ChecklistCount,
}

/// How many of the checklists are the player's own version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
pub struct ChecklistCount {
    /// Changed by the player.
    pub edited: usize,
    /// All that can be changed.
    pub total: usize,
}

/// Whether the PC looks for a newer DoreenOS. The device shows a line only for `Available`, and
/// its privacy text says whether the PC asks GitHub at all.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum UpdateCheck {
    /// It doesn't look: turned off in the PC window, or DoreenOS runs without the tray app.
    #[default]
    Off,
    /// It looks once a day and knows of nothing newer.
    On,
    /// A newer version is out.
    Available {
        /// The newer version, such as `0.3.1`.
        version: String,
    },
}

#[cfg(test)]
mod tests;
