//! Hand-made telemetry frames for tests and the `--mock` flight.
//!
//! ```
//! use doreenos_core::frames::FrameBuilder;
//! let frame = FrameBuilder::in_ship("Cutlass Black", "Drake Interplanetary")
//!     .flying(180.0, 1200.0)
//!     .fuel(0.62, 0.81)
//!     .build();
//! assert!(frame.vehicle.is_some());
//! ```

use sc_telemetry_proto::v1::countermeasures::CountermeasureType;
use sc_telemetry_proto::v1::game_event::GameEventType;
pub use sc_telemetry_proto::v1::vehicle_annunciator::AnnunciatorState;
use sc_telemetry_proto::v1::vehicle_door_state::{DoorLockState, DoorOpenState};
use sc_telemetry_proto::v1::{
    ActorContract, ActorEnvironment, ActorFrame, ActorLocation, ActorLocomotionState, ActorState,
    ActorVitals, Availability, ContractDetails, ContractObjective, Countermeasures, EventsFrame,
    GameEvent, GameFrame, Gauge, LocationName, QuantumTravelState, TelemetryStreamResponse,
    VehicleAnnunciator, VehicleComponentDeploymentState, VehicleDoorState, VehicleFlight,
    VehicleFlightInstruments, VehicleFlightSettings, VehicleFlightState, VehicleFrame,
    VehicleMasterMode, VehicleMasterModeState, VehiclePowerState, VehicleQuantumTravel,
    VehicleShields, VehicleState, WeaponState, WeaponsFrame, WeaponsSettings,
};
pub use sc_telemetry_proto::v1::{ActorCrewRole, ActorOperatorMode, GameState};

/// Builds one frame step by step. Starts from a pilot seated in a healthy, powered ship.
#[derive(Debug, Clone)]
pub struct FrameBuilder(TelemetryStreamResponse);

impl From<TelemetryStreamResponse> for FrameBuilder {
    /// Changes a frame that is already built.
    fn from(frame: TelemetryStreamResponse) -> FrameBuilder {
        FrameBuilder(frame)
    }
}

fn on(active: bool) -> Option<Availability> {
    Some(Availability {
        enabled: true,
        active,
    })
}

fn place(name: &str) -> LocationName {
    LocationName {
        id: name.to_lowercase().replace(' ', "_"),
        display_name: name.to_owned(),
    }
}

