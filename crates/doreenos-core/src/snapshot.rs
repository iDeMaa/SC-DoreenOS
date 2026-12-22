use sc_telemetry_proto::v1::{
    ActorCrewRole, ActorLocomotionState, ActorOperatorMode, GameState as ProtoGameState, Gauge,
    QuantumTravelState, TelemetryStreamResponse, VehicleComponentDeploymentState,
    VehicleMasterMode, VehicleState, VehicleType, vehicle_annunciator::AnnunciatorState,
};

/// Converts one of the game's proto enums into our own type.
trait FromProto: Sized {
    /// The SDK enum we convert from.
    type Proto: TryFrom<i32>;

    /// Maps a known game value. Returns `None` for `Unspecified`.
    fn from_known(proto: Self::Proto) -> Option<Self>;

    /// Maps the raw number from the frame. Unknown numbers become `None`.
    fn from_proto(value: i32) -> Option<Self> {
        Self::Proto::try_from(value).ok().and_then(Self::from_known)
    }
}

/// The mode the player's seat is in, as shown on the ship's HUD. Only set while seated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperatorMode {
    /// Seated, but the systems are not in any mode yet, for example before power-up.
    Inactive,
    /// Normal flying.
    Flight,
    /// Guns are ready to fire.
    Combat,
    /// Controlling a turret.
    Turret,
    /// Missiles are ready to lock and fire.
    Missile,
    /// Scanning the area around the ship.
    Scanning,
    /// The mining laser is in use.
    Mining,
    /// Picking a quantum travel destination.
    QuantumNavigation,
    /// Refuelling another ship.
    Refuel,
    /// The salvage tools are in use.
    Salvage,
}

impl FromProto for OperatorMode {
    type Proto = ActorOperatorMode;

    fn from_known(proto: ActorOperatorMode) -> Option<OperatorMode> {
        match proto {
            ActorOperatorMode::Inactive => Some(OperatorMode::Inactive),
            ActorOperatorMode::Flight => Some(OperatorMode::Flight),
            ActorOperatorMode::Combat => Some(OperatorMode::Combat),
            ActorOperatorMode::Turret => Some(OperatorMode::Turret),
            ActorOperatorMode::Missile => Some(OperatorMode::Missile),
            ActorOperatorMode::Scanning => Some(OperatorMode::Scanning),
            ActorOperatorMode::QuantumNavigation => Some(OperatorMode::QuantumNavigation),
            ActorOperatorMode::Mining => Some(OperatorMode::Mining),
            ActorOperatorMode::Salvage => Some(OperatorMode::Salvage),
            ActorOperatorMode::Refuel => Some(OperatorMode::Refuel),
            ActorOperatorMode::Unspecified => None,
        }
    }
}

/// How the player is moving: walking, floating in space or sitting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locomotion {
    /// Walking or standing.
    OnFoot,
    /// Floating in space outside a ship.
    Eva,
    /// Sitting in a seat, for example a pilot seat or a turret.
    Seated,
}

impl FromProto for Locomotion {
    type Proto = ActorLocomotionState;
    fn from_known(proto: ActorLocomotionState) -> Option<Locomotion> {
        match proto {
            ActorLocomotionState::OnFoot => Some(Locomotion::OnFoot),
            ActorLocomotionState::Eva => Some(Locomotion::Eva),
            ActorLocomotionState::Seated => Some(Locomotion::Seated),
            ActorLocomotionState::Unspecified => None,
        }
    }
}

/// The job of the seat the player is sitting in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrewRole {
    /// Flying the vehicle.
    Pilot,
    /// Operating a gun or turret.
    Gunner,
    /// Any other seat on board.
    Crew,
}

impl FromProto for CrewRole {
    type Proto = ActorCrewRole;

    fn from_known(proto: ActorCrewRole) -> Option<CrewRole> {
        match proto {
            ActorCrewRole::Pilot => Some(CrewRole::Pilot),
            ActorCrewRole::Gunner => Some(CrewRole::Gunner),
            ActorCrewRole::Crew => Some(CrewRole::Crew),
            ActorCrewRole::Unspecified => None,
        }
    }
}

/// What kind of vehicle the player is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VehicleKind {
    /// A ship that can fly in space.
    Spaceship,
    /// A ground vehicle with wheels or tracks.
    Ground,
    /// A hover bike or other vehicle that floats just above the ground.
    Gravlev,
    /// A vehicle that moves on water.
    Boat,
}

impl FromProto for VehicleKind {
    type Proto = VehicleType;

    fn from_known(proto: VehicleType) -> Option<VehicleKind> {
        match proto {
            VehicleType::Spaceship => Some(VehicleKind::Spaceship),
            VehicleType::Ground => Some(VehicleKind::Ground),
            VehicleType::Gravlev => Some(VehicleKind::Gravlev),
            VehicleType::Boat => Some(VehicleKind::Boat),
            VehicleType::Unspecified => None,
        }
    }
}

