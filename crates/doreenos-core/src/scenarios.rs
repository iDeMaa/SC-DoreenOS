//! Scripted scenarios: one per page, for `--mock` and for tests. Each is a list of frames
//! played at 20 per second, with values that move so the pages have something to show.

use crate::context::Context;
use crate::frames::{ActorCrewRole, ActorOperatorMode, AnnunciatorState, FrameBuilder, GameState};
use sc_telemetry_proto::v1::{QuantumTravelState, TelemetryStreamResponse};

/// One scripted scenario.
#[derive(Debug, Clone, Copy)]
pub struct Scenario {
    /// Name for `--mock=<name>`, such as `eva`.
    pub name: &'static str,
    /// The page the scenario ends on.
    pub page: Context,
    /// Builds its frames.
    pub frames: fn() -> Vec<TelemetryStreamResponse>,
}

/// Every scenario, in the order `--mock` plays them.
pub const ALL: &[Scenario] = &[
    Scenario {
        name: "menu",
        page: Context::NotInGame,
        frames: menu,
    },
    Scenario {
        name: "flight",
        page: Context::OnFoot,
        frames: flight,
    },
    Scenario {
        name: "on_foot",
        page: Context::OnFoot,
        frames: on_foot,
    },
    Scenario {
        name: "eva",
        page: Context::Eva,
        frames: eva,
    },
    Scenario {
        name: "crew",
        page: Context::Crew,
        frames: crew,
    },
    Scenario {
        name: "turret",
        page: Context::Turret,
        frames: turret,
    },
    Scenario {
        name: "combat",
        page: Context::Combat,
        frames: combat,
    },
    Scenario {
        name: "missiles",
        page: Context::Missiles,
        frames: missiles,
    },
    Scenario {
        name: "mining",
        page: Context::Mining,
        frames: mining,
    },
    Scenario {
        name: "scanning",
        page: Context::Scanning,
        frames: scanning,
    },
    Scenario {
        name: "downed",
        page: Context::Downed,
        frames: downed,
    },
];

/// Longer scenarios for checking a rule by hand: only with `--mock=<name>`, never in the loop.
pub const CHECKS: &[Scenario] = &[
    Scenario {
        name: "combat_rules",
        page: Context::Flight,
        frames: combat_rules,
    },
    Scenario {
        name: "takeovers",
        page: Context::Flight,
        frames: takeovers,
    },
    Scenario {
        name: "guns",
        page: Context::Combat,
        frames: guns,
    },
    Scenario {
        name: "mining_seat",
        page: Context::Mining,
        frames: mining_seat,
    },
];

/// The scenario called `name`.
pub fn find(name: &str) -> Option<&'static Scenario> {
    ALL.iter().chain(CHECKS).find(|s| s.name == name)
}

/// Every scenario's frames, one after another.
pub fn all_frames() -> Vec<TelemetryStreamResponse> {
    ALL.iter().flat_map(|s| (s.frames)()).collect()
}

const FPS: f32 = 20.0;

fn ship() -> FrameBuilder {
    FrameBuilder::in_ship("Cutlass Black", "Drake Interplanetary")
        .location("Stanton", "Port Tressler", "MicroTech", true)
        .contract(
            "Deliver cargo to Area18",
            "Drop off 3/5 boxes at Area18",
            1,
            3,
            None,
        )
        .wallet(184_250, 0)
        .player("J. Doreen")
}

/// A healthy player in breathable air at 1 G.
fn person(b: FrameBuilder) -> FrameBuilder {
    b.vitals(96.0, 98.0, 72.0, 64.0, 36.9, 74.0)
        .surroundings(true, 1013.0, 21.0, 0.0, 1.0)
        .wallet(184_250, 0)
        .player("J. Doreen")
}

/// `seconds` of frames; `make` gets the progress through the step, from 0 to 1.
fn step(seconds: f32, make: impl Fn(f32) -> FrameBuilder) -> Vec<TelemetryStreamResponse> {
    let count = (seconds * FPS) as usize;
    (0..count)
        .map(|i| make(i as f32 / count.max(1) as f32).build())
        .collect()
}

fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

