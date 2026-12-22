use crate::context::Context;
use crate::fight::{FightSign, FightTracker};
use crate::snapshot::{
    CrewRole, Deployment, GameState, Locomotion, OperatorMode, QuantumState, Snapshot,
    VehicleSnapshot,
};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// Whether DoreenOS has a live connection to the game.
///
/// The app turns the SDK's `ConnectionStatus` into this, so the core never depends on the client crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Connection {
    /// Frames are arriving.
    Connected,
    /// Disconnected, still connecting, or the passphrase was refused.
    NotConnected,
}

/// Everything the resolver needs to pick a context for one moment.
#[derive(Debug, Clone, Copy)]
pub struct ResolverInput<'a> {
    /// The connection to the game.
    pub connection: Connection,
    /// The player died and hasn't been revived yet. The app works this out from the SDK's life events.
    pub downed: bool,
    /// The newest snapshot of the game.
    pub snapshot: &'a Snapshot,
}

/// Whether a pilot's vehicle counts on approach
///
/// Entering and leaving use different limits (hysteresis), so hovering near one limit
/// doesn't flip the page back and forth
fn on_approach(vehicle: &VehicleSnapshot, current: Context) -> bool {
    let gear_down = matches!(
        vehicle.gear,
        Some(Deployment::Deploying | Deployment::Deployed)
    );

    if current == Context::Approach {
        // Stay until the gear is up AND (higher than 400m OR faster than 120m/s)
        let high = vehicle
            .radar_altitude
            .is_some_and(|altitude| altitude > 400.0);
        let fast = vehicle.speed.is_some_and(|speed| speed > 120.0);

        !(!gear_down && (high || fast))
    } else {
        let low = vehicle
            .radar_altitude
            // 0 is what space reads (no ground under you): not an approach.
            .is_some_and(|altitude| altitude > 0.0 && altitude < 250.0);
        let slow = vehicle.speed.is_some_and(|speed| speed < 60.0);
        gear_down || (low && slow)
    }
}

/// Picks the context that matches the input right now, with no timing.
///
/// The rules are checked top to bottom and the first match wins. `current` is the context on screen
/// now, `fighting` is what the [`FightTracker`] says.
pub fn classify(input: &ResolverInput, current: Context, fighting: bool) -> Context {
    let snapshot = input.snapshot;

    // 1. Offline
    if input.connection == Connection::NotConnected {
        return Context::Offline;
    }

    // 2. Not in game: on the menu, loading, or no player in the frame at all.
    if matches!(
        snapshot.game_state,
        Some(GameState::FrontEnd | GameState::Loading)
    ) || !snapshot.has_actor
    {
        return Context::NotInGame;
    }

    // 3. Downed
    if input.downed {
        return Context::Downed;
    }

    // 4 and 5. On foot and EVA
    match snapshot.locomotion {
        Some(Locomotion::OnFoot) => return Context::OnFoot,
        Some(Locomotion::Eva) => return Context::Eva,
        Some(Locomotion::Seated) | None => {}
    }

    // 6. Quantum: seated, and the drive is busy, or you're picking a destination.
    let seated = snapshot.locomotion == Some(Locomotion::Seated);
    let drive_busy = matches!(
        snapshot
            .vehicle
            .as_ref()
            .and_then(|vehicle| vehicle.quantum),
        Some(QuantumState::Aligning | QuantumState::Traveling | QuantumState::Cooldown)
    );

    // Only the pilot's page: crew and gunners keep their own pages, which show the jump
    // (Figma Crew and Turret).
    let flies = matches!(snapshot.crew_role, None | Some(CrewRole::Pilot));
    if seated
        && flies
        && (drive_busy || snapshot.operator_mode == Some(OperatorMode::QuantumNavigation))
    {
        return Context::Quantum;
    }

    // 7. Turret
    if snapshot.operator_mode == Some(OperatorMode::Turret)
        || snapshot.crew_role == Some(CrewRole::Gunner)
    {
        return Context::Turret;
    }

    let pilot = snapshot.crew_role == Some(CrewRole::Pilot);

    if let Some(vehicle) = snapshot.vehicle.as_ref().filter(|_| pilot) {
        // 8. Landed, whatever the seat's mode or a stray sign of a fight (by design)
        if vehicle.is_landed {
            return Context::Landed;
        }
    }

    // 9. Combat: a fight is on, whatever the seat's mode. The guns mode alone is not a fight
    // (by design): pilots often sit in it all the time. Crew with no mode keep their page.
    if fighting && (pilot || snapshot.operator_mode.is_some()) {
        return if snapshot.operator_mode == Some(OperatorMode::Missile) {
            Context::Missiles
        } else {
            Context::Combat
        };
    }

    if let Some(vehicle) = snapshot.vehicle.as_ref().filter(|_| pilot) {
        // 10. Approach
        if on_approach(vehicle, current) {
            return Context::Approach;
        }
    }

    // 11. Scanning
    match snapshot.operator_mode {
        Some(OperatorMode::Scanning) => return Context::Scanning,
        // Mining, Salvage and Refuel are switched off for now (by design): those seats keep
        // the flight pages. Their layouts stay, to come back later.
        Some(
            OperatorMode::Mining
            | OperatorMode::Salvage
            | OperatorMode::Refuel
            | OperatorMode::Inactive
            | OperatorMode::Flight
            | OperatorMode::Combat
            | OperatorMode::Missile
            | OperatorMode::Turret
            | OperatorMode::QuantumNavigation,
        )
        | None => {}
    }

    if seated && !pilot && snapshot.operator_mode.is_none() {
        Context::Crew
    } else {
        Context::Flight
    }
}

