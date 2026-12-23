//! Values DoreenOS works out itself from the live frames, because the game never sends them:
//! fuel burn and range, quantum jumps, and (later steps) session stats, logs and estimates.
//!
//! [`Deriver`] is fed every frame the session sees and keeps short histories. [`Deriver::values`]
//! turns them into formatted text keyed by the `derived` ids the layouts use. Pure: the caller
//! passes the time in, so tests run on a fake clock.

use crate::builder::{number, percent, word};
use crate::journal::{
    Flight, Journal, JumpRecord, Landing, LastShip, LogEntry, LogKind, SESSION_GAP_MS, better,
    grade,
};
use crate::snapshot::{QuantumState, Snapshot};
use crate::view::{Contract, Severity, Summary};
use sc_field_catalog::NO_DATA as NO;
use sc_telemetry_proto::v1::TelemetryStreamResponse as Frame;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// How far back fuel burn and speed are averaged.
const FUEL_WINDOW: Duration = Duration::from_secs(60);
/// A burn rate shows only once this much history backs it.
const FUEL_STEADY: Duration = Duration::from_secs(15);
/// How far back quantum speed is averaged.
const QT_WINDOW: Duration = Duration::from_secs(4);
/// Below this H2 burn (% per minute) the ship counts as not burning.
const MIN_BURN: f64 = 0.01;

/// One derived value, already formatted for the device.
#[derive(Debug, Clone, PartialEq)]
pub struct DerivedValue {
    /// The value without its unit, such as "0.9" or "≈ 800".
    pub text: String,
    /// The unit, such as "%/min". Empty when the text carries its own.
    pub unit: String,
    /// How it should look.
    pub severity: Severity,
    /// For clock values: the moment as Unix ms, which the device shows in its own time zone.
    pub at_unix_ms: Option<i64>,
    /// For running timers (EVA, downed): when it started, as Unix ms; the device counts on.
    pub since_unix_ms: Option<i64>,
}

impl DerivedValue {
    fn new(text: impl Into<String>, unit: &str) -> DerivedValue {
        DerivedValue {
            text: text.into(),
            unit: unit.into(),
            severity: Severity::Normal,
            at_unix_ms: None,
            since_unix_ms: None,
        }
    }
}

/// The derived values for one moment, keyed by layout id, and this session's log.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Derived {
    values: HashMap<&'static str, DerivedValue>,
    /// This session's log, oldest first.
    pub log: Vec<LogEntry>,
}

impl Derived {
    /// The value for a layout's `derived` id, or `None` when DoreenOS can't tell yet.
    pub fn get(&self, id: &str) -> Option<&DerivedValue> {
        self.values.get(id)
    }

    fn set(&mut self, id: &'static str, value: DerivedValue) {
        self.values.insert(id, value);
    }
}

/// A finished quantum jump.
#[derive(Debug, Clone, PartialEq)]
pub struct Jump {
    /// Where the player was when the drive started aligning.
    pub from: String,
    /// The destination the drive was set to.
    pub to: String,
    /// Length of the jump in m (the longest remaining distance seen).
    pub distance_m: f64,
    /// Time spent travelling.
    pub duration: Duration,
    /// Quantum fuel used, in percentage points.
    pub qt_used: f64,
    /// When travel started, as Unix ms.
    pub started_unix_ms: i64,
}

/// A jump under way, from aligning until the drive leaves travel.
#[derive(Debug, Clone)]
struct OpenJump {
    from: String,
    to: String,
    qt_at_start: Option<f64>,
    longest_m: f64,
    travel_start: Option<(Instant, i64)>,
}

/// Samples of one number over time, oldest first.
#[derive(Debug, Clone, Default)]
struct Window {
    samples: VecDeque<(Instant, f64)>,
}

impl Window {
    fn push(&mut self, at: Instant, value: f64, keep: Duration) {
        self.samples.push_back((at, value));
        while self
            .samples
            .front()
            .is_some_and(|(t, _)| at.duration_since(*t) > keep)
        {
            self.samples.pop_front();
        }
    }

    fn clear(&mut self) {
        self.samples.clear();
    }

    fn span(&self) -> Duration {
        match (self.samples.front(), self.samples.back()) {
            (Some((a, _)), Some((b, _))) => b.duration_since(*a),
            _ => Duration::ZERO,
        }
    }

    /// Change per second from the oldest to the newest sample, once `steady` long.
    fn rate(&self, steady: Duration) -> Option<f64> {
        let ((a, va), (b, vb)) = (self.samples.front()?, self.samples.back()?);
        let secs = b.duration_since(*a).as_secs_f64();
        (self.span() >= steady && secs > 0.0).then(|| (vb - va) / secs)
    }

    fn mean(&self) -> Option<f64> {
        #[allow(clippy::cast_precision_loss)]
        let n = self.samples.len() as f64;
        (n > 0.0).then(|| self.samples.iter().map(|(_, v)| v).sum::<f64>() / n)
    }
}

/// Keeps the history behind the derived values, and the session journal.
#[derive(Debug, Clone, Default)]
pub struct Deriver {
    h2: Window,
    speed: Window,
    qt_dist: Window,
    /// Vertical speed and G over the last second, for the touchdown grade.
    vsi: Window,
    g: Window,
    ship: Option<String>,
    qt_state: Option<QuantumState>,
    open_jump: Option<OpenJump>,
    jumps: Vec<Jump>,
    last: Option<Sample>,
    /// The previous update's time, landed state and frame, to spot changes.
    prev_at: Option<Instant>,
    /// Settled ground state, and a touch or lift-off that hasn't lasted long enough yet.
    ground: Option<bool>,
    contact: Option<Contact>,
    lift: Option<Lift>,
    prev_frame: Option<Frame>,
    flight_start: Option<FlightStart>,
    contract: Option<String>,
    seen_contract: bool,
    downed: bool,
    journal: Journal,
    changed: bool,
    /// Landed page phase: "shutdown" after a touchdown, "preflight" after boarding or once the
    /// engines start again after a shutdown. None until one of those is seen.
    landed_phase: Option<&'static str>,
    engines_were_off: bool,
    /// Vitals over the last 20 min (a sample every 5 s), suit oxygen over the last minute.
    vitals: HashMap<&'static str, Window>,
    oxygen: Window,
    /// When the player went down, and when the EVA started (Unix ms), and its radiation dose.
    downed_since: Option<i64>,
    eva_since: Option<i64>,
    rad_dose: f64,
}

