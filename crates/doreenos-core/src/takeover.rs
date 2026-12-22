use crate::builder::number;
use crate::context::Context;
use crate::derive::{Derived, safe_return};
use crate::fight::LampWatch;
use crate::resolver::{Connection, ModeResolver, ResolverInput};
use crate::snapshot::{Locomotion, QuantumState, VehicleSnapshot};
use crate::view::Critical;
use sc_telemetry_proto::v1::TelemetryStreamResponse as Frame;
use std::time::{Duration, Instant};

/// Fuel levels (%) that take over the screen (by design).
const FUEL_LEVELS: [f64; 2] = [10.0, 5.0];
/// Oxygen levels (%) under the safe-return point that take over the screen again.
const OXYGEN_LEVELS: [f64; 2] = [25.0, 10.0];
/// A level warns again only after the value has risen this far above it.
const REARM: f64 = 5.0;
/// A warning goes once the value is this far above its level, so it doesn't come and go.
const SLACK: f64 = 1.0;
/// A value must be low for this long: one odd frame, such as zeros while loading, is no warning.
const CONFIRM: Duration = Duration::from_millis(500);
/// The missile lamp counts as out after this long, so a flickering lamp isn't many missiles.
const LAMP_OUT: Duration = Duration::from_secs(1);

/// Decides which warnings go beyond the banner: the red frame for a missile, and the full screen
/// for low oxygen and fuel. [`Takeover::critical_on`] says what a device's page lets through.
#[derive(Debug, Clone, Default)]
pub struct TakeoverTracker {
    oxygen: Level,
    h2: Level,
    qt: Level,
    /// The ship the fuel levels belong to. Kept while the player is out of it.
    ship: Option<String>,
    lamps: Option<LampWatch>,
    missile: Option<Missile>,
}

/// The missile warning under way.
#[derive(Debug, Clone, Copy)]
struct Missile {
    /// When it began, as Unix ms.
    at: i64,
    lamp_seen: Instant,
}

/// The warnings on right now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Takeover {
    /// When the missile warning began, as Unix ms. `None` without one.
    pub missile: Option<i64>,
    /// What is critically low, the most important first.
    pub critical: Vec<Critical>,
}

impl Takeover {
    /// What takes over the screen of a device that shows `page`. Nothing may cover the buttons
    /// of Combat and Turret; what is still low shows once the device leaves them.
    pub fn critical_on(&self, page: Context) -> &[Critical] {
        match page {
            Context::Combat | Context::Missiles | Context::Turret => &[],
            _ => &self.critical,
        }
    }
}

impl TakeoverTracker {
    /// Feeds one moment, after `resolver` has seen it. `wall_ms` is `now` as Unix ms.
    pub fn update(
        &mut self,
        input: &ResolverInput,
        frame: Option<&Frame>,
        resolver: &ModeResolver,
        derived: &Derived,
        now: Instant,
        wall_ms: i64,
    ) -> Takeover {
        let vehicle = input.snapshot.vehicle.as_ref();
        if let Some(name) = vehicle.and_then(|v| v.name.as_ref())
            && self.ship.as_ref() != Some(name)
        {
            self.ship = Some(name.clone());
            self.h2 = Level::default();
            self.qt = Level::default();
            self.lamps = None;
        }

        let read = |id| frame.and_then(|f| number(f, id));
        let back = safe_return();
        let mut oxygen_levels = vec![back];
        oxygen_levels.extend(OXYGEN_LEVELS.iter().filter(|l| **l < back));
        self.oxygen
            .update(read("oxygen"), &oxygen_levels, now, wall_ms);
        self.h2.update(read("h2_fuel"), &FUEL_LEVELS, now, wall_ms);
        self.qt.update(read("qt_fuel"), &FUEL_LEVELS, now, wall_ms);

        // Offline, the menus and Downed have their own message.
        if input.connection == Connection::NotConnected
            || input.downed
            || resolver.current().is_urgent()
        {
            self.missile = None;
            return Takeover::default();
        }
        let seated = input.snapshot.locomotion == Some(Locomotion::Seated);
        let missile = self.missile(vehicle.filter(|_| seated), now, wall_ms);

        // No full screen on any device in a fight; what is still low afterwards shows then.
        let critical = if missile.is_some() || resolver.is_fighting() {
            Vec::new()
        } else {
            self.critical(vehicle, derived)
        };
        Takeover { missile, critical }
    }