/// Where a moving part such as the landing gear is in its travel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deployment {
    /// Fully up or stowed.
    Retracted,
    /// Moving down or out.
    Deploying,
    /// Fully down or out.
    Deployed,
    /// Moving back up or in.
    Retracting,
}

impl FromProto for Deployment {
    type Proto = VehicleComponentDeploymentState;
    fn from_known(proto: VehicleComponentDeploymentState) -> Option<Deployment> {
        match proto {
            VehicleComponentDeploymentState::Retracted => Some(Deployment::Retracted),
            VehicleComponentDeploymentState::Deploying => Some(Deployment::Deploying),
            VehicleComponentDeploymentState::Deployed => Some(Deployment::Deployed),
            VehicleComponentDeploymentState::Retracting => Some(Deployment::Retracting),
            VehicleComponentDeploymentState::Unspecified => None,
        }
    }
}

/// The quantum drive's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuantumState {
    /// The quantum drive is switched off.
    Off,
    /// Ready, but nothing is happening.
    Idle,
    /// Spooling up and lining up with the destination.
    Aligning,
    /// Jumping to the destination.
    Traveling,
    /// Cooling down after a jump.
    Cooldown,
}

impl FromProto for QuantumState {
    type Proto = QuantumTravelState;
    fn from_known(proto: QuantumTravelState) -> Option<QuantumState> {
        match proto {
            QuantumTravelState::Off => Some(QuantumState::Off),
            QuantumTravelState::Idle => Some(QuantumState::Idle),
            QuantumTravelState::Aligning => Some(QuantumState::Aligning),
            QuantumTravelState::Traveling => Some(QuantumState::Traveling),
            QuantumTravelState::Cooldown => Some(QuantumState::Cooldown),
            QuantumTravelState::Unspecified => None,
        }
    }
}

/// The ship's master mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MasterMode {
    /// Fast travel: shields and guns are down.
    Nav,
    /// Combat speeds, with shields and guns available.
    Scm,
    /// Running quiet.
    Stealth,
}

impl FromProto for MasterMode {
    type Proto = VehicleMasterMode;
    fn from_known(proto: VehicleMasterMode) -> Option<MasterMode> {
        match proto {
            VehicleMasterMode::Navigation => Some(MasterMode::Nav),
            VehicleMasterMode::Scm => Some(MasterMode::Scm),
            VehicleMasterMode::Stealth => Some(MasterMode::Stealth),
            VehicleMasterMode::Unspecified => None,
        }
    }
}

/// How bad a warning lamp is: 0 when it's off or nominal, 1 for minor, 2 for major.
fn lamp_level(value: i32) -> u8 {
    match AnnunciatorState::try_from(value) {
        Ok(AnnunciatorState::MinorFlashing | AnnunciatorState::MinorOn) => 1,
        Ok(AnnunciatorState::MajorFlashing | AnnunciatorState::MajorOn) => 2,
        _ => 0,
    }
}

/// The vehicle the player is in. Only exists while the game sends a vehicle sub-frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VehicleSnapshot {
    /// Display name, for example "Liberator". `None` when the game sends an empty name.
    pub name: Option<String>,
    /// What kind of vehicle it is.
    pub kind: Option<VehicleKind>,
    /// Resting on a surface. `false` when the game sends no flight data.
    pub is_landed: bool,
    /// Where the landing gear is. `None` when the vehicle has no gear data.
    pub gear: Option<Deployment>,
    /// Speed in m/s.
    pub speed: Option<f32>,
    /// Height above the terrain directly below, in m.
    pub radar_altitude: Option<f32>,
    /// Rate of climb (positive) or descent (negative), in m/s.
    pub vertical_speed: Option<f32>,
    /// `None` when the vehicle has no quantum drive data.
    pub quantum: Option<QuantumState>,
    /// Overall hull health from 0.0 (destroyed) to 1.0 (undamaged).
    pub health: Option<f32>,
    /// All shields together, from 0.0 to 1.0. `None` when the vehicle has no shields.
    pub shields: Option<f32>,
    /// The shield generators and emitters are both on.
    pub shields_powered: bool,
    /// The power plant is on.
    pub powered: bool,
    /// The master mode, for example SCM.
    pub master_mode: Option<MasterMode>,
    /// The ship has finished spooling into its master mode.
    pub master_spooled: bool,
    /// The HIT lamp: 0 when it's off, 1 for minor, 2 for major.
    pub hit_level: u8,
    /// The missile warning lamp is on.
    pub missile_warning: bool,
}