/// How long the ship must stay down for a touch to count as a landing (bounces in between
/// are the same landing).
/// Vitals the notes follow, how often they are sampled and over how long.
const VITALS: [&str; 5] = ["health", "heart_rate", "hunger", "thirst", "body_temp"];
const VITALS_STEP: Duration = Duration::from_secs(5);
const VITALS_WINDOW: Duration = Duration::from_secs(20 * 60);

/// "1 h 50" or "40 min".
/// The EVA safe-return point in % of suit oxygen (Settings › Procedures), 40 unless changed.
static SAFE_RETURN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(40);

/// The EVA safe-return point, in % of suit oxygen.
pub fn safe_return() -> f64 {
    f64::from(SAFE_RETURN.load(std::sync::atomic::Ordering::Relaxed))
}

/// Sets the EVA safe-return point (clamped to 10–90 %). Notes and the EVA procedure follow it.
pub fn set_safe_return(percent: u32) {
    SAFE_RETURN.store(percent.clamp(10, 90), std::sync::atomic::Ordering::Relaxed);
}

/// The touchdown sink is the mean vertical speed over this span before contact.
const TOUCH_SPAN: Duration = Duration::from_millis(500);

/// How many events a summary carries (the Offline timeline shows up to 8).
const SUMMARY_LOG: usize = 8;

fn hm_words(mins: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let m = mins.round().max(0.0) as u64;
    if m >= 60 {
        format!("{} h {:02}", m / 60, m % 60)
    } else {
        format!("{m} min")
    }
}

const SETTLE: Duration = Duration::from_secs(2);
/// How long the ship must stay up for a lift-off to count (a hop on the pad doesn't).
const LIFT_OFF: Duration = Duration::from_secs(3);

/// A touchdown that hasn't settled yet.
#[derive(Debug, Clone)]
struct Contact {
    at: Instant,
    wall_ms: i64,
    /// The vertical speed and G of its first touch.
    vsi: f64,
    g: f64,
    place: String,
    down_since: Option<Instant>,
    up_since: Option<Instant>,
}

/// A lift-off that hasn't lasted yet.
#[derive(Debug, Clone)]
struct Lift {
    start: FlightStart,
    law: String,
}

/// Totals at take-off, so a landing can tell what the flight used.
#[derive(Debug, Clone)]
struct FlightStart {
    at: Instant,
    wall_ms: i64,
    ship: String,
    place: String,
    distance_m: f64,
    jumps: u32,
    h2: Option<f64>,
    qt: Option<f64>,
    uec: Option<i64>,
}

/// What the newest frame said, for [`Deriver::values`].
#[derive(Debug, Clone, Default)]
struct Sample {
    h2: Option<f64>,
    qt: Option<f64>,
    qt_dist: Option<f64>,
    qt_eta: Option<f64>,
    radar_alt: Option<f64>,
    landed: Option<bool>,
    engines_on: bool,
    wall_ms: i64,
}

impl Deriver {
    /// Feeds one frame (or none while the game is away) seen at `now`, `wall_ms` Unix ms.
    pub fn update(
        &mut self,
        frame: Option<&Frame>,
        snapshot: &Snapshot,
        now: Instant,
        wall_ms: i64,
    ) {
        if self.journal.end_stale(wall_ms) {
            // The old session is done: a flight or jump under way must not run on into the
            // next one, whose totals start at zero.
            self.ground = None;
            self.contact = None;
            self.lift = None;
            self.flight_start = None;
            self.open_jump = None;
            self.qt_state = None;
            self.changed = true;
        }
        let Some(frame) = frame else {
            self.last = None;
            self.prev_at = None;
            return;
        };
        // Seconds since the last frame, capped so a pause doesn't count as flying.
        let dt = self
            .prev_at
            .map_or(0.0, |p| now.duration_since(p).as_secs_f64().min(1.0));
        self.prev_at = Some(now);
        let ship = snapshot.vehicle.as_ref().and_then(|v| v.name.clone());
        if ship != self.ship {
            // A new ship (or none): its fuel history means nothing for this one.
            self.h2.clear();
            self.speed.clear();
            self.qt_dist.clear();
            self.ship = ship;
        }
        let h2 = number(frame, "h2_fuel");
        let qt = number(frame, "qt_fuel");
        let qt_dist = number(frame, "qt_dist");
        if let Some(h2) = h2 {
            self.h2.push(now, h2, FUEL_WINDOW);
        }
        if let Some(speed) = snapshot.vehicle.as_ref().and_then(|v| v.speed) {
            self.speed.push(now, f64::from(speed), FUEL_WINDOW);
        }
        if let Some(d) = qt_dist {
            self.qt_dist.push(now, d, QT_WINDOW);
        } else {
            self.qt_dist.clear();
        }
        let state = snapshot.vehicle.as_ref().and_then(|v| v.quantum);
        let jumps_before = self.jumps.len();
        self.track_jump(frame, state, qt, qt_dist, now, wall_ms);
        if let Some(v) = snapshot.vehicle.as_ref().and_then(|v| v.vertical_speed) {
            self.vsi.push(now, f64::from(v), Duration::from_secs(1));
        }
        if let Some(g) = number(frame, "g_current") {
            self.g.push(now, g, Duration::from_secs(1));
        }
        self.track_session(frame, snapshot, dt, now, wall_ms, h2, qt);
        self.track_vitals(frame, now, dt);
        if self.jumps.len() > jumps_before
            && let Some(j) = self.jumps.last().cloned()
        {
            let session = self.journal.session_at(wall_ms);
            session.stats.jumps += 1;
            session.jumps.push(JumpRecord {
                at: j.started_unix_ms,
                from: j.from.clone(),
                to: j.to.clone(),
                ship: self.ship.clone().unwrap_or_default(),
                distance_m: j.distance_m,
                duration_s: j.duration.as_secs_f64(),
                qt_used: j.qt_used,
            });
            let (d, du) = distance(j.distance_m);
            let route = if j.from.is_empty() {
                j.to.clone()
            } else {
                format!("{} → {}", j.from, j.to)
            };
            session.log.push(LogEntry {
                at: j.started_unix_ms,
                kind: LogKind::Jump,
                title: "Quantum jump".into(),
                detail: format!(
                    "{route} · {d} {du} · {} · QT -{:.0} %",
                    ms(j.duration.as_secs_f64()),
                    j.qt_used
                ),
            });
            self.changed = true;
        }
        self.prev_frame = Some(frame.clone());
        self.last = Some(Sample {
            h2,
            qt,
            qt_dist,
            qt_eta: number(frame, "qt_eta"),
            radar_alt: number(frame, "radar_alt"),
            landed: snapshot.vehicle.as_ref().map(|v| v.is_landed),
            engines_on: word(frame, "pwr_engines").eq_ignore_ascii_case("on"),
            wall_ms,
        });
    }