/// A flight from pad to pad, as frames played at 20 per second: Landed, Flight, Quantum,
/// Approach, Landed, then on foot.
fn flight() -> Vec<TelemetryStreamResponse> {
    [
        // Pre-flight: engines off, doors open, then closed.
        step(4.0, |t| {
            ship()
                .landed()
                .power(false, false, false)
                .doors(t < 0.5, t >= 0.5)
                .fuel(0.86, 0.92)
                .health(0.94, 0.0)
        }),
        // Engines on, lifting off.
        step(4.0, |t| {
            ship()
                .flying(lerp(2.0, 40.0, t), lerp(1.0, 60.0, t))
                .vertical(lerp(2.0, 12.0, t), 118.0)
                .gear(true)
                .lights(true)
                .fuel(0.86, 0.92)
                .health(0.94, lerp(0.2, 1.0, t))
        }),
        // Cruise out of the station's zone.
        step(6.0, |t| {
            ship()
                .location("Stanton", "Port Tressler", "MicroTech", false)
                .flying(lerp(120.0, 260.0, t), lerp(400.0, 4000.0, t))
                .vertical(lerp(30.0, 5.0, t), 121.0)
                .fuel(lerp(0.86, 0.8, t), 0.92)
                .health(0.94, 1.0)
        }),
        // A short mining-mode blip that must not switch pages.
        step(0.2, |_| {
            ship()
                .flying(260.0, 4000.0)
                .operator_mode(ActorOperatorMode::Mining)
                .fuel(0.8, 0.92)
                .health(0.94, 1.0)
        }),
        // Quantum: aligning while spooling, then travelling, then cooldown.
        step(4.0, |t| {
            ship()
                .location("Stanton", "Stanton", "UEE", false)
                .flying(200.0, 9000.0)
                .nav_mode(true, t > 0.3)
                .quantum(QuantumTravelState::Aligning, t, (t * 1.4).min(1.0))
                .jump("ArcCorp", None)
                .fuel(0.8, 0.92)
                .health(0.94, 1.0)
        }),
        step(8.0, |t| {
            let left = 13.6e9 * f64::from(1.0 - t);
            ship()
                .location("Stanton", "Stanton", "UEE", false)
                .flying(170_000_000.0, 9000.0)
                .nav_mode(true, true)
                .quantum(QuantumTravelState::Traveling, 1.0, 1.0)
                .jump("ArcCorp", Some((left, 80.0 * (1.0 - t))))
                .fuel(0.8, lerp(0.92, 0.64, t))
                .health(0.94, 1.0)
        }),
        step(4.0, |_| {
            ship()
                .location("Stanton", "ArcCorp", "ArcCorp", false)
                .flying(180.0, 20000.0)
                .nav_mode(true, true)
                .quantum(QuantumTravelState::Cooldown, 0.0, 0.0)
                .jump("ArcCorp", None)
                .fuel(0.8, 0.64)
                .health(0.94, 1.0)
        }),
        // Descent to Area18, then approach with a proximity caution.
        step(4.0, |t| {
            ship()
                .location("Stanton", "Area18", "ArcCorp", false)
                .flying(lerp(250.0, 90.0, t), lerp(3000.0, 400.0, t))
                .vertical(-40.0, 302.0)
                .fuel(lerp(0.8, 0.75, t), 0.64)
                .health(0.94, 1.0)
        }),
        step(8.0, |t| {
            let lamp = if t > 0.6 {
                AnnunciatorState::MinorFlashing
            } else {
                AnnunciatorState::Nominal
            };
            ship()
                .location("Stanton", "Area18", "ArcCorp", true)
                .flying(lerp(60.0, 3.0, t), lerp(150.0, 2.0, t))
                .vertical(lerp(-12.0, -1.2, t), 302.0)
                .gear(t > 0.25)
                .lights(true)
                .prox_lamp(lamp)
                .fuel(lerp(0.75, 0.71, t), 0.64)
                .health(0.94, 1.0)
        }),
        // Landed, engines on: shutdown checklist.
        step(5.0, |t| {
            ship()
                .location("Stanton", "Area18", "ArcCorp", true)
                .landed()
                .lights(t < 0.5)
                .power(true, true, t < 0.3)
                .fuel(0.71, 0.64)
                .health(0.94, 1.0)
        }),
        step(3.0, |_| {
            FrameBuilder::on_foot().location("Stanton", "Area18", "ArcCorp", true)
        }),
    ]
    .concat()
}

