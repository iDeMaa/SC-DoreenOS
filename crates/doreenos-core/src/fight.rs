use crate::resolver::{Connection, ResolverInput};
use crate::snapshot::{
    GameState, Locomotion, MasterMode, OperatorMode, QuantumState, Snapshot, VehicleSnapshot,
};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// How long a fight goes on after its last sign.
pub const FIGHT_HOLD: Duration = Duration::from_secs(45);

/// A shield drop this big (share of all shields) within [`DROP_WINDOW`] is a sign of a fight.
const DROP: f32 = 0.10;
/// The time a shield drop is measured over.
const DROP_WINDOW: Duration = Duration::from_secs(2);
/// A shield drop counts only after this wait: when the player switches to NAV or turns the
/// shields off, the level may fall a moment before the game reports the switch.
const DROP_CONFIRM: Duration = Duration::from_millis(500);
/// After a switch the player made (master mode, shield power, another ship), the shields and
/// lamps settle for this long and don't count.
const SETTLE: Duration = Duration::from_secs(5);
/// Missile mode must be held this long, so scrolling past it changes nothing.
const MISSILE_MODE_HOLD: Duration = Duration::from_millis(300);

/// Something that says a fight is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FightSign {
    /// The ship's guns fire.
    Guns,
    /// The HIT lamp came on.
    Hit,
    /// The missile warning lamp is on.
    MissileWarning,
    /// The shields fell quickly, and not because of a switch the player made.
    ShieldDrop,
    /// The seat is in missile mode.
    MissileMode,
}

/// The player's own switches that change the shields: master mode, spooled, shield power and
/// ship power.
type ShieldSwitches = (Option<MasterMode>, bool, bool, bool);

/// Works out whether the player is in a fight. The game never says so, and the guns mode
/// doesn't mean it: many pilots fly in it all the time.
#[derive(Debug, Clone, Default)]
pub struct FightTracker {
    /// When the fight ends, unless another sign comes.
    until: Option<Instant>,
    /// The kinds of sign seen in this fight, in the order they came.
    signs: Vec<FightSign>,
    /// The ship being watched. `None` before the first frame in a ship.
    ship: Option<WatchedShip>,
    /// Since when the seat has been in missile mode.
    missile_mode_since: Option<Instant>,
}

/// Ignores the ship's lamps while they settle: after boarding, and after a power switch.
#[derive(Debug, Clone)]
pub(crate) struct LampWatch {
    powered: bool,
    /// Lamps don't count before this.
    from: Instant,
}

impl LampWatch {
    pub(crate) fn new(vehicle: &VehicleSnapshot, now: Instant) -> LampWatch {
        LampWatch {
            powered: vehicle.powered,
            from: now + SETTLE,
        }
    }

    /// Whether the lamps in this frame count.
    pub(crate) fn settled(&mut self, vehicle: &VehicleSnapshot, now: Instant) -> bool {
        if vehicle.powered != self.powered {
            *self = LampWatch::new(vehicle, now);
        }
        now >= self.from
    }
}

/// What the tracker remembers about the current ship between frames.
#[derive(Debug, Clone)]
struct WatchedShip {
    name: Option<String>,
    lamps: LampWatch,
    /// The HIT lamp's level on the last frame.
    hit_level: u8,
    switches: ShieldSwitches,
    /// Shield drops don't count before this.
    shields_from: Instant,
    /// Shield levels over the last [`DROP_WINDOW`].
    levels: VecDeque<(Instant, f32)>,
    /// When a big drop was noticed that still has to be confirmed.
    drop_since: Option<Instant>,
}

impl WatchedShip {
    fn new(vehicle: &VehicleSnapshot, now: Instant) -> WatchedShip {
        WatchedShip {
            name: vehicle.name.clone(),
            lamps: LampWatch::new(vehicle, now),
            hit_level: vehicle.hit_level,
            switches: switches(vehicle),
            shields_from: now + SETTLE,
            levels: VecDeque::new(),
            drop_since: None,
        }
    }

    /// The HIT lamp came on, or went from minor to major. A lamp that just stays on is not a
    /// new hit, so a lamp that never goes out can't keep the fight going forever.
    fn hit(&mut self, vehicle: &VehicleSnapshot, settled: bool) -> bool {
        let worse = vehicle.hit_level > self.hit_level;
        self.hit_level = vehicle.hit_level;
        worse && settled
    }