    fn track_jump(
        &mut self,
        frame: &Frame,
        state: Option<QuantumState>,
        qt: Option<f64>,
        dist: Option<f64>,
        now: Instant,
        wall_ms: i64,
    ) {
        let before = self.qt_state;
        self.qt_state = state;
        let place = |id: &str| {
            let w = word(frame, id);
            if w.trim_matches(['-', '—', ' ']).is_empty() {
                String::new()
            } else {
                w
            }
        };
        match state {
            Some(QuantumState::Aligning) if before != Some(QuantumState::Aligning) => {
                self.open_jump = Some(OpenJump {
                    from: place("location"),
                    to: place("qt_dest"),
                    qt_at_start: qt,
                    longest_m: 0.0,
                    travel_start: None,
                });
            }
            Some(QuantumState::Traveling) => {
                let jump = self.open_jump.get_or_insert_with(|| OpenJump {
                    from: String::new(),
                    to: place("qt_dest"),
                    qt_at_start: qt,
                    longest_m: 0.0,
                    travel_start: None,
                });
                jump.travel_start.get_or_insert((now, wall_ms));
                if jump.to.is_empty() {
                    jump.to = place("qt_dest");
                }
                if let Some(d) = dist {
                    jump.longest_m = jump.longest_m.max(d);
                }
            }
            _ => {
                if before == Some(QuantumState::Traveling)
                    && let Some(open) = self.open_jump.take()
                    && let Some((start, start_ms)) = open.travel_start
                {
                    self.jumps.push(Jump {
                        from: open.from,
                        to: open.to,
                        distance_m: open.longest_m,
                        duration: now.duration_since(start),
                        qt_used: match (open.qt_at_start, qt) {
                            (Some(a), Some(b)) => (a - b).max(0.0),
                            _ => 0.0,
                        },
                        started_unix_ms: start_ms,
                    });
                } else if state != Some(QuantumState::Aligning) {
                    // Aligning was cancelled.
                    self.open_jump = None;
                }
            }
        }
    }

