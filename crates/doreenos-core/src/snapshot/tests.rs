use super::*;
use sc_telemetry_proto::v1::{
    ActorFrame, ActorState, ActorVitals, FrameHeader, GameFrame, VehicleFlight,
    VehicleFlightInstruments, VehicleFlightState, VehicleFrame, VehicleQuantumTravel,
};

/// The ship name of a snapshot, or `None` when there is no vehicle or no name.
fn ship_name(snapshot: &Snapshot) -> Option<&str> {
    snapshot.vehicle.as_ref()?.name.as_deref()
}

/// Builds a frame that has only an operator mode and a ship name.
fn frame_with(mode: Option<i32>, ship: &str) -> TelemetryStreamResponse {
    TelemetryStreamResponse {
        actor: Some(ActorFrame {
            state: Some(ActorState {
                operator_mode: mode,
                ..ActorState::default()
            }),
            ..ActorFrame::default()
        }),
        vehicle: Some(VehicleFrame {
            state: Some(VehicleState {
                name: ship.to_owned(),
                ..VehicleState::default()
            }),
        }),
        ..TelemetryStreamResponse::default()
    }
}

#[test]
fn empty_frame_gives_empty_snapshot() {
    let snapshot = Snapshot::from_frame(&TelemetryStreamResponse::default());

    assert_eq!(snapshot.operator_mode, None);
    assert_eq!(snapshot.vehicle, None);
    assert_eq!(snapshot.sequence, None);
    assert_eq!(snapshot.game_state, None);
    assert!(!snapshot.menu_open);
    assert_eq!(snapshot.health, None);
    assert!(!snapshot.has_actor);
}

#[test]
fn flight_mode_and_ship_name_are_read() {
    let frame = frame_with(Some(ActorOperatorMode::Flight as i32), "Liberator");

    let snapshot = Snapshot::from_frame(&frame);

    assert_eq!(snapshot.operator_mode, Some(OperatorMode::Flight));
    assert_eq!(ship_name(&snapshot), Some("Liberator"));
}

#[test]
fn empty_ship_name_is_none() {
    let frame = frame_with(Some(ActorOperatorMode::Flight as i32), "");

    let snapshot = Snapshot::from_frame(&frame);

    // Still in a vehicle, just without a name.
    assert!(snapshot.vehicle.is_some());
    assert_eq!(ship_name(&snapshot), None);
}

#[test]
fn no_vehicle_sub_frame_means_no_ship() {
    // On foot: the game sends no vehicle sub-frame at all.
    let frame = TelemetryStreamResponse {
        vehicle: None,
        ..frame_with(None, "Liberator")
    };

    assert_eq!(Snapshot::from_frame(&frame).vehicle, None);
}

#[test]
fn unspecified_mode_is_none() {
    let frame = frame_with(Some(ActorOperatorMode::Unspecified as i32), "Liberator");

    assert_eq!(Snapshot::from_frame(&frame).operator_mode, None);
}

#[test]
fn unknown_mode_number_is_none() {
    // A newer game patch could send a value this SDK doesn't know yet.
    let frame = frame_with(Some(99), "Liberator");

    assert_eq!(Snapshot::from_frame(&frame).operator_mode, None);
}

#[test]
fn every_game_mode_maps_to_our_mode() {
    let cases = [
        (ActorOperatorMode::Inactive, OperatorMode::Inactive),
        (ActorOperatorMode::Flight, OperatorMode::Flight),
        (ActorOperatorMode::Combat, OperatorMode::Combat),
        (ActorOperatorMode::Turret, OperatorMode::Turret),
        (ActorOperatorMode::Missile, OperatorMode::Missile),
        (ActorOperatorMode::Scanning, OperatorMode::Scanning),
        (ActorOperatorMode::Mining, OperatorMode::Mining),
        (
            ActorOperatorMode::QuantumNavigation,
            OperatorMode::QuantumNavigation,
        ),
        (ActorOperatorMode::Refuel, OperatorMode::Refuel),
        (ActorOperatorMode::Salvage, OperatorMode::Salvage),
    ];

    for (game, ours) in cases {
        assert_eq!(
            OperatorMode::from_proto(game as i32),
            Some(ours),
            "game mode {game:?}"
        );
    }
}