/// Turns a stream of inputs into a stable page: a new context must hold for its enter time before
/// the page switches to it
#[derive(Debug, Clone)]
pub struct ModeResolver {
    /// The context on screen
    current: Context,

    /// A different context that wants to take over, and when it first appeared
    candidate: Option<(Context, Instant)>,

    /// The pinned context on screen
    pinned: Option<Context>,

    /// Whether the player is in a fight
    fight: FightTracker,
}

impl Default for ModeResolver {
    fn default() -> Self {
        ModeResolver {
            current: Context::Offline,
            candidate: None,
            pinned: None,
            fight: FightTracker::default(),
        }
    }
}

impl ModeResolver {
    /// The context the resolver picks automatically
    pub fn current(&self) -> Context {
        self.current
    }

    /// What the current fight was recognized by, in the order it came
    pub fn fight_signs(&self) -> &[FightSign] {
        self.fight.signs()
    }

    /// Whether a fight is on, also while a pinned page hides Combat
    pub fn is_fighting(&self) -> bool {
        !self.fight.signs().is_empty()
    }

    /// Feeds one input taken at `now` and returns the context to show
    pub fn update(&mut self, input: &ResolverInput, now: Instant) -> Context {
        let fighting = self.fight.update(input, now);
        let wanted = classify(input, self.current, fighting);

        if wanted == self.current {
            self.candidate = None;
            return self.shown();
        }

        let since = match self.candidate {
            Some((context, since)) if context == wanted => since,
            _ => {
                self.candidate = Some((wanted, now));
                now
            }
        };

        let delay = if wanted.is_urgent() {
            Duration::ZERO
        } else {
            wanted.enter_time().max(self.current.exit_time())
        };

        if now.duration_since(since) >= delay {
            if matches!(wanted, Context::OnFoot | Context::Eva) {
                self.unpin();
            }

            self.current = wanted;
            self.candidate = None;

            return self.shown();
        }

        self.shown()
    }

    /// Shows `page` until unpinned, whatever the resolver picks (urgent picks still win)
    pub fn pin(&mut self, page: Context) {
        self.pinned = Some(page);
    }

    /// Goes back to automatic page switching
    pub fn unpin(&mut self) {
        self.pinned = None;
    }

    /// The page to draw: the pinned page, unless the resolver's context is urgent
    pub fn shown(&self) -> Context {
        match self.pinned {
            Some(page) if !self.current.is_urgent() => page,
            _ => self.current,
        }
    }

    /// Returns if a page is pinned by the user
    pub fn is_pinned(&self) -> bool {
        self.pinned.is_some() && !self.current.is_urgent()
    }
}

#[cfg(test)]
mod tests;