    /// Session totals, take-off and landing, boarding and leaving a ship.
    #[allow(clippy::too_many_arguments)]
    fn track_session(
        &mut self,
        frame: &Frame,
        snapshot: &Snapshot,
        dt: f64,
        now: Instant,
        wall_ms: i64,
        h2: Option<f64>,
        qt: Option<f64>,
    ) {
        let place = place_of(frame);
        let vehicle = snapshot.vehicle.as_ref();
        let landed = vehicle.map(|v| v.is_landed);
        let speed = vehicle.and_then(|v| v.speed).map(f64::from);
        let scm = word(frame, "master_mode") == "SCM";
        #[allow(clippy::cast_possible_truncation)]
        let uec = number(frame, "uec").map(|u| u.round() as i64);
        let prev_ship = self
            .prev_frame
            .as_ref()
            .and_then(|f| Snapshot::from_frame(f).vehicle.and_then(|v| v.name));
        let ship = vehicle.and_then(|v| v.name.clone());
        let had_ship = prev_ship.is_some();

        let session = self.journal.session_at(wall_ms);
        if snapshot.has_actor {
            session.stats.play_s += dt;
        }
        // A zero balance is what the game sends before the wallet loads.
        if let Some(u) = uec.filter(|u| *u != 0) {
            session.stats.uec_start.get_or_insert(u);
            session.stats.uec_now = Some(u);
        }
        if landed == Some(false) {
            session.stats.flight_s += dt;
            if scm {
                session.stats.scm_s += dt;
            }
            if let Some(v) = speed {
                session.stats.distance_m += v * dt;
                session.stats.top_speed = session.stats.top_speed.max(v);
            }
            if let Some(g) = number(frame, "g_current") {
                session.stats.peak_g = session.stats.peak_g.max(g.abs());
            }
        }
        let stats = session.stats.clone();
        let mut entries = Vec::new();

        // Boarding and leaving a ship.
        if let Some(name) = ship
            .as_ref()
            .filter(|_| prev_ship.is_none() && self.prev_frame.is_some())
        {
            entries.push(LogEntry {
                at: wall_ms,
                kind: LogKind::Boarded,
                title: format!("Boarded {name}"),
                detail: place.clone(),
            });
        }
        if ship.is_none()
            && let (Some(name), Some(prev)) = (prev_ship, self.prev_frame.as_ref())
        {
            let landed_then = Snapshot::from_frame(prev)
                .vehicle
                .is_some_and(|v| v.is_landed);
            self.journal.last_ship = Some(LastShip {
                left_at: wall_ms,
                name: name.clone(),
                maker: word(prev, "veh_manufacturer"),
                place: place_of(prev),
                parked: if landed_then { "LANDED" } else { "IN FLIGHT" }.into(),
                doors: word(prev, "doors_open"),
                locks: word(prev, "doors_lock"),
                h2: number(prev, "h2_fuel"),
                qt: number(prev, "qt_fuel"),
            });
            entries.push(LogEntry {
                at: wall_ms,
                kind: LogKind::LeftShip,
                title: format!("Left {name}"),
                detail: place.clone(),
            });
        }

        // Landed phase.
        let engines_on = word(frame, "pwr_engines").eq_ignore_ascii_case("on");
        if ship.is_some() && !had_ship && self.prev_frame.is_some() {
            self.landed_phase = Some("preflight");
        }
        if ship.is_none() {
            self.landed_phase = None;
        }
        if self.landed_phase == Some("shutdown") {
            if !engines_on {
                self.engines_were_off = true;
            } else if self.engines_were_off {
                self.landed_phase = Some("preflight");
            }
        }

        // Take-off and touchdown. A touch counts as a landing once the ship has stayed down
        // SETTLE; bounces in between are the same landing, graded by its FIRST contact (by
        // design). A lift-off counts once the ship has stayed up LIFT_OFF, so a hop on the pad
        // isn't a flight.
        let touch = |d: &Deriver| {
            // The sink over the half second before the contact frame (that frame already reads
            // about zero), as the VSI showed it, not a one-frame spike.
            let before = &d.vsi.samples.as_slices();
            let all: Vec<(Instant, f64)> = before.0.iter().chain(before.1).copied().collect();
            let prior = all.len().saturating_sub(1);
            let last = prior.checked_sub(1).map(|i| all[i].0);
            let recent: Vec<f64> = all[..prior]
                .iter()
                .filter(|(t, _)| last.is_some_and(|l| l.duration_since(*t) <= TOUCH_SPAN))
                .map(|(_, v)| *v)
                .collect();
            #[allow(clippy::cast_precision_loss)]
            let vsi = if recent.is_empty() {
                0.0
            } else {
                (recent.iter().sum::<f64>() / recent.len() as f64).min(0.0)
            };
            let g =
                d.g.samples
                    .iter()
                    .map(|(_, v)| v.abs())
                    .fold(0.0_f64, f64::max);
            (vsi, g)
        };
        match (self.ground, landed) {
            // Out of the ship: whatever comes next starts fresh.
            (_, None) => {
                self.ground = None;
                self.contact = None;
                self.lift = None;
            }
            (None, Some(l)) => self.ground = Some(l),
            (Some(true), Some(true)) => self.lift = None,
            (Some(true), Some(false)) => {
                if self.lift.is_none() {
                    // Fuel as it was on the ground, the frame before lift-off.
                    let before = |id| self.prev_frame.as_ref().and_then(|f| number(f, id));
                    self.lift = Some(Lift {
                        start: FlightStart {
                            at: now,
                            wall_ms,
                            ship: ship.clone().unwrap_or_default(),
                            place: place.clone(),
                            distance_m: stats.distance_m,
                            jumps: stats.jumps,
                            h2: before("h2_fuel").or(h2),
                            qt: before("qt_fuel").or(qt),
                            uec: stats.uec_now,
                        },
                        law: word(frame, "jurisdiction"),
                    });
                }
                if let Some(lift) = self
                    .lift
                    .take_if(|l| now.duration_since(l.start.at) >= LIFT_OFF)
                {
                    self.ground = Some(false);
                    entries.push(LogEntry {
                        at: lift.start.wall_ms,
                        kind: LogKind::Departed,
                        title: format!("Departed {}", lift.start.place),
                        detail: lift.law,
                    });
                    self.flight_start = Some(lift.start);
                }
            }
            (Some(false), Some(false)) => {
                if let Some(c) = &mut self.contact {
                    c.down_since = None;
                    let up = *c.up_since.get_or_insert(now);
                    if now.duration_since(up) >= LIFT_OFF {
                        self.contact = None; // a touch-and-go, not a landing
                    }
                }
            }
            (Some(false), Some(true)) => {
                let (vsi, g) = touch(self);
                // The first touch sets the grade; a bounce only restarts the settle clock.
                let c = self.contact.get_or_insert_with(|| Contact {
                    at: now,
                    wall_ms,
                    vsi,
                    g,
                    place: place.clone(),
                    down_since: None,
                    up_since: None,
                });
                if c.down_since.is_none() {
                    c.down_since = Some(now);
                    c.up_since = None;
                }
                if let Some(c) = self.contact.take_if(|c| {
                    c.down_since
                        .is_some_and(|d| now.duration_since(d) >= SETTLE)
                }) {
                    self.ground = Some(true);
                    let (vsi, g) = (c.vsi, c.g);
                    let grade = grade(vsi);
                    let ship = ship.unwrap_or_default();
                    // The G the game reported at contact, when it sent any.
                    let felt_g = (g > 0.05).then_some(g);
                    let mut flight = Flight {
                        ship: ship.clone(),
                        to: c.place.clone(),
                        grade: grade.into(),
                        touchdown_vsi: vsi,
                        touchdown_g: g,
                        ..Flight::default()
                    };
                    // A take-off in another ship isn't the start of this flight.
                    let start = self.flight_start.take().filter(|s| s.ship == ship);
                    let whole = start.is_some();
                    if let Some(start) = start {
                        flight.at = start.wall_ms;
                        flight.from = start.place;
                        flight.duration_s = c.at.duration_since(start.at).as_secs_f64();
                        flight.distance_m = stats.distance_m - start.distance_m;
                        flight.jumps = stats.jumps - start.jumps;
                        flight.h2_used = start.h2.zip(h2).map(|(a, b)| (a - b).max(0.0));
                        flight.qt_used = start.qt.zip(qt).map(|(a, b)| (a - b).max(0.0));
                        flight.uec = start.uec.zip(stats.uec_now).map(|(a, b)| b - a);
                    }
                    self.landed_phase = Some("shutdown");
                    self.engines_were_off = false;
                    let session = self.journal.session_at(wall_ms);
                    session.stats.flights += 1;
                    if better(grade, &session.stats.best_landing) {
                        session.stats.best_landing = grade.into();
                    }
                    session.landings.push(Landing {
                        at: c.wall_ms,
                        place: c.place.clone(),
                        ship,
                        grade: grade.into(),
                        vsi,
                        g: felt_g,
                    });
                    if whole {
                        session.flights.push(flight.clone());
                    }
                    session.last_flight = Some(flight);
                    entries.push(LogEntry {
                        at: c.wall_ms,
                        kind: LogKind::Landed,
                        title: format!("Landed {}", c.place),
                        detail: match felt_g {
                            Some(g) => format!("{grade} · {vsi:.1} m/s · {g:.1} G"),
                            None => format!("{grade} · {vsi:.1} m/s"),
                        },
                    });
                }
            }
        }
        if !entries.is_empty() {
            self.journal.session_at(wall_ms).log.extend(entries);
            self.changed = true;
        }
    }

