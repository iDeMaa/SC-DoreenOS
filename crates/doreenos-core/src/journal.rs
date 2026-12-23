//! The session journal: what happened this session (stats, a log of events, and a record of each
//! landing, flight and jump) and the ship the player last left. A session that ended goes to the
//! logbook as it is. [`crate::derive::Deriver`] writes it; the session saves it on the PC so a
//! restart loses nothing, and the device shows it on Flight, Quantum, Landed, the Recent strips,
//! Offline and Not in game.

use serde::{Deserialize, Serialize};

/// How long the game may be away before the next frame starts a new session.
pub const SESSION_GAP_MS: i64 = 15 * 60 * 1000;

/// One thing that happened, as the device lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    /// When, as Unix ms.
    pub at: i64,
    /// What kind of event, for filtering (a Quantum page shows only jumps).
    pub kind: LogKind,
    /// The headline, such as "Departed Area18".
    pub title: String,
    /// The second line, such as "ArcCorp · Riker Memorial". Empty when none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

/// Kinds of log entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogKind {
    /// Took off.
    Departed,
    /// Touched down.
    Landed,
    /// A finished quantum jump.
    Jump,
    /// A new tracked contract.
    Contract,
    /// Sat down in a ship.
    Boarded,
    /// Left the ship.
    LeftShip,
    /// Incapacitated.
    Downed,
    /// Back on your feet.
    Revived,
}

/// Running totals for one session.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    /// Time in the universe, in s.
    pub play_s: f64,
    /// Time flying (in a ship, not landed), in s.
    pub flight_s: f64,
    /// Time flying in SCM, in s.
    pub scm_s: f64,
    /// Distance flown, in m (speed over time; the game sends no position).
    pub distance_m: f64,
    /// Highest speed, in m/s.
    pub top_speed: f64,
    /// Highest G felt.
    pub peak_g: f64,
    /// Quantum jumps finished.
    pub jumps: u32,
    /// Flights (take-off to landing) finished.
    pub flights: u32,
    /// Wallet at the session's first frame that had one.
    pub uec_start: Option<i64>,
    /// Wallet now.
    pub uec_now: Option<i64>,
    /// The best touchdown grade, such as "SMOOTH". Empty before the first landing.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub best_landing: String,
}

/// The ship as the player left it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LastShip {
    /// When the player left, as Unix ms.
    pub left_at: i64,
    /// Ship name.
    pub name: String,
    /// Maker.
    pub maker: String,
    /// Where it was left.
    pub place: String,
    /// "LANDED" or "IN FLIGHT".
    pub parked: String,
    /// Doors as the game said ("CLOSED", "OPEN").
    pub doors: String,
    /// Door locks ("LOCKED", "UNLOCKED").
    pub locks: String,
    /// Hydrogen, %.
    pub h2: Option<f64>,
    /// Quantum fuel, %.
    pub qt: Option<f64>,
}

/// A finished flight, from take-off to landing (the Landed page's debrief).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Flight {
    /// Time in the air, in s.
    pub duration_s: f64,
    /// Distance flown, in m.
    pub distance_m: f64,
    /// Jumps made.
    pub jumps: u32,
    /// Hydrogen used, percentage points.
    pub h2_used: Option<f64>,
    /// Quantum fuel used, percentage points.
    pub qt_used: Option<f64>,
    /// Touchdown grade, such as "SMOOTH".
    pub grade: String,
    /// Vertical speed at touchdown, m/s (negative is down).
    pub touchdown_vsi: f64,
    /// G at touchdown.
    pub touchdown_g: f64,
    /// Wallet change from take-off to touchdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uec: Option<i64>,
    /// When it took off, as Unix ms. 0 when DoreenOS didn't see the take-off.
    #[serde(default)]
    pub at: i64,
    /// The ship.
    #[serde(default)]
    pub ship: String,
    /// Where it took off.
    #[serde(default)]
    pub from: String,
    /// Where it landed.
    #[serde(default)]
    pub to: String,
}

/// One touchdown, for the logbook's landings and trends.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Landing {
    /// When, as Unix ms.
    pub at: i64,
    /// Where.
    pub place: String,
    /// The ship.
    pub ship: String,
    /// The grade, such as "SMOOTH" (see [`grade`]).
    pub grade: String,
    /// Vertical speed at contact, in m/s (negative is down).
    pub vsi: f64,
    /// G at contact, when the game sent any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub g: Option<f64>,
}

/// One finished quantum jump, for the logbook.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct JumpRecord {
    /// When travel started, as Unix ms.
    pub at: i64,
    /// Where the drive started aligning. Empty when unknown.
    pub from: String,
    /// The destination.
    pub to: String,
    /// The ship.
    pub ship: String,
    /// Length of the jump, in m.
    pub distance_m: f64,
    /// Time spent travelling, in s.
    pub duration_s: f64,
    /// Quantum fuel used, percentage points.
    pub qt_used: f64,
}

