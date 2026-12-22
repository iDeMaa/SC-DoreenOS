use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Which DoreenOS page fits what the player is doing right now.
///
/// The resolver checks the contexts in this order, and the first one that matches wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Context {
    /// DoreenOS is not connected to the game.
    Offline,
    /// The game is on the main menu or loading into the universe.
    NotInGame,
    /// The player is dead or downed and hasn't been revived yet.
    Downed,
    /// Walking or standing.
    OnFoot,
    /// Floating in space outside a ship.
    Eva,
    /// Spooling, aligning, jumping or cooling down the quantum drive.
    Quantum,
    /// Operating a turret or sitting in a gunner seat.
    Turret,
    /// In a fight (see [`crate::fight`]).
    Combat,
    /// In a fight, with the seat in missile mode.
    Missiles,
    /// The mining laser is in use.
    Mining,
    /// The salvage tools are in use.
    Salvage,
    /// Scanning the area around the ship.
    Scanning,
    /// Refuelling another ship.
    Refuel,
    /// In the pilot seat and resting on a surface: pre-flight and shutdown.
    Landed,
    /// Flying low and slow, or with the landing gear down: getting ready to land.
    Approach,
    /// In the pilot seat, in any other case.
    Flight,
    /// In a non-pilot seat with no operator mode
    Crew,
}

impl Context {
    /// How long this context must hold before the page switches to it.
    ///
    /// `Duration::ZERO` means the page switches straight away.
    pub fn enter_time(self) -> Duration {
        match self {
            Context::Offline | Context::NotInGame | Context::Downed => Duration::ZERO,
            Context::OnFoot | Context::Eva => Duration::from_millis(500),
            Context::Quantum => Duration::ZERO,
            // The fight tracker has already made sure.
            Context::Combat | Context::Missiles => Duration::ZERO,
            Context::Turret
            | Context::Mining
            | Context::Salvage
            | Context::Scanning
            | Context::Refuel
            | Context::Crew => Duration::from_millis(300),
            Context::Landed => Duration::from_secs(1),
            Context::Approach | Context::Flight => Duration::ZERO,
        }
    }

    /// Pages that switch at once and push a pinned page aside.
    pub fn is_urgent(self) -> bool {
        matches!(
            self,
            Context::Offline | Context::NotInGame | Context::Downed
        )
    }

    /// How long this page stays on screen after its context has ended
    pub fn exit_time(self) -> Duration {
        match self {
            Context::Quantum => Duration::from_millis(3000),
            _ => Duration::ZERO,
        }
    }
}

#[cfg(test)]
mod tests;