    /// Notes the tracked contract; a new one goes in the log (not the one already tracked when
    /// DoreenOS starts).
    pub fn note_contract(&mut self, contract: Option<&Contract>, wall_ms: i64) {
        let title = contract.map(|c| c.title.clone());
        if title == self.contract {
            return;
        }
        let first = self.contract.is_none() && !self.seen_contract;
        self.seen_contract = true;
        self.contract.clone_from(&title);
        if let (Some(c), false) = (contract, first) {
            let mut detail = vec![];
            if !c.giver.is_empty() {
                detail.push(c.giver.clone());
            }
            if c.total > 0 {
                detail.push(format!("{} objectives", c.total));
            }
            self.journal.session_at(wall_ms).log.push(LogEntry {
                at: wall_ms,
                kind: LogKind::Contract,
                title: c.title.clone(),
                detail: detail.join(" · "),
            });
            self.changed = true;
        }
    }

    /// Notes whether the player is on EVA (the page the PC picks), for the EVA clock and dose.
    pub fn note_eva(&mut self, eva: bool, wall_ms: i64) {
        match (eva, self.eva_since) {
            (true, None) => {
                self.eva_since = Some(wall_ms);
                self.rad_dose = 0.0;
            }
            (false, Some(_)) => self.eva_since = None,
            _ => {}
        }
    }

    /// Notes whether the player is downed; going down and coming back go in the log.
    pub fn note_downed(&mut self, downed: bool, place: &str, wall_ms: i64) {
        if downed == self.downed {
            return;
        }
        self.downed = downed;
        self.downed_since = downed.then_some(wall_ms);
        self.journal.session_at(wall_ms).log.push(LogEntry {
            at: wall_ms,
            kind: if downed {
                LogKind::Downed
            } else {
                LogKind::Revived
            },
            title: if downed {
                "Incapacitated"
            } else {
                "Back on your feet"
            }
            .into(),
            detail: place.into(),
        });
        self.changed = true;
    }

    /// The journal, for saving.
    pub fn journal(&self) -> &Journal {
        &self.journal
    }

    /// Starts from a saved journal (at program start).
    pub fn restore(&mut self, journal: Journal) {
        self.journal = journal;
    }

    /// Starts or stops the volatile cargo timer. Starting one that runs changes nothing, so a
    /// second tap (or a second device) can't reset it.
    pub fn run_volatile_timer(&mut self, run: bool, now_ms: i64) {
        let since = run.then(|| self.journal.volatile_since.unwrap_or(now_ms));
        self.changed |= since != self.journal.volatile_since;
        self.journal.volatile_since = since;
    }

    /// Whether the journal gained something worth saving since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// The jumps finished this session, oldest first.
    pub fn jumps(&self) -> &[Jump] {
        &self.jumps
    }

    /// The derived values as they stand.
    pub fn values(&self) -> Derived {
        let mut out = Derived::default();
        self.journal_values(&mut out);
        self.body(&mut out);
        let Some(last) = &self.last else { return out };
        // Landed procedure: from what happened, else engine power (on = shutdown).
        let phase = self.landed_phase.unwrap_or(if last.engines_on {
            "shutdown"
        } else {
            "preflight"
        });
        out.set("phase", DerivedValue::new(phase, ""));
        self.fuel(last, &mut out);
        self.quantum(last, &mut out);
        self.approach(last, &mut out);
        out
    }

    fn track_vitals(&mut self, frame: &Frame, now: Instant, dt: f64) {
        for id in VITALS {
            // Hunger and thirst as a share of full; temperature and pulse as they read.
            let v = if matches!(id, "body_temp" | "heart_rate") {
                number(frame, id)
            } else {
                percent(frame, id)
            };
            let Some(v) = v else {
                continue;
            };
            let w = self.vitals.entry(id).or_default();
            if w.samples
                .back()
                .is_none_or(|(t, _)| now.duration_since(*t) >= VITALS_STEP)
            {
                w.push(now, v, VITALS_WINDOW);
            }
        }
        if let Some(o2) = number(frame, "oxygen") {
            if self
                .oxygen
                .samples
                .back()
                .is_none_or(|(t, _)| now.duration_since(*t) >= Duration::from_secs(1))
            {
                self.oxygen.push(now, o2, Duration::from_secs(60));
            }
        } else {
            self.oxygen.clear();
        }
        if self.eva_since.is_some()
            && let Some(rad) = number(frame, "ambient_radiation")
        {
            // Dose as the rate times minutes outside.
            self.rad_dose += rad.max(0.0) * dt / 60.0;
        }
    }