impl VehicleSnapshot {
    /// Copies the values DoreenOS needs out of the game's vehicle state.
    pub fn from_state(state: &VehicleState) -> VehicleSnapshot {
        let flight = state.flight.as_ref();
        let flight_state = flight.and_then(|flight| flight.state.as_ref());
        let instruments = flight.and_then(|flight| flight.instruments.as_ref());

        let power = state.power.as_ref();
        let master = state.master_mode.as_ref();
        let lamps = state.annunciators.as_ref();

        VehicleSnapshot {
            name: Some(state.name.clone()).filter(|name| !name.is_empty()),
            kind: VehicleKind::from_proto(state.r#type),
            is_landed: flight_state.is_some_and(|flight_state| flight_state.is_landed),
            gear: flight_state
                .and_then(|flight_state| flight_state.gear)
                .and_then(Deployment::from_proto),
            speed: instruments.map(|instruments| instruments.speed),
            radar_altitude: instruments.map(|instruments| instruments.radar_altitude),
            vertical_speed: instruments.map(|instruments| instruments.vertical_speed_indicator),
            quantum: state
                .quantum_travel
                .as_ref()
                .and_then(|quantum| QuantumState::from_proto(quantum.state)),
            health: state.health,
            shields: state.shields.as_ref().map(|shields| shields.level),
            shields_powered: power.is_some_and(|p| p.shield_generators && p.shield_emitters),
            powered: power.is_some_and(|p| p.powerplants),
            master_mode: master.and_then(|m| MasterMode::from_proto(m.mode)),
            master_spooled: master.is_some_and(|m| m.spooled),
            hit_level: lamps.map_or(0, |l| lamp_level(l.hit)),
            missile_warning: lamps.is_some_and(|l| lamp_level(l.misl) > 0),
        }
    }
}

/// Which screen the game is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameState {
    /// Main menu, before loading into the universe.
    FrontEnd,
    /// Loading into the universe.
    Loading,
    /// In the universe and playing.
    InGame,
}

impl FromProto for GameState {
    type Proto = ProtoGameState;
    fn from_known(proto: ProtoGameState) -> Option<GameState> {
        match proto {
            ProtoGameState::FrontEnd => Some(GameState::FrontEnd),
            ProtoGameState::Loading => Some(GameState::Loading),
            ProtoGameState::InGame => Some(GameState::InGame),
            ProtoGameState::Unspecified => None,
        }
    }
}

/// `current / max` as a ratio from 0.0 to 1.0, or `None` when `max` is not above zero.
fn gauge_ratio(gauge: &Gauge) -> Option<f32> {
    if gauge.max > 0.0 {
        Some((gauge.current / gauge.max).clamp(0.0, 1.0))
    } else {
        None
    }
}

/// Our own typed copy of one telemetry frame: only the values DoreenOS needs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    /// The frame's sequence number. It increases with every frame, so an unchanged
    /// value means the stream is frozen. `None` when the frame has no header.
    pub sequence: Option<u64>,
    /// Which screen the game is on: menu, loading or in the universe.
    pub game_state: Option<GameState>,
    /// The game menu is open over the universe. `false` when unknown.
    pub menu_open: bool,
    /// The player's health from 0.0 to 1.0.
    pub health: Option<f32>,
    /// The seat's mode, for example Flight or Mining. `None` when not seated.
    pub operator_mode: Option<OperatorMode>,
    /// Whether the player is walking, floating in space or sitting.
    pub locomotion: Option<Locomotion>,
    /// The job of the player's seat. `None` when not seated.
    pub crew_role: Option<CrewRole>,
    /// `None` when the player is not in a vehicle.
    pub vehicle: Option<VehicleSnapshot>,
    /// The frame has player data at all. It doesn't while the game is on the menu or loading.
    pub has_actor: bool,
    /// Recoil of the ship's guns from 0.0 to 1.0: above zero while they fire.
    pub gunfire: f32,
}

impl Snapshot {
    /// Reads one frame from the game and keeps only what DoreenOS needs.
    /// Anything the frame doesn't contain becomes `None`.
    pub fn from_frame(frame: &TelemetryStreamResponse) -> Snapshot {
        let actor_frame = frame.actor.as_ref();
        let actor_state = actor_frame.and_then(|actor| actor.state.as_ref());
        let game = frame.game.as_ref();

        let sequence = frame.header.as_ref().map(|header| header.sequence);
        let game_state = game.and_then(|game| GameState::from_proto(game.state));
        let menu_open = game.is_some_and(|game| game.menu_open);

        let health = actor_frame
            .and_then(|actor| actor.vitals.as_ref())
            .and_then(|vitals| vitals.health.as_ref())
            .and_then(gauge_ratio);

        let operator_mode = actor_state
            .and_then(|state| state.operator_mode)
            .and_then(OperatorMode::from_proto);

        let locomotion = actor_state
            .map(|state| state.locomotion)
            .and_then(Locomotion::from_proto);

        let crew_role = actor_state
            .map(|state| state.crew_role)
            .and_then(CrewRole::from_proto);

        let vehicle = frame
            .vehicle
            .as_ref()
            .and_then(|vehicle| vehicle.state.as_ref())
            .map(VehicleSnapshot::from_state);

        Snapshot {
            sequence,
            game_state,
            menu_open,
            health,
            operator_mode,
            locomotion,
            crew_role,
            vehicle,
            has_actor: actor_frame.is_some(),
            gunfire: frame.force_feedback.as_ref().map_or(0.0, |f| f.gunfire),
        }
    }
}

#[cfg(test)]
mod tests;
