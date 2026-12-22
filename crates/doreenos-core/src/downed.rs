//! Decides whether the player is downed.
//!
//! The SDK reports a death and a revive as events. Some game modes (Arena Commander, for one)
//! respawn the player without a revive event, so waiting for one leaves DoreenOS stuck on the
//! Downed page. The tracker therefore also ends "downed" when the player is clearly somewhere
//! else: a different seat, ship, way of moving or game screen than at the moment of death.

use crate::snapshot::{GameState, Locomotion, Snapshot};
use std::time::{Duration, Instant};

/// Changes in the first moments after a death are part of dying (falling out of a seat, the
/// ship breaking up), not a respawn.
pub const SETTLE: Duration = Duration::from_secs(3);

/// A life event from the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Life {
    /// The player died.
    Died,
    /// The player spawned or respawned.
    Revived,
}

/// Where the player is, compared before and after a death.
#[derive(Debug, Clone, PartialEq)]
struct Whereabouts {
    game_state: Option<GameState>,
    has_actor: bool,
    locomotion: Option<Locomotion>,
    vehicle: Option<Option<String>>,
}

impl Whereabouts {
    fn of(snapshot: &Snapshot) -> Whereabouts {
        Whereabouts {
            game_state: snapshot.game_state,
            has_actor: snapshot.has_actor,
            locomotion: snapshot.locomotion,
            vehicle: snapshot.vehicle.as_ref().map(|v| v.name.clone()),
        }
    }
}

/// Tracks death and revival. Feed it each new life event and ask it every tick.
#[derive(Debug, Default)]
pub struct DownedTracker {
    died: Option<(Instant, Whereabouts)>,
}

impl DownedTracker {
    /// A new life event arrived.
    pub fn on_event(&mut self, event: Life, snapshot: &Snapshot, now: Instant) {
        self.died = match event {
            Life::Died => Some((now, Whereabouts::of(snapshot))),
            Life::Revived => None,
        };
    }

    /// Whether the player is still downed. Ends once the player shows up somewhere new after
    /// [`SETTLE`], even without a revive event.
    pub fn is_downed(&mut self, snapshot: &Snapshot, now: Instant) -> bool {
        if let Some((at, before)) = &self.died
            && now.duration_since(*at) >= SETTLE
            && Whereabouts::of(snapshot) != *before
        {
            self.died = None;
        }
        self.died.is_some()
    }
}

#[cfg(test)]
mod tests;