    /// The shields fell by [`DROP`] within [`DROP_WINDOW`] while nothing the player switched
    /// explains it: SCM, spooled, shields powered, and all of that unchanged for a while.
    fn shield_drop(&mut self, vehicle: &VehicleSnapshot, now: Instant) -> bool {
        let switches = switches(vehicle);
        if switches != self.switches {
            self.switches = switches;
            self.shields_from = now + SETTLE;
        }
        let up = switches == (Some(MasterMode::Scm), true, true, true);
        let Some(level) = vehicle.shields.filter(|_| up && now >= self.shields_from) else {
            self.levels.clear();
            self.drop_since = None;
            return false;
        };

        self.levels.push_back((now, level));
        while self
            .levels
            .front()
            .is_some_and(|(at, _)| now.duration_since(*at) > DROP_WINDOW)
        {
            self.levels.pop_front();
        }
        let highest = self.levels.iter().map(|(_, l)| *l).fold(level, f32::max);
        if highest - level >= DROP {
            self.drop_since.get_or_insert(now);
        }

        let confirmed = self
            .drop_since
            .is_some_and(|since| now.duration_since(since) >= DROP_CONFIRM);
        if confirmed {
            self.drop_since = None;
        }
        confirmed
    }
}

fn switches(vehicle: &VehicleSnapshot) -> ShieldSwitches {
    (
        vehicle.master_mode,
        vehicle.master_spooled,
        vehicle.shields_powered,
        vehicle.powered,
    )
}

impl FightTracker {
    /// Feeds one input taken at `now` and returns whether a fight is on.
    pub fn update(&mut self, input: &ResolverInput, now: Instant) -> bool {
        let snapshot = input.snapshot;
        if is_over(input) {
            *self = FightTracker::default();
            return false;
        }
        // A frame without the seat or the ship says nothing either way.
        let Some(vehicle) = snapshot
            .vehicle
            .as_ref()
            .filter(|_| snapshot.locomotion == Some(Locomotion::Seated))
        else {
            self.ship = None;
            self.missile_mode_since = None;
            return self.still_on(now);
        };

        if let Some(ship) = &self.ship
            && ship.name != vehicle.name
        {
            // Another ship: whatever happened to the old one is over.
            *self = FightTracker::default();
        }
        for sign in self.signs_now(snapshot, vehicle, now) {
            if !self.signs.contains(&sign) {
                self.signs.push(sign);
            }
            self.until = Some(now + FIGHT_HOLD);
        }
        self.still_on(now)
    }

    /// The kinds of sign seen in the current fight, in the order they came.
    pub fn signs(&self) -> &[FightSign] {
        &self.signs
    }

    /// Whether the fight is still on at `now`. Forgets its signs once it's over.
    fn still_on(&mut self, now: Instant) -> bool {
        let on = self.until.is_some_and(|until| now < until);
        if !on {
            self.until = None;
            self.signs.clear();
        }
        on
    }

    /// The signs in this frame.
    fn signs_now(
        &mut self,
        snapshot: &Snapshot,
        vehicle: &VehicleSnapshot,
        now: Instant,
    ) -> Vec<FightSign> {
        let ship = self
            .ship
            .get_or_insert_with(|| WatchedShip::new(vehicle, now));
        let settled = ship.lamps.settled(vehicle, now);

        // The recoil signal could also come from a mining or salvage laser.
        let tool = matches!(
            snapshot.operator_mode,
            Some(OperatorMode::Mining | OperatorMode::Salvage | OperatorMode::Refuel)
        );
        let guns = snapshot.gunfire > 0.0 && !tool;
        let hit = ship.hit(vehicle, settled);
        let warning = vehicle.missile_warning && settled;
        let drop = ship.shield_drop(vehicle, now);

        let missile_mode = if snapshot.operator_mode == Some(OperatorMode::Missile) {
            let since = *self.missile_mode_since.get_or_insert(now);
            now.duration_since(since) >= MISSILE_MODE_HOLD
        } else {
            self.missile_mode_since = None;
            false
        };

        [
            (guns, FightSign::Guns),
            (hit, FightSign::Hit),
            (warning, FightSign::MissileWarning),
            (drop, FightSign::ShieldDrop),
            (missile_mode, FightSign::MissileMode),
        ]
        .into_iter()
        .filter_map(|(seen, sign)| seen.then_some(sign))
        .collect()
    }
}

/// Whether the moment itself rules a fight out: no game, downed, out of the seat, resting on
/// the ground or already jumping away.
fn is_over(input: &ResolverInput) -> bool {
    let snapshot = input.snapshot;
    let vehicle = snapshot.vehicle.as_ref();
    input.connection == Connection::NotConnected
        || input.downed
        || !snapshot.has_actor
        || matches!(
            snapshot.game_state,
            Some(GameState::FrontEnd | GameState::Loading)
        )
        || matches!(
            snapshot.locomotion,
            Some(Locomotion::OnFoot | Locomotion::Eva)
        )
        || vehicle.is_some_and(|v| v.is_landed || v.quantum == Some(QuantumState::Traveling))
}

#[cfg(test)]
mod tests;