/// Builds a frame whose actor has only a locomotion state and a crew role.
fn frame_with_actor(
    locomotion: ActorLocomotionState,
    crew_role: ActorCrewRole,
) -> TelemetryStreamResponse {
    TelemetryStreamResponse {
        actor: Some(ActorFrame {
            state: Some(ActorState {
                locomotion: locomotion as i32,
                crew_role: crew_role as i32,
                ..ActorState::default()
            }),
            ..ActorFrame::default()
        }),
        ..TelemetryStreamResponse::default()
    }
}

#[test]
fn seated_pilot_is_read() {
    let frame = frame_with_actor(ActorLocomotionState::Seated, ActorCrewRole::Pilot);

    let snapshot = Snapshot::from_frame(&frame);

    assert_eq!(snapshot.locomotion, Some(Locomotion::Seated));
    assert_eq!(snapshot.crew_role, Some(CrewRole::Pilot));
}

#[test]
fn eva_without_a_seat_has_no_crew_role() {
    let frame = frame_with_actor(ActorLocomotionState::Eva, ActorCrewRole::Unspecified);

    let snapshot = Snapshot::from_frame(&frame);

    assert_eq!(snapshot.locomotion, Some(Locomotion::Eva));
    assert_eq!(snapshot.crew_role, None);
}

#[test]
fn unspecified_locomotion_is_none() {
    let frame = frame_with_actor(ActorLocomotionState::Unspecified, ActorCrewRole::Gunner);

    let snapshot = Snapshot::from_frame(&frame);

    assert_eq!(snapshot.locomotion, None);
    assert_eq!(snapshot.crew_role, Some(CrewRole::Gunner));
}

#[test]
fn unknown_locomotion_and_crew_numbers_are_none() {
    let mut frame = frame_with_actor(ActorLocomotionState::Seated, ActorCrewRole::Pilot);
    if let Some(state) = frame.actor.as_mut().and_then(|actor| actor.state.as_mut()) {
        state.locomotion = 42;
        state.crew_role = 42;
    }

    let snapshot = Snapshot::from_frame(&frame);

    assert_eq!(snapshot.locomotion, None);
    assert_eq!(snapshot.crew_role, None);
}

#[test]
fn every_game_locomotion_and_crew_role_maps() {
    let locomotions = [
        (ActorLocomotionState::OnFoot, Locomotion::OnFoot),
        (ActorLocomotionState::Eva, Locomotion::Eva),
        (ActorLocomotionState::Seated, Locomotion::Seated),
    ];
    for (game, ours) in locomotions {
        assert_eq!(
            Locomotion::from_proto(game as i32),
            Some(ours),
            "locomotion {game:?}"
        );
    }

    let roles = [
        (ActorCrewRole::Pilot, CrewRole::Pilot),
        (ActorCrewRole::Gunner, CrewRole::Gunner),
        (ActorCrewRole::Crew, CrewRole::Crew),
    ];
    for (game, ours) in roles {
        assert_eq!(
            CrewRole::from_proto(game as i32),
            Some(ours),
            "crew role {game:?}"
        );
    }
}