/// Walking around Area18, then out into thin, cold air.
fn on_foot() -> Vec<TelemetryStreamResponse> {
    [
        step(4.0, |t| {
            person(FrameBuilder::on_foot().location("Stanton", "Area18", "ArcCorp", true)).vitals(
                96.0,
                98.0,
                lerp(72.0, 70.0, t),
                lerp(64.0, 61.0, t),
                36.9,
                74.0,
            )
        }),
        step(4.0, |t| {
            person(FrameBuilder::on_foot().location("Stanton", "Daymar", "UEE", false))
                .vitals(
                    96.0,
                    lerp(98.0, 91.0, t),
                    70.0,
                    61.0,
                    lerp(36.9, 36.2, t),
                    92.0,
                )
                .surroundings(false, 260.0, -38.0, 0.02, 0.33)
        }),
    ]
    .concat()
}

/// A spacewalk: oxygen slowly going down.
fn eva() -> Vec<TelemetryStreamResponse> {
    step(8.0, |t| {
        person(FrameBuilder::eva().location("Stanton", "Port Tressler", "MicroTech", false))
            .vitals(96.0, lerp(88.0, 70.0, t), 70.0, 61.0, 36.4, 96.0)
            .surroundings(false, 0.0, -270.0, 0.4, 0.0)
    })
}

/// Hit, down and waiting for a medic.
fn downed() -> Vec<TelemetryStreamResponse> {
    let down = |health: f32| {
        person(FrameBuilder::on_foot().location("Stanton", "Daymar", "UEE", false))
            .vitals(health, 82.0, 70.0, 61.0, 35.8, 132.0)
            .surroundings(false, 260.0, -38.0, 0.02, 0.33)
    };
    let mut frames = vec![down(8.0).dies().build()];
    frames.extend(step(8.0, |t| down(lerp(8.0, 3.0, t))));
    frames
}

/// A dogfight: guns firing, shields taking hits.
fn combat() -> Vec<TelemetryStreamResponse> {
    step(8.0, |t| {
        ship()
            .firing()
            .location("Stanton", "Yela", "UEE", false)
            .flying(lerp(180.0, 140.0, t), 1500.0)
            .operator_mode(ActorOperatorMode::Combat)
            .health(lerp(0.94, 0.81, t), lerp(1.0, 0.55, t))
            .shield_faces([lerp(1.0, 0.3, t), 0.9, lerp(1.0, 0.7, t), 0.95])
            .weapons(0, 0, "Guns", 8, 4)
            .guns(&[
                ("CF-337 Panther", 2, 2, 0, true),
                // Not ready between shots, then one loses its power.
                (
                    "M5A Cannon",
                    if t > 0.5 || (t * 16.0) as u32 % 2 == 1 {
                        1
                    } else {
                        2
                    },
                    2,
                    usize::from(t > 0.5),
                    true,
                ),
                ("Suckerpunch-L Cannon", 2, 2, 0, false),
            ])
            .fuel(0.7, 0.6)
    })
}

/// A ship with eight kinds of guns, one with a long name and one with none.
pub const MANY_GUNS: &[(&str, usize, usize, usize, bool)] = &[
    ("CF-227 Badger Laser Repeater", 4, 4, 0, true),
    ("Yellowjacket GT-210 Ballistic Gatling", 2, 2, 0, true),
    ("Revenant Gatling", 1, 2, 0, true),
    ("M7A Laser Cannon", 2, 2, 0, true),
    ("Tarantula GT-870 Mark 3", 1, 2, 0, true),
    ("Attrition-3 Repeater", 2, 2, 0, true),
    ("Deadbolt III Cannon", 2, 2, 0, true),
    ("", 1, 1, 0, true),
];