impl FrameBuilder {
    /// A pilot in the pilot seat of a flying ship: power on, SCM spooled,
    /// gear up, doors closed and locked, full fuel, hull and shields, lamps nominal.
    pub fn in_ship(name: &str, maker: &str) -> FrameBuilder {
        let nominal = AnnunciatorState::Nominal as i32;
        FrameBuilder(TelemetryStreamResponse {
            game: Some(GameFrame {
                state: GameState::InGame as i32,
                ..GameFrame::default()
            }),
            actor: Some(ActorFrame {
                state: Some(ActorState {
                    locomotion: ActorLocomotionState::Seated as i32,
                    crew_role: ActorCrewRole::Pilot as i32,
                    operator_mode: Some(ActorOperatorMode::Flight as i32),
                    location: Some(ActorLocation {
                        hierarchy: vec![place("Stanton"), place("Crusader")],
                        jurisdiction: Some(place("Crusader Industries")),
                        armistice_zone: false,
                    }),
                    ..ActorState::default()
                }),
                ..ActorFrame::default()
            }),
            vehicle: Some(VehicleFrame {
                state: Some(VehicleState {
                    name: name.to_owned(),
                    manufacturer: maker.to_owned(),
                    lights_enabled: false,
                    doors: Some(VehicleDoorState {
                        open_state: DoorOpenState::Closed as i32,
                        lock_state: DoorLockState::Locked as i32,
                    }),
                    annunciators: Some(VehicleAnnunciator {
                        pwr: nominal,
                        wpn: nominal,
                        thr: nominal,
                        shld: nominal,
                        cool: nominal,
                        qdrv: nominal,
                        radr: nominal,
                        prox: nominal,
                        hit: nominal,
                        misl: nominal,
                    }),
                    flight: Some(VehicleFlight {
                        state: Some(VehicleFlightState {
                            is_landed: false,
                            gear: Some(VehicleComponentDeploymentState::Retracted as i32),
                            vtol: Some(VehicleComponentDeploymentState::Retracted as i32),
                            transformation: None,
                        }),
                        settings: Some(VehicleFlightSettings {
                            ifcs_coupled: on(true),
                            ifcs_esp: on(true),
                            ifcs_g_safe: on(true),
                            ifcs_cruise_mode: on(false),
                            ifcs_speed_limiter: on(true),
                            ifcs_proximity_assist: on(true),
                            ifcs_proximity_assist_landing: on(true),
                            ifcs_gravity_compensation: on(true),
                            ifcs_stability: on(false),
                            ifcs_wind_compensation: Some(Availability {
                                enabled: false,
                                active: false,
                            }),
                            ..VehicleFlightSettings::default()
                        }),
                        instruments: Some(VehicleFlightInstruments {
                            hydrogen_fuel: 1.0,
                            quantum_fuel: Some(1.0),
                            altitude: Some(0.0),
                            ..VehicleFlightInstruments::default()
                        }),
                    }),
                    power: Some(VehiclePowerState {
                        powerplants: true,
                        engines: true,
                        weapons: true,
                        coolers: true,
                        life_support: true,
                        gravity_generators: true,
                        sensors: true,
                        shield_generators: true,
                        shield_emitters: true,
                    }),
                    shields: Some(VehicleShields {
                        level: 1.0,
                        faces: Vec::new(),
                    }),
                    health: Some(1.0),
                    master_mode: Some(VehicleMasterModeState {
                        mode: VehicleMasterMode::Scm as i32,
                        spooled: true,
                    }),
                    quantum_travel: Some(VehicleQuantumTravel {
                        state: QuantumTravelState::Idle as i32,
                        ..VehicleQuantumTravel::default()
                    }),
                    ..VehicleState::default()
                }),
            }),
            ..TelemetryStreamResponse::default()
        })
    }

    /// A player walking around, with no vehicle.
    pub fn on_foot() -> FrameBuilder {
        let mut b = FrameBuilder::in_ship("", "");
        b.0.vehicle = None;
        let actor = b.actor();
        actor.locomotion = ActorLocomotionState::OnFoot as i32;
        actor.crew_role = ActorCrewRole::Unspecified as i32;
        actor.operator_mode = None;
        b
    }

    fn actor(&mut self) -> &mut ActorState {
        self.0
            .actor
            .get_or_insert_default()
            .state
            .get_or_insert_default()
    }

    fn ship(&mut self) -> &mut VehicleState {
        self.0
            .vehicle
            .get_or_insert_default()
            .state
            .get_or_insert_default()
    }

    fn flight(&mut self) -> &mut VehicleFlight {
        self.ship().flight.get_or_insert_default()
    }

    fn instruments(&mut self) -> &mut VehicleFlightInstruments {
        self.flight().instruments.get_or_insert_default()
    }

    /// Resting on a surface: landed, gear down, not moving.
    pub fn landed(mut self) -> FrameBuilder {
        let state = self.flight().state.get_or_insert_default();
        state.is_landed = true;
        state.gear = Some(VehicleComponentDeploymentState::Deployed as i32);
        let i = self.instruments();
        i.speed = 0.0;
        i.radar_altitude = 0.0;
        i.vertical_speed_indicator = 0.0;
        self
    }

    /// In the air at `speed` m/s and `radar_altitude` m.
    pub fn flying(mut self, speed: f32, radar_altitude: f32) -> FrameBuilder {
        self.flight().state.get_or_insert_default().is_landed = false;
        let i = self.instruments();
        i.speed = speed;
        i.radar_altitude = radar_altitude;
        i.altitude = Some(radar_altitude);
        self
    }