    /// Notes under the vitals bars, oxygen left, the EVA and downed clocks and the dose.
    fn body(&self, out: &mut Derived) {
        let rate = |id: &str| {
            self.vitals
                .get(id)
                .filter(|w| w.span() >= Duration::from_secs(120))
                .and_then(|w| w.rate(Duration::from_secs(120)))
                .map(|per_s| per_s * 60.0)
        };
        let now_of = |id: &str| {
            self.vitals
                .get(id)
                .and_then(|w| w.samples.back())
                .map(|(_, v)| *v)
        };
        let trend = |id: &'static str, note: &'static str, out: &mut Derived| {
            let Some(r) = rate(id) else { return };
            let (word, sev) = if r < -0.05 {
                ("falling", Severity::Warning)
            } else if r > 0.05 {
                ("rising", Severity::Normal)
            } else {
                ("stable", Severity::Normal)
            };
            let mut v = DerivedValue::new(word, "");
            v.severity = sev;
            out.set(note, v);
        };
        trend("health", "note_health", out);
        trend("heart_rate", "note_heart_rate", out);
        // Hunger and thirst: time until empty at the recent rate.
        for (id, note, verb) in [
            ("hunger", "note_hunger", "EAT"),
            ("thirst", "note_thirst", "DRINK"),
        ] {
            let (Some(r), Some(v)) = (rate(id), now_of(id)) else {
                continue;
            };
            let mut d = if r < -0.01 {
                let mins = v / -r;
                let mut d = DerivedValue::new(format!("{verb} ~{}", hm_words(mins)), "");
                if mins < 60.0 {
                    d.severity = Severity::Warning;
                }
                d
            } else {
                DerivedValue::new("stable", "")
            };
            if d.text == "stable" {
                d.severity = Severity::Normal;
            }
            out.set(note, d);
        }
        if let Some(t) = now_of("body_temp") {
            let mut v = DerivedValue::new(
                if t < 35.5 {
                    "cold"
                } else if t > 37.8 {
                    "hot"
                } else {
                    "normal"
                },
                "",
            );
            if !(35.5..=37.8).contains(&t) {
                v.severity = Severity::Warning;
            }
            out.set("note_body_temp", v);
        }
        // Suit oxygen: minutes left at the last minute's rate, and the safe-return point.
        if let Some((_, o2)) = self.oxygen.samples.back() {
            let rate = self.oxygen.rate(Duration::from_secs(20));
            if let Some(per_s) = rate.filter(|r| *r < -0.001) {
                let mins = o2 / (-per_s * 60.0);
                out.set(
                    "o2_left",
                    DerivedValue::new(format!("~{}", hm_words(mins)), ""),
                );
            }
            let back = safe_return();
            let mut note = if *o2 <= back {
                DerivedValue::new("TURN BACK", "")
            } else {
                DerivedValue::new(format!("RETURN AT {back:.0} %"), "")
            };
            note.severity = if *o2 <= back {
                Severity::Danger
            } else {
                Severity::Warning
            };
            out.set("note_oxygen", note);
        }
        // Clocks: the device counts on from the start time.
        if let Some(at) = self.downed_since {
            let mut v = DerivedValue::new("", "");
            v.since_unix_ms = Some(at);
            out.set("downed_for", v);
        }
        if let Some(at) = self.eva_since {
            let mut v = DerivedValue::new("", "");
            v.since_unix_ms = Some(at);
            out.set("eva_time", v);
            out.set(
                "rad_dose",
                DerivedValue::new(format!("{:.1}", self.rad_dose), ""),
            );
        }
        // The crew page names the jump's start too.
        if let Some(from) = out.get("jump_from").cloned() {
            out.set("qt_from", from);
        }
    }

    /// Time to touchdown and the grade the player would get touching down now.
    fn approach(&self, last: &Sample, out: &mut Derived) {
        if last.landed != Some(false) {
            return;
        }
        let Some(vsi) = self.vsi.mean() else { return };
        let g = grade(vsi);
        let mut v = DerivedValue::new(g, "");
        v.severity = match g {
            "SMOOTH" => Severity::Good,
            "ROUGH" => Severity::Warning,
            _ => Severity::Danger,
        };
        out.set("predicted_grade", v);
        if let Some(alt) = last.radar_alt.filter(|a| *a >= 0.0)
            && vsi < -0.2
        {
            out.set("time_to_touchdown", DerivedValue::new(ms(alt / -vsi), ""));
        }
    }