/// Every look of the gun list on Combat, 8 s each.
fn guns() -> Vec<TelemetryStreamResponse> {
    let fight = |guns: &[(&str, usize, usize, usize, bool)]| {
        ship()
            .firing()
            .location("Stanton", "Yela", "UEE", false)
            .flying(180.0, 1500.0)
            .operator_mode(ActorOperatorMode::Combat)
            .health(0.94, 0.8)
            .weapons(0, 0, "Guns", 8, 4)
            .guns(guns)
            .fuel(0.7, 0.6)
    };
    let mut unpowered = MANY_GUNS.to_vec();
    unpowered[6] = ("Deadbolt III Cannon", 0, 2, 2, true);
    [
        // 0:00 Two kinds, all in the preset.
        step(8.0, |_| {
            fight(&[
                ("CF-337 Panther", 2, 2, 0, true),
                ("M5A Cannon", 1, 2, 0, true),
            ])
        }),
        // 0:08 One gun without power, and one kind outside the preset.
        step(8.0, |_| {
            fight(&[
                ("CF-337 Panther", 2, 2, 0, true),
                ("M5A Cannon", 1, 2, 1, true),
                ("Suckerpunch-L Cannon", 2, 2, 0, false),
            ])
        }),
        // 0:16 Eight kinds: a large device folds the last four into one row.
        step(8.0, |_| fight(MANY_GUNS)),
        // 0:24 The same, with a folded kind out of power.
        step(8.0, |_| fight(&unpowered)),
        // 0:32 No list from the game.
        step(8.0, |_| fight(&[])),
    ]
    .concat()
}

/// What opens the Combat page and what must not, one after another, always in SCM guns mode
/// unless said otherwise. Ends with the 45 s wait after the fight.
fn combat_rules() -> Vec<TelemetryStreamResponse> {
    let guns = |shields: f32| {
        ship()
            .location("Stanton", "Yela", "UEE", false)
            .flying(180.0, 1500.0)
            .operator_mode(ActorOperatorMode::Combat)
            .health(0.94, shields)
            .weapons(4, 4, "Guns", 8, 4)
            .fuel(0.7, 0.6)
    };
    [
        // 0:00 Flight: the guns mode alone is not a fight.
        step(8.0, |_| guns(1.0)),
        // 0:08 Flight: switching to NAV drains the shields.
        step(1.0, |t| guns(lerp(1.0, 0.0, t)).nav_mode(true, false)),
        step(4.0, |_| guns(0.0).nav_mode(true, true)),
        // 0:13 Flight: back to SCM, the shields come up.
        step(1.0, |_| guns(0.0).nav_mode(false, false)),
        step(7.0, |t| guns(lerp(0.0, 1.0, t))),
        // 0:21 Flight: shields switched off, then on again.
        step(5.0, |t| {
            guns(lerp(1.0, 0.0, (t * 5.0).min(1.0))).power(true, false, true)
        }),
        step(7.0, |t| guns(lerp(0.0, 1.0, t))),
        // 0:33 Scanning: scan mode.
        step(5.0, |_| {
            guns(1.0).operator_mode(ActorOperatorMode::Scanning)
        }),
        // 0:38 Combat: a burst from the guns.
        step(1.0, |_| guns(1.0).firing()),
        // 0:39 Combat for 45 s more, then Flight at 1:24.
        step(47.0, |_| guns(1.0)),
    ]
    .concat()
}