    /// Vertical speed in m/s (negative is down) and heading in degrees.
    pub fn vertical(mut self, vsi: f32, heading: f32) -> FrameBuilder {
        let i = self.instruments();
        i.vertical_speed_indicator = vsi;
        i.heading = heading;
        self
    }

    /// Landing gear up (`false`) or down (`true`).
    pub fn gear(mut self, down: bool) -> FrameBuilder {
        self.flight().state.get_or_insert_default().gear = Some(if down {
            VehicleComponentDeploymentState::Deployed as i32
        } else {
            VehicleComponentDeploymentState::Retracted as i32
        });
        self
    }

    /// Hydrogen and quantum fuel, each from 0 to 1.
    pub fn fuel(mut self, hydrogen: f32, quantum: f32) -> FrameBuilder {
        let i = self.instruments();
        i.hydrogen_fuel = hydrogen;
        i.quantum_fuel = Some(quantum);
        self
    }

    /// Hull health and shield level, each from 0 to 1.
    pub fn health(mut self, hull: f32, shields: f32) -> FrameBuilder {
        let ship = self.ship();
        ship.health = Some(hull);
        ship.shields.get_or_insert_default().level = shields;
        self
    }

    /// Engine, shield and weapon power.
    pub fn power(mut self, engines: bool, shields: bool, weapons: bool) -> FrameBuilder {
        let p = self.ship().power.get_or_insert_default();
        p.engines = engines;
        p.shield_generators = shields;
        p.weapons = weapons;
        self
    }

    /// The whole ship powered down.
    pub fn power_off(mut self) -> FrameBuilder {
        self.ship().power = Some(VehiclePowerState::default());
        self
    }

    /// Exterior lights.
    pub fn lights(mut self, on: bool) -> FrameBuilder {
        self.ship().lights_enabled = on;
        self
    }

    /// Doors open or closed, locked or not.
    pub fn doors(mut self, open: bool, locked: bool) -> FrameBuilder {
        let d = self.ship().doors.get_or_insert_default();
        d.open_state = if open {
            DoorOpenState::Opened
        } else {
            DoorOpenState::Closed
        } as i32;
        d.lock_state = if locked {
            DoorLockState::Locked
        } else {
            DoorLockState::Unlocked
        } as i32;
        self
    }

    /// Master mode NAV (`true`) or SCM, and whether it has spooled.
    pub fn nav_mode(mut self, nav: bool, spooled: bool) -> FrameBuilder {
        let m = self.ship().master_mode.get_or_insert_default();
        m.mode = if nav {
            VehicleMasterMode::Navigation
        } else {
            VehicleMasterMode::Scm
        } as i32;
        m.spooled = spooled;
        self
    }

    /// Master mode stealth, spooled.
    pub fn stealth(mut self) -> FrameBuilder {
        let m = self.ship().master_mode.get_or_insert_default();
        m.mode = VehicleMasterMode::Stealth as i32;
        m.spooled = true;
        self
    }

    /// The ship's guns fire: recoil above zero.
    pub fn firing(mut self) -> FrameBuilder {
        self.0.force_feedback.get_or_insert_default().gunfire = 0.6;
        self
    }

    /// Sets one annunciator lamp by its short name: pwr, thr, cool, radr, hit or misl.
    pub fn lamp(mut self, name: &str, state: AnnunciatorState) -> FrameBuilder {
        let a = self.ship().annunciators.get_or_insert_default();
        let slot = match name {
            "pwr" => &mut a.pwr,
            "thr" => &mut a.thr,
            "cool" => &mut a.cool,
            "radr" => &mut a.radr,
            "hit" => &mut a.hit,
            "misl" => &mut a.misl,
            other => panic!("no annunciator `{other}` in the test builder"),
        };
        *slot = state as i32;
        self
    }