/// A spaceship in flight: gear up, 120 m/s, 800 m above the ground, quantum drive idle.
fn ship_state() -> VehicleState {
    VehicleState {
        name: "Liberator".to_owned(),
        r#type: VehicleType::Spaceship as i32,
        flight: Some(VehicleFlight {
            state: Some(VehicleFlightState {
                is_landed: false,
                gear: Some(VehicleComponentDeploymentState::Retracted as i32),
                ..VehicleFlightState::default()
            }),
            instruments: Some(VehicleFlightInstruments {
                speed: 120.0,
                radar_altitude: 800.0,
                vertical_speed_indicator: -4.5,
                ..VehicleFlightInstruments::default()
            }),
            ..VehicleFlight::default()
        }),
        quantum_travel: Some(VehicleQuantumTravel {
            state: QuantumTravelState::Idle as i32,
            ..VehicleQuantumTravel::default()
        }),
        health: Some(0.75),
        ..VehicleState::default()
    }
}

#[test]
fn ship_in_flight_is_read() {
    let vehicle = VehicleSnapshot::from_state(&ship_state());

    assert_eq!(vehicle.name.as_deref(), Some("Liberator"));
    assert_eq!(vehicle.kind, Some(VehicleKind::Spaceship));
    assert!(!vehicle.is_landed);
    assert_eq!(vehicle.gear, Some(Deployment::Retracted));
    assert_eq!(vehicle.speed, Some(120.0));
    assert_eq!(vehicle.radar_altitude, Some(800.0));
    assert_eq!(vehicle.vertical_speed, Some(-4.5));
    assert_eq!(vehicle.quantum, Some(QuantumState::Idle));
    assert_eq!(vehicle.health, Some(0.75));
}

#[test]
fn landed_with_gear_down_is_read() {
    let mut state = ship_state();
    if let Some(flight_state) = state
        .flight
        .as_mut()
        .and_then(|flight| flight.state.as_mut())
    {
        flight_state.is_landed = true;
        flight_state.gear = Some(VehicleComponentDeploymentState::Deployed as i32);
    }

    let vehicle = VehicleSnapshot::from_state(&state);

    assert!(vehicle.is_landed);
    assert_eq!(vehicle.gear, Some(Deployment::Deployed));
}

#[test]
fn no_flight_data_means_unknown_values_and_not_landed() {
    // A vehicle state with only a name, as a ground vehicle might send.
    let state = VehicleState {
        name: "Cyclone".to_owned(),
        ..VehicleState::default()
    };

    let vehicle = VehicleSnapshot::from_state(&state);

    assert!(!vehicle.is_landed);
    assert_eq!(vehicle.gear, None);
    assert_eq!(vehicle.speed, None);
    assert_eq!(vehicle.radar_altitude, None);
    assert_eq!(vehicle.vertical_speed, None);
    assert_eq!(vehicle.quantum, None);
    assert_eq!(vehicle.kind, None);
}

#[test]
fn unknown_gear_and_quantum_numbers_are_none() {
    let mut state = ship_state();
    if let Some(flight_state) = state
        .flight
        .as_mut()
        .and_then(|flight| flight.state.as_mut())
    {
        flight_state.gear = Some(77);
    }
    if let Some(quantum) = state.quantum_travel.as_mut() {
        quantum.state = 77;
    }

    let vehicle = VehicleSnapshot::from_state(&state);

    assert_eq!(vehicle.gear, None);
    assert_eq!(vehicle.quantum, None);
}

#[test]
fn vehicle_sub_frame_reaches_the_snapshot() {
    let frame = TelemetryStreamResponse {
        vehicle: Some(VehicleFrame {
            state: Some(ship_state()),
        }),
        ..TelemetryStreamResponse::default()
    };

    let snapshot = Snapshot::from_frame(&frame);

    assert_eq!(
        snapshot.vehicle,
        Some(VehicleSnapshot::from_state(&ship_state()))
    );
}