/// Every warning that takes over the screen, and every moment that holds one back. Oxygen and
/// fuel are in %.
fn takeovers() -> Vec<TelemetryStreamResponse> {
    let walk = |oxygen: f32| {
        person(FrameBuilder::eva().location("Stanton", "Port Tressler", "MicroTech", false))
            .vitals(96.0, oxygen, 70.0, 61.0, 36.4, 96.0)
            .surroundings(false, 0.0, -270.0, 0.4, 0.0)
    };
    let fly = |h2: f32, qt: f32| {
        ship()
            .location("Stanton", "Yela", "UEE", false)
            .flying(187.0, 2906.0)
            .fuel(h2 / 100.0, qt / 100.0)
            .health(0.97, 1.0)
    };
    let breathe = |b: FrameBuilder, oxygen: f32| b.vitals(96.0, oxygen, 70.0, 61.0, 36.6, 80.0);
    [
        // 0:00 EVA. 0:25 full screen: oxygen 40 %, TURN BACK.
        step(30.0, |t| walk(lerp(41.8, 39.6, t))),
        // 0:30 Nothing: up and down around 40 % warns only once.
        step(6.0, |t| walk(if t < 0.5 { 42.0 } else { 39.0 })),
        // 0:36 Full screen: oxygen 25 %. 0:46 full screen: oxygen 10 %.
        step(10.0, |_| walk(24.8)),
        step(10.0, |_| walk(9.8)),
        // 0:56 Flight, the oxygen is back. 1:16 full screen: hydrogen 10 %.
        step(30.0, |t| breathe(fly(lerp(10.3, 9.85, t), 81.0), 98.0)),
        // 1:26 Refuelled. 1:36 one full screen: oxygen 40 %, with hydrogen under it.
        step(10.0, |_| breathe(fly(60.0, 81.0), 98.0)),
        step(10.0, |_| breathe(fly(9.8, 81.0), 39.8)),
        step(4.0, |_| breathe(fly(9.8, 81.0), 98.0)),
        // 1:50 Red frame: a missile, while the hydrogen falls under 5 % (only the banner).
        step(8.0, |_| {
            fly(4.8, 81.0).lamp("misl", AnnunciatorState::MajorOn)
        }),
        step(4.0, |_| fly(4.8, 81.0)),
        // 2:02 Red frame again: the lamp came back on.
        step(6.0, |_| {
            fly(4.8, 81.0).lamp("misl", AnnunciatorState::MajorOn)
        }),
        // 2:08 Combat, still no full screen. 2:52 the fight is over: hydrogen 5 %.
        step(50.0, |_| fly(4.7, 81.0)),
        // 2:58 Refuelled, then a jump: quantum fuel falls under 10 % (only the banner).
        step(4.0, |_| fly(60.0, 14.0)),
        step(8.0, |t| {
            fly(60.0, lerp(14.0, 9.0, t))
                .nav_mode(true, true)
                .quantum(QuantumTravelState::Traveling, 1.0, 1.0)
                .jump(
                    "ArcCorp",
                    Some((13.6e9 * f64::from(1.0 - t), 8.0 * (1.0 - t))),
                )
        }),
        // 3:10 Full screen after the drop-out: quantum fuel 9 %.
        step(8.0, |_| fly(60.0, 9.0)),
        // 3:18 Landed: hydrogen falls under 10 % (only the banner).
        step(8.0, |_| fly(9.7, 9.0).landed()),
        // 3:26 Full screen after take-off: hydrogen 10 %.
        step(8.0, |_| fly(9.7, 9.0)),
    ]
    .concat()
}

/// Lining up a missile shot.
fn missiles() -> Vec<TelemetryStreamResponse> {
    step(5.0, |_| {
        ship()
            .location("Stanton", "Yela", "UEE", false)
            .flying(160.0, 1500.0)
            .operator_mode(ActorOperatorMode::Missile)
            .health(0.81, 0.55)
            .shield_faces([0.3, 0.9, 0.7, 0.95])
            .weapons(4, 4, "Missiles", 8, 4)
            .fuel(0.7, 0.6)
    })
}

/// Manning a turret on someone else's ship.
fn turret() -> Vec<TelemetryStreamResponse> {
    step(6.0, |t| {
        FrameBuilder::in_ship("Constellation Andromeda", "Roberts Space Industries")
            .location("Stanton", "Yela", "UEE", false)
            .flying(150.0, 2000.0)
            .seat(ActorCrewRole::Gunner, "Top turret")
            .operator_mode(ActorOperatorMode::Turret)
            .health(0.9, lerp(0.9, 0.6, t))
            .weapons(2, 2, "Turret", 0, 0)
            .player("J. Doreen")
    })
}