    /// Coupled flight and gravity compensation.
    pub fn assists(mut self, coupled: bool, gravity_comp: bool) -> FrameBuilder {
        let s = self
            .ship()
            .flight
            .get_or_insert_default()
            .settings
            .get_or_insert_default();
        s.ifcs_coupled = on(coupled);
        s.ifcs_gravity_compensation = on(gravity_comp);
        self
    }

    /// Sets the proximity annunciator lamp.
    pub fn prox_lamp(mut self, state: AnnunciatorState) -> FrameBuilder {
        self.ship().annunciators.get_or_insert_default().prox = state as i32;
        self
    }

    /// Quantum drive state, spool and calibration (0 to 1).
    pub fn quantum(mut self, state: QuantumTravelState, spool: f32, calib: f32) -> FrameBuilder {
        let q = self.ship().quantum_travel.get_or_insert_default();
        q.state = state as i32;
        q.spool_ratio = spool;
        q.calibration_ratio = calib;
        self
    }

    /// Quantum destination, and (while travelling) metres and seconds left.
    pub fn jump(mut self, destination: &str, left: Option<(f64, f32)>) -> FrameBuilder {
        let q = self.ship().quantum_travel.get_or_insert_default();
        q.destination = Some(place(destination));
        q.remaining_distance_m = left.map(|(m, _)| m);
        q.eta_seconds = left.map(|(_, s)| s);
        self
    }

    /// Where the player is: system, then the innermost place, the jurisdiction and armistice.
    pub fn location(
        mut self,
        system: &str,
        local: &str,
        jurisdiction: &str,
        armistice: bool,
    ) -> FrameBuilder {
        self.actor().location = Some(ActorLocation {
            hierarchy: vec![place(system), place(local)],
            jurisdiction: Some(place(jurisdiction)),
            armistice_zone: armistice,
        });
        self
    }

    /// Operator mode, such as mining.
    pub fn operator_mode(mut self, mode: ActorOperatorMode) -> FrameBuilder {
        self.actor().operator_mode = Some(mode as i32);
        self
    }

    /// Floating in space outside a ship.
    pub fn eva() -> FrameBuilder {
        let mut b = FrameBuilder::on_foot();
        b.actor().locomotion = ActorLocomotionState::Eva as i32;
        b
    }

    /// Seated as `role` in the seat called `seat`, with no operator mode (crew, gunner).
    pub fn seat(mut self, role: ActorCrewRole, seat: &str) -> FrameBuilder {
        let actor = self.actor();
        actor.crew_role = role as i32;
        actor.seat_name = seat.to_owned();
        actor.operator_mode = None;
        self
    }

    /// The game's own state: front end (main menu), loading or in game.
    pub fn game_state(mut self, state: GameState) -> FrameBuilder {
        self.0.game.get_or_insert_default().state = state as i32;
        self
    }

    /// Health, blood oxygen, hunger and thirst (0 to 100), body temperature (°C) and heart
    /// rate (BPM).
    pub fn vitals(
        mut self,
        health: f32,
        oxygen: f32,
        hunger: f32,
        thirst: f32,
        body_temp: f32,
        heart_rate: f32,
    ) -> FrameBuilder {
        let gauge = |current: f32, max: f32| Some(Gauge { current, max });
        let v = self.vitals_mut();
        v.health = gauge(health, 100.0);
        // The game sends blood oxygen from 0 to 1.
        v.oxygen = gauge(oxygen / 100.0, 1.0);
        v.hunger = gauge(hunger, 100.0);
        v.thirst = gauge(thirst, 100.0);
        v.body_temperature = gauge(body_temp, 40.0);
        v.heart_rate = heart_rate;
        self
    }

    /// The air around the player: breathable or not, pressure (hPa), outside temperature (°C),
    /// radiation and gravity (G).
    pub fn surroundings(
        mut self,
        breathable: bool,
        pressure: f32,
        outside: f32,
        radiation: f32,
        gravity: f32,
    ) -> FrameBuilder {
        let v = self.vitals_mut();
        // The game sends pressure in atmospheres.
        v.pressure = pressure / 1013.25;
        v.gravity = gravity;
        self.0.actor.get_or_insert_default().environment = Some(ActorEnvironment {
            external_temperature: outside,
            ambient_radiation_rate: radiation,
            breathable_atmosphere: breathable,
        });
        self
    }