#[test]
fn every_vehicle_kind_deployment_and_quantum_state_maps() {
    let kinds = [
        (VehicleType::Spaceship, VehicleKind::Spaceship),
        (VehicleType::Ground, VehicleKind::Ground),
        (VehicleType::Gravlev, VehicleKind::Gravlev),
        (VehicleType::Boat, VehicleKind::Boat),
    ];
    for (game, ours) in kinds {
        assert_eq!(
            VehicleKind::from_proto(game as i32),
            Some(ours),
            "vehicle type {game:?}"
        );
    }

    let deployments = [
        (
            VehicleComponentDeploymentState::Retracted,
            Deployment::Retracted,
        ),
        (
            VehicleComponentDeploymentState::Deploying,
            Deployment::Deploying,
        ),
        (
            VehicleComponentDeploymentState::Deployed,
            Deployment::Deployed,
        ),
        (
            VehicleComponentDeploymentState::Retracting,
            Deployment::Retracting,
        ),
    ];
    for (game, ours) in deployments {
        assert_eq!(
            Deployment::from_proto(game as i32),
            Some(ours),
            "deployment {game:?}"
        );
    }

    let quantum_states = [
        (QuantumTravelState::Off, QuantumState::Off),
        (QuantumTravelState::Idle, QuantumState::Idle),
        (QuantumTravelState::Aligning, QuantumState::Aligning),
        (QuantumTravelState::Traveling, QuantumState::Traveling),
        (QuantumTravelState::Cooldown, QuantumState::Cooldown),
    ];
    for (game, ours) in quantum_states {
        assert_eq!(
            QuantumState::from_proto(game as i32),
            Some(ours),
            "quantum {game:?}"
        );
    }

    // 0 is UNSPECIFIED in every game enum: it must mean "unknown".
    assert_eq!(VehicleKind::from_proto(0), None);
    assert_eq!(Deployment::from_proto(0), None);
    assert_eq!(QuantumState::from_proto(0), None);
}

/// A frame with a header, a game sub-frame and the player's health gauge.
fn game_frame(state: ProtoGameState, menu_open: bool, health: Gauge) -> TelemetryStreamResponse {
    TelemetryStreamResponse {
        header: Some(FrameHeader {
            sequence: 4711,
            ..FrameHeader::default()
        }),
        game: Some(GameFrame {
            state: state as i32,
            menu_open,
            ..GameFrame::default()
        }),
        actor: Some(ActorFrame {
            vitals: Some(ActorVitals {
                health: Some(health),
                ..ActorVitals::default()
            }),
            ..ActorFrame::default()
        }),
        ..TelemetryStreamResponse::default()
    }
}

fn gauge(current: f32, max: f32) -> Gauge {
    Gauge { current, max }
}

#[test]
fn game_state_menu_sequence_and_health_are_read() {
    let frame = game_frame(ProtoGameState::InGame, true, gauge(80.0, 100.0));

    let snapshot = Snapshot::from_frame(&frame);

    assert_eq!(snapshot.sequence, Some(4711));
    assert_eq!(snapshot.game_state, Some(GameState::InGame));
    assert!(snapshot.menu_open);
    assert_eq!(snapshot.health, Some(0.8));
}

#[test]
fn health_with_zero_max_is_none() {
    // Dividing by zero would give NaN or infinity, so we treat it as "no data".
    let frame = game_frame(ProtoGameState::InGame, false, gauge(50.0, 0.0));

    assert_eq!(Snapshot::from_frame(&frame).health, None);
}

#[test]
fn health_is_clamped_to_one() {
    let frame = game_frame(ProtoGameState::InGame, false, gauge(150.0, 100.0));

    assert_eq!(Snapshot::from_frame(&frame).health, Some(1.0));
}

#[test]
fn every_game_state_maps() {
    let cases = [
        (ProtoGameState::FrontEnd, GameState::FrontEnd),
        (ProtoGameState::Loading, GameState::Loading),
        (ProtoGameState::InGame, GameState::InGame),
    ];
    for (game, ours) in cases {
        assert_eq!(
            GameState::from_proto(game as i32),
            Some(ours),
            "game state {game:?}"
        );
    }
    assert_eq!(GameState::from_proto(0), None);
    assert_eq!(GameState::from_proto(99), None);
}