/// Riding along in a crew seat.
fn crew() -> Vec<TelemetryStreamResponse> {
    step(6.0, |t| {
        FrameBuilder::in_ship("Constellation Andromeda", "Roberts Space Industries")
            .location("Stanton", "Crusader", "Crusader Industries", false)
            .flying(220.0, 5000.0)
            .seat(ActorCrewRole::Crew, "Crew bunk 2")
            .fuel(0.66, 0.8)
            .quantum(QuantumTravelState::Traveling, 1.0, 1.0)
            .jump(
                "CRU-L4",
                Some((f64::from(lerp(9.0e9, 7.5e9, t)), lerp(82.0, 76.0, t))),
            )
            .vitals(100.0, 100.0, 80.0, 75.0, 36.8, 68.0)
            .player("J. Doreen")
    })
}

/// A ship's operator mode for `seconds`, low over a moon.
fn operating(ship: &str, maker: &str, mode: ActorOperatorMode) -> FrameBuilder {
    FrameBuilder::in_ship(ship, maker)
        .operator_mode(mode)
        .power(true, true, false)
        .wallet(184_250, 0)
        .player("J. Doreen")
}

/// Holding over a rock at Aberdeen, drifting a little; halfway the cooler runs hot.
fn mining() -> Vec<TelemetryStreamResponse> {
    step(8.0, |t| {
        let rock = operating("Prospector", "MISC", ActorOperatorMode::Mining)
            .location("Stanton", "Aberdeen", "Hurston Dynamics", false)
            .flying(lerp(1.6, 0.4, t), 43.0)
            .fuel(0.71, 0.58);
        if t < 0.5 {
            rock
        } else {
            rock.lamp("cool", AnnunciatorState::MinorOn)
        }
    })
}

/// At a MOLE's laser while someone else flies.
fn mining_seat() -> Vec<TelemetryStreamResponse> {
    step(6.0, |_| {
        FrameBuilder::in_ship("MOLE", "ARGO")
            .location("Stanton", "Aberdeen", "Hurston Dynamics", false)
            .seat(ActorCrewRole::Crew, "Mining seat")
            .operator_mode(ActorOperatorMode::Mining)
            .player("J. Doreen")
            .flying(0.4, 43.0)
            .fuel(0.71, 0.58)
    })
}

/// Station keeping beside a wreck, decoupled; power runs low.
#[allow(dead_code)] // Page switched off for now (by design); kept for when it returns.
fn salvage() -> Vec<TelemetryStreamResponse> {
    step(6.0, |_| {
        operating(
            "Vulture",
            "Drake Interplanetary",
            ActorOperatorMode::Salvage,
        )
        .location("Stanton", "CRU-L5", "UEE", false)
        .flying(0.2, 0.0)
        .vertical(0.0, 12.0)
        .fuel(0.66, 0.52)
        .health(1.0, 0.94)
        .assists(false, false)
        .lights(true)
        .lamp("pwr", AnnunciatorState::MinorOn)
    })
}

/// Searching the Yela belt in stealth.
fn scanning() -> Vec<TelemetryStreamResponse> {
    step(6.0, |_| {
        operating("Terrapin", "Anvil Aerospace", ActorOperatorMode::Scanning)
            .location("Stanton", "Yela Belt", "Crusader Industries", false)
            .flying(48.0, 0.0)
            .vertical(0.0, 274.0)
            .stealth()
    })
}

/// Taking fuel at CRU-L1: both tanks rise while the ship holds still.
#[allow(dead_code)] // Page switched off for now (by design); kept for when it returns.
fn refuel() -> Vec<TelemetryStreamResponse> {
    step(6.0, |t| {
        operating("Starfarer", "MISC", ActorOperatorMode::Refuel)
            .location("Stanton", "CRU-L1", "UEE", false)
            .flying(0.1, 0.0)
            .vertical(0.0, 40.0)
            .fuel(lerp(0.45, 0.46, t), lerp(0.325, 0.33, t))
            .health(0.98, 1.0)
            .assists(true, false)
            .lights(true)
    })
}

/// The main menu, then loading into the universe.
fn menu() -> Vec<TelemetryStreamResponse> {
    [
        step(3.0, |_| {
            FrameBuilder::on_foot().game_state(GameState::FrontEnd)
        }),
        step(3.0, |_| {
            FrameBuilder::on_foot().game_state(GameState::Loading)
        }),
    ]
    .concat()
}

#[cfg(test)]
mod tests;