    fn missile(
        &mut self,
        vehicle: Option<&VehicleSnapshot>,
        now: Instant,
        wall_ms: i64,
    ) -> Option<i64> {
        let Some(vehicle) = vehicle else {
            self.lamps = None;
            self.missile = None;
            return None;
        };
        let lamps = self
            .lamps
            .get_or_insert_with(|| LampWatch::new(vehicle, now));
        if lamps.settled(vehicle, now) && vehicle.missile_warning {
            let at = self.missile.map_or(wall_ms, |m| m.at);
            self.missile = Some(Missile { at, lamp_seen: now });
        }
        self.missile
            .take_if(|m| now.duration_since(m.lamp_seen) >= LAMP_OUT);
        self.missile.map(|m| m.at)
    }

    fn critical(&self, vehicle: Option<&VehicleSnapshot>, derived: &Derived) -> Vec<Critical> {
        let text = |id: &str| derived.get(id).map(|v| v.text.clone());
        let low = |level: &Level, id: &str, notes: Vec<Option<String>>| {
            level.open().map(|(value, at)| Critical {
                id: id.into(),
                at,
                text: format!("{value:.0}"),
                notes: notes.into_iter().flatten().collect(),
            })
        };
        // On the ground there is no hurry about fuel: the banner is enough.
        let flying = vehicle.is_some_and(|v| !v.is_landed);
        let traveling = vehicle.is_some_and(|v| v.quantum == Some(QuantumState::Traveling));

        let oxygen = low(
            &self.oxygen,
            "oxygen",
            vec![
                Some("TURN BACK".into()),
                text("o2_left").map(|left| format!("{left} left")),
            ],
        );
        let h2 = low(
            &self.h2,
            "h2_fuel",
            vec![
                text("time_to_empty").map(|left| format!("EMPTY IN {left}")),
                derived
                    .get("range")
                    .map(|range| format!("{} {}", range.text, range.unit)),
            ],
        );
        let qt = low(
            &self.qt,
            "qt_fuel",
            vec![text("qt_jumps_left").map(|jumps| {
                let word = if jumps == "≈ 1" { "jump" } else { "jumps" };
                format!("{jumps} {word} left")
            })],
        );
        [
            oxygen,
            h2.filter(|_| flying),
            // Nothing to do about quantum fuel until the drive drops out.
            qt.filter(|_| flying && !traveling),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// One value and the levels it warns at, each once until the value has recovered.
#[derive(Debug, Clone, Default)]
struct Level {
    value: Option<f64>,
    /// The value has been above zero. A vehicle without a quantum drive reads 0 all the time.
    seen: bool,
    /// The lowest level that has warned and hasn't been left again.
    warned: Option<Warned>,
    /// Since when the value has been under a level that hasn't warned yet.
    low_since: Option<Instant>,
}

#[derive(Debug, Clone, Copy)]
struct Warned {
    level: f64,
    /// When it warned, as Unix ms.
    at: i64,
    /// The value is still about there.
    open: bool,
}

impl Level {
    fn update(&mut self, value: Option<f64>, levels: &[f64], now: Instant, wall_ms: i64) {
        self.value = value;
        let Some(value) = value else {
            self.low_since = None;
            return;
        };
        self.seen |= value > 0.0;

        // Risen well above the level that warned: it, and every level under it, can warn again.
        self.warned = self.warned.and_then(|w| {
            let level = lowest(levels, |l| l >= w.level && value < l + REARM)?;
            let slack = if w.open { SLACK } else { 0.0 };
            let open = value <= level + slack;
            Some(Warned { level, open, ..w })
        });

        let new = lowest(levels, |l| value <= l)
            .filter(|l| self.seen && self.warned.is_none_or(|w| *l < w.level));
        let Some(level) = new else {
            self.low_since = None;
            return;
        };
        let since = *self.low_since.get_or_insert(now);
        if now.duration_since(since) >= CONFIRM {
            self.low_since = None;
            self.warned = Some(Warned {
                level,
                at: wall_ms,
                open: true,
            });
        }
    }

    /// The value and when it warned, while that warning still holds.
    fn open(&self) -> Option<(f64, i64)> {
        let warned = self.warned.filter(|w| w.open)?;
        Some((self.value?, warned.at))
    }
}

fn lowest(levels: &[f64], fits: impl Fn(f64) -> bool) -> Option<f64> {
    levels
        .iter()
        .copied()
        .filter(|l| fits(*l))
        .min_by(f64::total_cmp)
}

#[cfg(test)]
mod tests;