    /// The session in short for Offline and Not in game: the current one, else the last one.
    pub fn summary(&self, now_ms: i64) -> Option<Summary> {
        let j = &self.journal;
        let s = j.current.as_ref().or(j.previous.as_ref())?;
        let st = &s.stats;
        let (distance, unit) = distance(st.distance_m);
        let (uec, uec_severity) = match (st.uec_start, st.uec_now) {
            #[allow(clippy::cast_precision_loss)]
            (Some(a), Some(b)) => (
                signed((b - a) as f64),
                match b - a {
                    d if d > 0 => Severity::Good,
                    d if d < 0 => Severity::Danger,
                    _ => Severity::Normal,
                },
            ),
            _ => (String::new(), Severity::Normal),
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let mins = (st.play_s.max(0.0) / 60.0) as u64;
        Some(Summary {
            started: s.started,
            ended: s.last_seen / 60_000 * 60_000,
            live: now_ms - s.last_seen <= SESSION_GAP_MS,
            play: format!("{}:{:02}", mins / 60, mins % 60),
            flights: st.flights,
            jumps: st.jumps,
            distance,
            distance_unit: unit.into(),
            uec,
            uec_severity,
            best_landing: st.best_landing.clone(),
            first_ship: s
                .log
                .iter()
                .find(|e| e.kind == LogKind::Boarded)
                .map(|e| e.title.trim_start_matches("Boarded ").to_string())
                .unwrap_or_default(),
            log: s.log.iter().rev().take(SUMMARY_LOG).cloned().collect(),
        })
    }

    fn journal_values(&self, out: &mut Derived) {
        let n = |text: String, unit: &str| DerivedValue::new(text, unit);
        if let Some(s) = &self.journal.current {
            let st = &s.stats;
            out.log.clone_from(&s.log);
            out.set("session_time", n(hms(st.flight_s), ""));
            out.set("session_play_time", n(hms(st.play_s), ""));
            out.set("session_scm_time", n(hms(st.scm_s), ""));
            let (d, du) = distance(st.distance_m);
            out.set("session_distance", n(format!("≈ {d}"), du));
            out.set(
                "session_top_speed",
                n(format!("{:.0}", st.top_speed), "m/s"),
            );
            out.set("session_peak_g", n(format!("{:.1}", st.peak_g), "G"));
            out.set("session_jumps", n(st.jumps.to_string(), ""));
            out.set("session_flights", n(st.flights.to_string(), ""));
            if let (Some(a), Some(b)) = (st.uec_start, st.uec_now) {
                let delta = b - a;
                #[allow(clippy::cast_precision_loss)]
                let mut v = n(signed(delta as f64), "");
                v.severity = match delta {
                    d if d > 0 => Severity::Good,
                    d if d < 0 => Severity::Danger,
                    _ => Severity::Normal,
                };
                out.set("uec_session", v);
                if st.play_s >= 300.0 {
                    #[allow(clippy::cast_precision_loss)]
                    let rate = delta as f64 / (st.play_s / 3600.0);
                    out.set("session_rate", n(signed(rate), ""));
                }
            }
            if let Some(f) = &s.last_flight {
                if f.duration_s > 0.0 {
                    out.set("last_flight_time", n(hms(f.duration_s), ""));
                    let (d, du) = distance(f.distance_m);
                    out.set("last_flight_distance", n(format!("≈ {d}"), du));
                    out.set("last_flight_jumps", n(f.jumps.to_string(), ""));
                    if let Some(u) = f.uec {
                        let mut v = n(signed(u as f64), "");
                        v.severity = if u < 0 {
                            Severity::Danger
                        } else {
                            Severity::Good
                        };
                        out.set("last_flight_uec", v);
                    }
                    if let Some(h) = f.h2_used {
                        out.set("last_flight_h2", n(format!("{h:.0}"), "%"));
                    }
                    if let Some(q) = f.qt_used {
                        out.set("last_flight_qt", n(format!("{q:.0}"), "%"));
                    }
                }
                let mut g = n(format!("{} · {:.1} m/s", f.grade, f.touchdown_vsi), "");
                g.severity = match f.grade.as_str() {
                    "SMOOTH" => Severity::Good,
                    "ROUGH" => Severity::Warning,
                    _ => Severity::Danger,
                };
                out.set("touchdown_grade", g);
            }
        }
        if let Some(ship) = &self.journal.last_ship {
            let mut left = n(String::new(), "");
            left.at_unix_ms = Some(ship.left_at);
            out.set("last_ship_left", left);
            let word = |w: &str| {
                if w.is_empty() {
                    NO.to_string()
                } else {
                    w.to_string()
                }
            };
            out.set("last_ship", n(word(&ship.name), ""));
            out.set("last_ship_maker", n(word(&ship.maker), ""));
            out.set("last_ship_place", n(word(&ship.place), ""));
            out.set("last_ship_parked", n(word(&ship.parked), ""));
            let mut doors = n(word(&ship.doors), "");
            if ship.doors.eq_ignore_ascii_case("open") || ship.doors.eq_ignore_ascii_case("opened")
            {
                doors.severity = Severity::Warning;
            }
            out.set("last_ship_doors", doors);
            let mut locks = n(word(&ship.locks), "");
            if ship.locks.eq_ignore_ascii_case("unlocked") {
                locks.severity = Severity::Warning;
            }
            out.set("last_ship_locks", locks);
            if let Some(h) = ship.h2 {
                out.set("last_ship_h2", n(format!("{h:.0}"), "%"));
            }
            if let Some(q) = ship.qt {
                out.set("last_ship_qt", n(format!("{q:.0}"), "%"));
            }
        }
    }

    fn fuel(&self, last: &Sample, out: &mut Derived) {
        // Burn in % of the tank per minute; a rising tank (refuelling) has no burn.
        let Some(burn) = self.h2.rate(FUEL_STEADY).map(|r| -r * 60.0) else {
            return;
        };
        if burn < -MIN_BURN {
            return;
        }
        let burn = burn.max(0.0);
        out.set(
            "burn_rate",
            DerivedValue::new(format!("{burn:.1}"), "%/min"),
        );
        let (Some(h2), true) = (last.h2, burn >= MIN_BURN) else {
            return;
        };
        let secs = h2 / burn * 60.0;
        out.set("time_to_empty", DerivedValue::new(hms(secs), ""));
        if let Some(speed) = self.speed.mean().filter(|s| *s > 1.0) {
            let (text, unit) = distance(speed * secs);
            out.set("range", DerivedValue::new(format!("≈ {text}"), unit));
        }
    }

    fn quantum(&self, last: &Sample, out: &mut Derived) {
        let used: Vec<f64> = self
            .jumps
            .iter()
            .map(|j| j.qt_used)
            .filter(|u| *u > 0.0)
            .collect();
        #[allow(clippy::cast_precision_loss)]
        let per_jump = (!used.is_empty()).then(|| used.iter().sum::<f64>() / used.len() as f64);
        if let Some(per) = per_jump {
            out.set("qt_per_jump", DerivedValue::new(format!("≈ {per:.0}"), "%"));
            if let Some(qt) = last.qt {
                // A hair of slack, so 50 % at 10 % a jump reads 5, not 4.
                let left = (qt / per + 0.01).floor().max(0.0);
                let mut v = DerivedValue::new(format!("≈ {left:.0}"), "");
                if left < 2.0 {
                    v.severity = Severity::Warning;
                }
                out.set("qt_jumps_left", v);
            }
        }
        if let Some(last_jump) = self.jumps.last() {
            let (d, du) = distance(last_jump.distance_m);
            let secs = last_jump.duration.as_secs_f64();
            let avg = if secs > 0.0 {
                format!(" · avg {:.0} Mm/s", last_jump.distance_m / secs / 1e6)
            } else {
                String::new()
            };
            out.set(
                "last_jump",
                DerivedValue::new(format!("{d} {du} in {}{avg}", ms(secs)), ""),
            );
        }
        if !self.jumps.is_empty() {
            let total: f64 = self.jumps.iter().map(|j| j.distance_m).sum();
            let used: f64 = self.jumps.iter().map(|j| j.qt_used).sum();
            let (d, du) = distance(total);
            out.set(
                "jump_total",
                DerivedValue::new(format!("{d} {du} · QT -{used:.0} %"), ""),
            );
        }
        if let Some(open) = &self.open_jump {
            if !open.from.is_empty() {
                out.set("jump_from", DerivedValue::new(open.from.clone(), ""));
            }
            let covered = match (self.qt_state, last.qt_dist) {
                (Some(QuantumState::Traveling), Some(d)) if open.longest_m > 0.0 => {
                    (1.0 - d / open.longest_m).clamp(0.0, 1.0) * 100.0
                }
                _ => 0.0,
            };
            out.set(
                "jump_progress",
                DerivedValue::new(format!("{covered:.0}"), "%"),
            );
            if open.longest_m > 0.0 {
                let (d, du) = distance(open.longest_m);
                out.set("jump_length", DerivedValue::new(d, du));
            }
        }
        if self.qt_state != Some(QuantumState::Traveling) {
            return;
        }
        if let Some(rate) = self
            .qt_dist
            .rate(Duration::from_secs(1))
            .filter(|r| *r < 0.0)
        {
            out.set(
                "qt_speed",
                DerivedValue::new(format!("{:.0}", -rate / 1e6), "Mm/s"),
            );
        }
        if let Some(eta) = last.qt_eta.filter(|e| *e >= 0.0) {
            #[allow(clippy::cast_possible_truncation)]
            let at = last.wall_ms + (eta * 1000.0) as i64;
            let mut v = DerivedValue::new("", "");
            v.at_unix_ms = Some(at);
            out.set("qt_arrival_clock", v);
        }
        // Fuel at arrival: the fuel this jump has used per metre so far, over what is left.
        if let (Some(open), Some(qt), Some(dist)) = (&self.open_jump, last.qt, last.qt_dist)
            && let Some(start) = open.qt_at_start
        {
            let covered = open.longest_m - dist;
            if covered > open.longest_m * 0.05 {
                let at_arrival = (qt - (start - qt) / covered * dist).max(0.0);
                let mut v = DerivedValue::new(format!("~{at_arrival:.0}"), "%");
                if at_arrival < 20.0 {
                    v.severity = Severity::Warning;
                }
                out.set("qt_fuel_at_arrival", v);
            }
        }
    }
}

/// What the player is flying and where, for the PC app. The texts are empty when unknown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Whereabouts {
    /// Such as "Cutlass Black". Empty out of a vehicle.
    pub ship: String,
    /// Such as "Area18", or the star system when only that is known.
    pub place: String,
    /// Such as "Stanton". Empty when `place` already says it.
    pub system: String,
}