    fn vitals_mut(&mut self) -> &mut ActorVitals {
        self.0
            .actor
            .get_or_insert_default()
            .vitals
            .get_or_insert_default()
    }

    /// Shield faces front, back, left and right, each from 0 to 1.
    pub fn shield_faces(mut self, faces: [f32; 4]) -> FrameBuilder {
        self.ship().shields.get_or_insert_default().faces = faces.to_vec();
        self
    }

    /// Weapons: `ready` of `total` ready to fire, the active preset, decoy and noise charges.
    pub fn weapons(
        mut self,
        ready: usize,
        total: usize,
        preset: &str,
        decoys: u32,
        noise: u32,
    ) -> FrameBuilder {
        let weapons = (0..total)
            .map(|i| WeaponState {
                name: "CF-337 Panther".into(),
                is_powered: true,
                ready_to_fire: i < ready,
                contained_in_preset: true,
            })
            .collect();
        let charges = |kind: CountermeasureType, amount: u32| Countermeasures {
            r#type: kind as i32,
            amount,
        };
        self.0.weapons = Some(WeaponsFrame {
            settings: Some(WeaponsSettings {
                precision_lines: true,
                use_fading_pips: true,
                ..WeaponsSettings::default()
            }),
            preset_name: preset.to_owned(),
            weapons,
            countermeasures: vec![
                charges(CountermeasureType::Decoy, decoys),
                charges(CountermeasureType::Noise, noise),
            ],
            ..WeaponsFrame::default()
        });
        self
    }

    /// The guns by name, after [`FrameBuilder::weapons`]: `ready` of `fitted` ready to fire,
    /// `unpowered` of them without power, and whether they are in the active preset.
    pub fn guns(mut self, guns: &[(&str, usize, usize, usize, bool)]) -> FrameBuilder {
        self.0.weapons.get_or_insert_default().weapons = guns
            .iter()
            .flat_map(|&(name, ready, fitted, unpowered, in_preset)| {
                (0..fitted).map(move |i| WeaponState {
                    name: name.to_owned(),
                    is_powered: i < fitted - unpowered,
                    ready_to_fire: i < ready,
                    contained_in_preset: in_preset,
                })
            })
            .collect();
        self
    }

    /// The tracked contract (revision 1): title, current objective, objectives done of total,
    /// and when it ends.
    pub fn contract(
        mut self,
        title: &str,
        objective: &str,
        done: u32,
        total: u32,
        ends_at_unix_ms: Option<i64>,
    ) -> FrameBuilder {
        self.actor().tracked_contract = Some(ActorContract {
            revision: 1,
            details: Some(ContractDetails {
                title: title.to_owned(),
                current_objective: Some(ContractObjective {
                    text: objective.to_owned(),
                }),
                objectives_completed: done,
                objectives_total: total,
                ends_at_unix_ms,
                ..ContractDetails::default()
            }),
        });
        self
    }

    /// The player's handle.
    pub fn player(mut self, name: &str) -> FrameBuilder {
        self.actor().player_name = name.to_string();
        self
    }

    /// The player's aUEC balance and CrimeStat.
    pub fn wallet(mut self, uec: i64, crime_stat: u32) -> FrameBuilder {
        let actor = self.actor();
        actor.uec_balance = uec;
        actor.crime_stat = crime_stat;
        self
    }

    /// The player dies in this frame (an `ACTOR_DEAD` event).
    pub fn dies(mut self) -> FrameBuilder {
        self.0.events = Some(EventsFrame {
            events: vec![GameEvent {
                r#type: GameEventType::ActorDead as i32,
            }],
        });
        self
    }

    /// The finished frame.
    pub fn build(self) -> TelemetryStreamResponse {
        self.0
    }
}
