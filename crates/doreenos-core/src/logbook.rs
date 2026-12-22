//! What a device's Logbook page asks the PC, and the answers. Pure: the caller reads the
//! sessions from disk and passes them in, oldest first. Times are Unix ms and numbers are plain,
//! because the device groups by its own dates and draws graphs; it also formats them.

use crate::journal::{Landing, LogEntry, SESSION_GAP_MS, Session};
use serde::{Deserialize, Serialize};

/// How many sessions one [`LogbookAsk::Sessions`] answers with.
pub const SESSIONS_PER_PAGE: usize = 50;
/// How many landings one [`LogbookAsk::Landings`] answers with. The graph shows the last 30.
pub const LANDINGS_PER_PAGE: usize = 100;
/// Shorter sessions stay out of the trends, so a quick login doesn't distort them.
const MIN_TREND_S: f64 = 5.0 * 60.0;

/// One question from the Logbook page. Nothing here can change the logbook.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum LogbookAsk {
    /// A page of session headings, newest first.
    Sessions {
        /// Only sessions that started before this (the last one the device has).
        #[serde(default)]
        before: Option<i64>,
    },
    /// The log of one session.
    Session {
        /// When it started, which is also its id.
        started: i64,
    },
    /// A page of landings, newest first, and the numbers over all of them.
    Landings {
        /// Only landings before this (the last one the device has).
        #[serde(default)]
        before: Option<i64>,
    },
    /// One point per session for the graphs.
    Trends {
        /// How many of the newest sessions; 0 is all of them.
        last: usize,
    },
}

/// The answer to one [`LogbookAsk`].
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum LogbookReply {
    /// To [`LogbookAsk::Sessions`].
    Sessions {
        /// All sessions in the logbook.
        total: usize,
        /// When the first one started.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since: Option<i64>,
        /// This page, newest first.
        sessions: Vec<SessionHead>,
        /// Whether older ones are left to ask for.
        more: bool,
    },
    /// To [`LogbookAsk::Session`].
    Session {
        /// Its heading, as fresh as the log.
        head: SessionHead,
        /// Its log, newest first.
        log: Vec<LogEntry>,
    },
    /// To [`LogbookAsk::Landings`].
    Landings {
        /// Numbers over every landing.
        summary: LandingSummary,
        /// This page, newest first.
        landings: Vec<Landing>,
        /// Whether older ones are left to ask for.
        more: bool,
    },
    /// To [`LogbookAsk::Trends`].
    Trends {
        /// Sums over the points. Its `vsi` is the mean of every landing in them.
        total: TrendPoint,
        /// Averages per session. Wallet and touchdown count only sessions that have them.
        average: TrendAverage,
        /// One per session, oldest first.
        points: Vec<TrendPoint>,
    },
    /// No answer, and why, for the device to show.
    Failed {
        /// Such as "SESSION NOT FOUND".
        text: String,
    },
}

/// A session's heading.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct SessionHead {
    /// When it started, which is also its id.
    pub started: i64,
    /// The last frame it saw.
    pub ended: i64,
    /// True for the session going on now.
    pub live: bool,
    /// Time in the universe, in s.
    pub play_s: f64,
    /// Flights finished.
    pub flights: u32,
    /// Quantum jumps finished.
    pub jumps: u32,
    /// Distance flown, in m (an estimate).
    pub distance_m: f64,
    /// Wallet change. `None` when the game sent no wallet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uec: Option<i64>,
}

/// Numbers over every landing in the logbook.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct LandingSummary {
    /// How many there are.
    pub total: usize,
    /// How many were graded SMOOTH.
    pub smooth: usize,
    /// How many were graded ROUGH.
    pub rough: usize,
    /// How many were graded HARD.
    pub hard: usize,
    /// The gentlest vertical speed, in m/s (negative is down). `None` without landings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub softest: Option<f64>,
    /// The mean vertical speed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub average: Option<f64>,
    /// The hardest vertical speed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardest: Option<f64>,
}

/// One session in the trends, or the sums over all of them.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct TrendPoint {
    /// When the session started (the first one, for the sums).
    pub started: i64,
    /// Time in the universe, in s.
    pub play_s: f64,
    /// Flights finished.
    pub flights: u32,
    /// Quantum jumps finished.
    pub jumps: u32,
    /// Distance flown, in m.
    pub distance_m: f64,
    /// Wallet change, when the game sent a wallet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uec: Option<i64>,
    /// Mean vertical speed at touchdown, in m/s. `None` without a landing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vsi: Option<f64>,
}

/// Averages per session over the trends.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct TrendAverage {
    /// Time in the universe, in s.
    pub play_s: f64,
    /// Distance flown, in m.
    pub distance_m: f64,
    /// Wallet change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uec: Option<f64>,
}