impl Whereabouts {
    /// Reads them from a frame, whatever page the devices show.
    pub fn of(frame: &Frame) -> Whereabouts {
        let mut place = known(frame, "location");
        let mut system = known(frame, "location_system");
        if place.is_empty() || place == system {
            place = std::mem::take(&mut system);
        }
        Whereabouts {
            ship: known(frame, "veh_name"),
            place,
            system,
        }
    }
}

/// Where the player is, as the location row reads ("Area18").
fn place_of(frame: &Frame) -> String {
    known(frame, "location")
}

/// A field's text, or nothing when the game doesn't know it.
fn known(frame: &Frame, id: &str) -> String {
    let w = word(frame, id);
    if w.trim_matches(['-', '—', ' ']).is_empty() {
        String::new()
    } else {
        w
    }
}

/// Seconds as "1:11:00" (or "4:05" under an hour).
pub fn hms(secs: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let s = secs.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        ms(secs)
    }
}

/// Seconds as "4:05".
pub fn ms(secs: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let s = secs.max(0.0).round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Metres as a number and unit: "800" km, "13.6" Gm.
pub fn distance(m: f64) -> (String, &'static str) {
    if m >= 1e9 {
        (format!("{:.1}", m / 1e9), "Gm")
    } else if m >= 1e6 {
        (format!("{:.1}", m / 1e6), "Mm")
    } else if m >= 1e5 {
        (thousands(m / 1e3), "km")
    } else if m >= 1e3 {
        (format!("{:.1}", m / 1e3), "km")
    } else {
        (format!("{m:.0}"), "m")
    }
}

/// A signed whole number with thousands commas: "+18,400", "-250", "0".
pub fn signed(v: f64) -> String {
    let t = thousands(v);
    if v.round() > 0.0 { format!("+{t}") } else { t }
}

/// A whole number with thousands commas: "1,240".
pub fn thousands(v: f64) -> String {
    #[allow(clippy::cast_possible_truncation)]
    let n = v.round() as i64;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

#[cfg(test)]
mod tests;