/// One session's journal.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Session {
    /// When it started, as Unix ms.
    pub started: i64,
    /// The last frame it saw, as Unix ms.
    pub last_seen: i64,
    /// Totals.
    pub stats: Stats,
    /// Events, oldest first.
    pub log: Vec<LogEntry>,
    /// The last finished flight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_flight: Option<Flight>,
    /// Every landing, oldest first.
    #[serde(default)]
    pub landings: Vec<Landing>,
    /// Every flight seen from take-off to landing, oldest first.
    #[serde(default)]
    pub flights: Vec<Flight>,
    /// Every finished quantum jump, oldest first.
    #[serde(default)]
    pub jumps: Vec<JumpRecord>,
    /// True for sessions that go to the logbook when they end. Sessions saved before the
    /// logbook existed read as false: they may be mock flights, so they stay out.
    #[serde(default)]
    pub recorded: bool,
}

impl Session {
    /// Whether the logbook should get this session: recorded, and something happened in it.
    /// Sitting in the main menu alone doesn't count.
    pub fn belongs_in_logbook(&self) -> bool {
        self.recorded && (self.stats.play_s > 0.0 || !self.log.is_empty())
    }

    /// Drops log entries older than `oldest` (Unix ms). Totals, landings, flights and jumps
    /// stay. Returns whether anything went.
    pub fn prune_log(&mut self, oldest: i64) -> bool {
        let before = self.log.len();
        self.log.retain(|e| e.at >= oldest);
        self.log.len() != before
    }
}

/// The oldest log entry to keep, as Unix ms, or `None` when `days` is 0 (keep everything).
pub fn oldest_kept(now_ms: i64, days: u32) -> Option<i64> {
    (days > 0).then(|| now_ms - i64::from(days) * 24 * 3600 * 1000)
}

/// Everything saved on the PC between restarts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Journal {
    /// The session going on (or the last one, until the game is back).
    pub current: Option<Session>,
    /// The session before it, for "Last session" on Offline and Not in game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<Session>,
    /// The ship the player last left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_ship: Option<LastShip>,
    /// When the volatile cargo timer was started, as Unix ms. `None` while it's stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volatile_since: Option<i64>,
}

impl Journal {
    /// The session for a frame seen at `now_ms`: the current one, or a new one when the game
    /// was away longer than [`SESSION_GAP_MS`] (the old one becomes `previous`).
    pub fn session_at(&mut self, now_ms: i64) -> &mut Session {
        self.end_stale(now_ms);
        let session = self.current.get_or_insert_with(|| Session {
            started: now_ms,
            last_seen: now_ms,
            recorded: true,
            ..Session::default()
        });
        session.last_seen = now_ms;
        session
    }

    /// Whether the game was away longer than [`SESSION_GAP_MS`].
    fn is_stale(&self, now_ms: i64) -> bool {
        self.current
            .as_ref()
            .is_some_and(|s| now_ms - s.last_seen > SESSION_GAP_MS)
    }

    /// When the volatile cargo timer was started. It ends with the session, also while the game
    /// is still away.
    pub fn volatile_at(&self, now_ms: i64) -> Option<i64> {
        self.volatile_since.filter(|_| !self.is_stale(now_ms))
    }

    /// Ends the current session when the game was away longer than [`SESSION_GAP_MS`]: it
    /// becomes `previous`. Returns whether one ended.
    pub fn end_stale(&mut self, now_ms: i64) -> bool {
        let stale = self.is_stale(now_ms);
        if stale {
            self.previous = self.current.take();
            // Whatever was in the hold belonged to that session.
            self.volatile_since = None;
        }
        stale
    }

    /// Ends a current session from before the logbook existed, so nothing new is added to it
    /// and the next frame starts one that is recorded.
    pub fn end_unrecorded(&mut self) {
        if self.current.as_ref().is_some_and(|s| !s.recorded) {
            self.previous = self.current.take();
        }
    }

    /// Drops log entries older than `days` (0 keeps everything). Only entries: totals and
    /// records stay.
    pub fn prune(&mut self, now_ms: i64, days: u32) {
        let Some(oldest) = oldest_kept(now_ms, days) else {
            return;
        };
        for session in [&mut self.current, &mut self.previous]
            .into_iter()
            .flatten()
        {
            session.prune_log(oldest);
        }
    }
}

/// The touchdown grade for a vertical speed at contact (m/s, negative is down), best first:
/// SMOOTH under 4 m/s, ROUGH under 8, HARD from 8 (by design). The Approach VSI bands use the
/// same lines.
pub fn grade(vsi: f64) -> &'static str {
    match vsi.abs() {
        v if v < 4.0 => "SMOOTH",
        v if v < 8.0 => "ROUGH",
        _ => "HARD",
    }
}

/// Grades from best to worst, as [`grade`] gives them.
const GRADES: [&str; 3] = ["SMOOTH", "ROUGH", "HARD"];

/// Whether grade `a` is better than grade `b` (an unknown or empty `b` is beaten by any grade).
pub fn better(a: &str, b: &str) -> bool {
    let rank = |g: &str| GRADES.iter().position(|x| *x == g).unwrap_or(GRADES.len());
    rank(a) < rank(b)
}

#[cfg(test)]
mod tests;