/// A session's heading as of `now_ms`. `current` when it's the one in `session.json`.
pub fn head(session: &Session, current: bool, now_ms: i64) -> SessionHead {
    let stats = &session.stats;
    SessionHead {
        started: session.started,
        ended: session.last_seen,
        live: current && now_ms - session.last_seen <= SESSION_GAP_MS,
        play_s: stats.play_s,
        flights: stats.flights,
        jumps: stats.jumps,
        distance_m: stats.distance_m,
        uec: wallet_change(session),
    }
}

/// The answer to [`LogbookAsk::Sessions`]; `current` is the id of the session going on.
pub fn sessions(
    all: &[&Session],
    before: Option<i64>,
    current: Option<i64>,
    now_ms: i64,
) -> LogbookReply {
    let older = all
        .iter()
        .rev()
        .filter(|s| before.is_none_or(|b| s.started < b));
    let (page, more) = page(older, SESSIONS_PER_PAGE);
    LogbookReply::Sessions {
        total: all.len(),
        since: all.first().map(|s| s.started),
        sessions: page
            .into_iter()
            .map(|s| head(s, current == Some(s.started), now_ms))
            .collect(),
        more,
    }
}

/// The answer to [`LogbookAsk::Session`]. The log goes by time: a jump is logged when it ends
/// but stamped with its start.
pub fn session(session: &Session, current: bool, now_ms: i64) -> LogbookReply {
    let mut log = session.log.clone();
    log.sort_by_key(|e| e.at);
    log.reverse();
    LogbookReply::Session {
        head: head(session, current, now_ms),
        log,
    }
}

/// The answer to [`LogbookAsk::Landings`].
pub fn landings(all: &[&Session], before: Option<i64>) -> LogbookReply {
    let every = || all.iter().flat_map(|s| &s.landings);
    let graded = |grade: &str| every().filter(|l| l.grade == grade).count();
    let speeds = || every().map(|l| l.vsi);
    let older = every().rev().filter(|l| before.is_none_or(|b| l.at < b));
    let (page, more) = page(older, LANDINGS_PER_PAGE);
    LogbookReply::Landings {
        summary: LandingSummary {
            total: every().count(),
            smooth: graded("SMOOTH"),
            rough: graded("ROUGH"),
            hard: graded("HARD"),
            softest: speeds().reduce(f64::max),
            average: mean(speeds()),
            hardest: speeds().reduce(f64::min),
        },
        landings: page.into_iter().cloned().collect(),
        more,
    }
}

/// The answer to [`LogbookAsk::Trends`].
pub fn trends(all: &[&Session], last: usize) -> LogbookReply {
    let mut long: Vec<&Session> = all
        .iter()
        .copied()
        .filter(|s| s.stats.play_s >= MIN_TREND_S)
        .collect();
    if last > 0 {
        long.drain(..long.len().saturating_sub(last));
    }
    let points: Vec<TrendPoint> = long
        .iter()
        .map(|s| TrendPoint {
            started: s.started,
            play_s: s.stats.play_s,
            flights: s.stats.flights,
            jumps: s.stats.jumps,
            distance_m: s.stats.distance_m,
            uec: wallet_change(s),
            vsi: mean(s.landings.iter().map(|l| l.vsi)),
        })
        .collect();
    let wallets = || points.iter().filter_map(|p| p.uec);
    #[allow(clippy::cast_precision_loss)]
    let average = TrendAverage {
        play_s: mean(points.iter().map(|p| p.play_s)).unwrap_or_default(),
        distance_m: mean(points.iter().map(|p| p.distance_m)).unwrap_or_default(),
        uec: mean(wallets().map(|u| u as f64)),
    };
    let total = TrendPoint {
        started: points.first().map_or(0, |p| p.started),
        play_s: points.iter().map(|p| p.play_s).sum(),
        flights: points.iter().map(|p| p.flights).sum(),
        jumps: points.iter().map(|p| p.jumps).sum(),
        distance_m: points.iter().map(|p| p.distance_m).sum(),
        uec: wallets().reduce(|a, b| a + b),
        vsi: mean(long.iter().flat_map(|s| &s.landings).map(|l| l.vsi)),
    };
    LogbookReply::Trends {
        total,
        average,
        points,
    }
}

fn wallet_change(session: &Session) -> Option<i64> {
    let stats = &session.stats;
    stats.uec_start.zip(stats.uec_now).map(|(a, b)| b - a)
}

/// The first `size` items, and whether there are more.
fn page<T>(mut items: impl Iterator<Item = T>, size: usize) -> (Vec<T>, bool) {
    let page = items.by_ref().take(size).collect();
    (page, items.next().is_some())
}

/// The mean, or `None` of nothing.
fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, count) = values.fold((0.0, 0.0), |(sum, count), v| (sum + v, count + 1.0));
    (count > 0.0).then(|| sum / count)
}

#[cfg(test)]
mod tests;
