use super::*;
use std::time::Duration;

/// A snapshot of a player who is in the universe, with nothing else set.
fn in_game() -> Snapshot {
    Snapshot {
        has_actor: true,
        game_state: Some(GameState::InGame),
        ..Snapshot::default()
    }
}

/// Classifies a snapshot while connected and alive.
fn classify_connected(snapshot: &Snapshot) -> Context {
    let input = ResolverInput {
        connection: Connection::Connected,
        downed: false,
        snapshot,
    };
    classify(&input, Context::Offline, false)
}

#[test]
fn not_connected_is_offline() {
    let snapshot = in_game();
    let input = ResolverInput {
        connection: Connection::NotConnected,
        downed: true,
        snapshot: &snapshot,
    };

    assert_eq!(classify(&input, Context::Flight, false), Context::Offline);
}

#[test]
fn front_end_and_loading_are_not_in_game() {
    for state in [GameState::FrontEnd, GameState::Loading] {
        let snapshot = Snapshot {
            game_state: Some(state),
            ..in_game()
        };

        assert_eq!(
            classify_connected(&snapshot),
            Context::NotInGame,
            "game state {state:?}"
        );
    }
}

#[test]
fn no_player_in_the_frame_is_not_in_game() {
    let snapshot = Snapshot {
        has_actor: false,
        ..in_game()
    };

    assert_eq!(classify_connected(&snapshot), Context::NotInGame);
}

#[test]
fn downed_beats_on_foot_and_seat_modes() {
    let snapshot = Snapshot {
        locomotion: Some(Locomotion::Seated),
        operator_mode: Some(OperatorMode::Mining),
        ..in_game()
    };
    let input = ResolverInput {
        connection: Connection::Connected,
        downed: true,
        snapshot: &snapshot,
    };

    assert_eq!(classify(&input, Context::Mining, false), Context::Downed);
}

#[test]
fn not_in_game_beats_downed() {
    let snapshot = Snapshot {
        game_state: Some(GameState::Loading),
        ..in_game()
    };
    let input = ResolverInput {
        connection: Connection::Connected,
        downed: true,
        snapshot: &snapshot,
    };

    assert_eq!(classify(&input, Context::Downed, false), Context::NotInGame);
}

#[test]
fn on_foot_is_on_foot() {
    let snapshot = Snapshot {
        locomotion: Some(Locomotion::OnFoot),
        ..in_game()
    };

    assert_eq!(classify_connected(&snapshot), Context::OnFoot);
}

#[test]
fn eva_is_eva() {
    let snapshot = Snapshot {
        locomotion: Some(Locomotion::Eva),
        ..in_game()
    };

    assert_eq!(classify_connected(&snapshot), Context::Eva);
}

/// A seated player in the given mode.
fn seated(mode: Option<OperatorMode>) -> Snapshot {
    Snapshot {
        locomotion: Some(Locomotion::Seated),
        operator_mode: mode,
        ..in_game()
    }
}

/// A vehicle whose quantum drive is in the given state.
fn vehicle_with_quantum(state: QuantumState) -> Option<VehicleSnapshot> {
    Some(VehicleSnapshot {
        quantum: Some(state),
        ..VehicleSnapshot::default()
    })
}

#[test]
fn busy_quantum_drive_is_quantum() {
    for state in [
        QuantumState::Aligning,
        QuantumState::Traveling,
        QuantumState::Cooldown,
    ] {
        let snapshot = Snapshot {
            vehicle: vehicle_with_quantum(state),
            ..seated(Some(OperatorMode::Flight))
        };

        assert_eq!(
            classify_connected(&snapshot),
            Context::Quantum,
            "quantum state {state:?}"
        );
    }
}

#[test]
fn idle_quantum_drive_is_not_quantum() {
    for state in [QuantumState::Idle, QuantumState::Off] {
        let snapshot = Snapshot {
            vehicle: vehicle_with_quantum(state),
            ..seated(Some(OperatorMode::Flight))
        };

        assert_eq!(
            classify_connected(&snapshot),
            Context::Flight,
            "quantum state {state:?}"
        );
    }
}

#[test]
fn quantum_navigation_mode_is_quantum() {
    let snapshot = seated(Some(OperatorMode::QuantumNavigation));

    assert_eq!(classify_connected(&snapshot), Context::Quantum);
}

#[test]
fn quantum_needs_a_seat() {
    // The drive is traveling, but the game doesn't say the player is seated.
    let snapshot = Snapshot {
        locomotion: None,
        vehicle: vehicle_with_quantum(QuantumState::Traveling),
        ..in_game()
    };

    assert_ne!(classify_connected(&snapshot), Context::Quantum);
}

#[test]
fn gunner_seat_is_turret() {
    let snapshot = Snapshot {
        crew_role: Some(CrewRole::Gunner),
        ..seated(None)
    };

    assert_eq!(classify_connected(&snapshot), Context::Turret);
}

#[test]
fn turret_mode_is_turret() {
    let snapshot = Snapshot {
        crew_role: Some(CrewRole::Pilot),
        ..seated(Some(OperatorMode::Turret))
    };

    assert_eq!(classify_connected(&snapshot), Context::Turret);
}

#[test]
fn mining_salvage_and_refuel_seats_keep_the_flight_pages() {
    for mode in [
        OperatorMode::Mining,
        OperatorMode::Salvage,
        OperatorMode::Refuel,
    ] {
        let snapshot = Snapshot {
            operator_mode: Some(mode),
            ..pilot_in(flying(2000.0, 0.0))
        };
        assert_eq!(classify_connected(&snapshot), Context::Flight, "{mode:?}");
    }
}

#[test]
fn the_guns_mode_alone_is_not_combat() {
    let cases = [
        (OperatorMode::Combat, Context::Flight),
        (OperatorMode::Missile, Context::Flight),
        (OperatorMode::Scanning, Context::Scanning),
    ];

    for (mode, context) in cases {
        let snapshot = seated(Some(mode));

        assert_eq!(
            classify_connected(&snapshot),
            context,
            "operator mode {mode:?}"
        );
    }
}

#[test]
fn a_fight_shows_combat_in_any_seat_mode_but_missiles() {
    let cases = [
        (OperatorMode::Flight, Context::Combat),
        (OperatorMode::Combat, Context::Combat),
        (OperatorMode::Scanning, Context::Combat),
        (OperatorMode::Missile, Context::Missiles),
    ];
    for (mode, context) in cases {
        let snapshot = Snapshot {
            operator_mode: Some(mode),
            ..pilot_in(flying(2000.0, 200.0))
        };
        assert_eq!(classify_fighting(&snapshot), context, "{mode:?}");
    }
}

#[test]
fn a_fight_beats_approach_but_not_landed_turret_or_crew() {
    let approach = pilot_in(flying(120.0, 30.0));
    assert_eq!(classify_connected(&approach), Context::Approach);
    assert_eq!(classify_fighting(&approach), Context::Combat);

    let landed = pilot_in(VehicleSnapshot {
        is_landed: true,
        ..flying(0.0, 0.0)
    });
    assert_eq!(classify_fighting(&landed), Context::Landed);

    for (role, page) in [
        (CrewRole::Gunner, Context::Turret),
        (CrewRole::Crew, Context::Crew),
    ] {
        let snapshot = Snapshot {
            crew_role: Some(role),
            ..seated(None)
        };
        assert_eq!(classify_fighting(&snapshot), page, "{role:?}");
    }
}

#[test]
fn quantum_beats_combat() {
    let snapshot = Snapshot {
        vehicle: vehicle_with_quantum(QuantumState::Traveling),
        ..seated(Some(OperatorMode::Combat))
    };

    assert_eq!(classify_fighting(&snapshot), Context::Quantum);
}

/// Classifies a snapshot while connected and alive, with `current` on screen.
fn classify_from(snapshot: &Snapshot, current: Context) -> Context {
    let input = ResolverInput {
        connection: Connection::Connected,
        downed: false,
        snapshot,
    };
    classify(&input, current, false)
}

/// Classifies a snapshot while connected, alive and in a fight.
fn classify_fighting(snapshot: &Snapshot) -> Context {
    let input = ResolverInput {
        connection: Connection::Connected,
        downed: false,
        snapshot,
    };
    classify(&input, Context::Flight, true)
}

/// A vehicle with the gear up, flying at the given radar altitude (m) and speed (m/s).
fn flying(altitude: f32, speed: f32) -> VehicleSnapshot {
    VehicleSnapshot {
        gear: Some(Deployment::Retracted),
        radar_altitude: Some(altitude),
        speed: Some(speed),
        ..VehicleSnapshot::default()
    }
}

/// The pilot of the given vehicle, in Flight mode.
fn pilot_in(vehicle: VehicleSnapshot) -> Snapshot {
    Snapshot {
        crew_role: Some(CrewRole::Pilot),
        vehicle: Some(vehicle),
        ..seated(Some(OperatorMode::Flight))
    }
}

// --- Landed ---

#[test]
fn landed_pilot_is_landed() {
    let vehicle = VehicleSnapshot {
        is_landed: true,
        ..flying(0.0, 0.0)
    };

    assert_eq!(classify_connected(&pilot_in(vehicle)), Context::Landed);
}

#[test]
fn landed_and_approach_beat_the_guns_mode() {
    // Pilots often sit in the guns mode all the time.
    let landed = Snapshot {
        operator_mode: Some(OperatorMode::Combat),
        ..pilot_in(VehicleSnapshot {
            is_landed: true,
            ..flying(0.0, 0.0)
        })
    };
    assert_eq!(classify_connected(&landed), Context::Landed);

    let approach = Snapshot {
        operator_mode: Some(OperatorMode::Combat),
        ..pilot_in(flying(120.0, 30.0))
    };
    assert_eq!(classify_connected(&approach), Context::Approach);
}

#[test]
fn slow_in_space_is_not_an_approach() {
    // Space reads a radar altitude of 0: no ground.
    let snapshot = Snapshot {
        operator_mode: Some(OperatorMode::Combat),
        ..pilot_in(flying(0.0, 30.0))
    };
    assert_eq!(classify_connected(&snapshot), Context::Flight);
}

#[test]
fn landed_pilot_in_inactive_mode_is_landed() {
    // Pre-flight: powered down on the pad.
    let snapshot = Snapshot {
        operator_mode: Some(OperatorMode::Inactive),
        ..pilot_in(VehicleSnapshot {
            is_landed: true,
            ..VehicleSnapshot::default()
        })
    };

    assert_eq!(classify_connected(&snapshot), Context::Landed);
}

#[test]
fn landed_gunner_stays_on_turret() {
    let snapshot = Snapshot {
        crew_role: Some(CrewRole::Gunner),
        ..pilot_in(VehicleSnapshot {
            is_landed: true,
            ..VehicleSnapshot::default()
        })
    };

    assert_eq!(classify_connected(&snapshot), Context::Turret);
}

// --- Approach: entering ---

#[test]
fn gear_deploying_or_deployed_enters_approach() {
    for gear in [Deployment::Deploying, Deployment::Deployed] {
        let vehicle = VehicleSnapshot {
            gear: Some(gear),
            ..flying(2000.0, 200.0)
        };

        assert_eq!(
            classify_connected(&pilot_in(vehicle)),
            Context::Approach,
            "gear {gear:?}"
        );
    }
}

#[test]
fn low_and_slow_enters_approach() {
    assert_eq!(
        classify_connected(&pilot_in(flying(249.0, 59.0))),
        Context::Approach
    );
}

#[test]
fn low_but_fast_is_flight() {
    assert_eq!(
        classify_connected(&pilot_in(flying(249.0, 61.0))),
        Context::Flight
    );
}

#[test]
fn slow_but_high_is_flight() {
    assert_eq!(
        classify_connected(&pilot_in(flying(251.0, 59.0))),
        Context::Flight
    );
}

// --- Approach: leaving (hysteresis) ---

#[test]
fn inside_the_band_stays_on_approach() {
    // 300 m and 100 m/s would not enter Approach, but they don't leave it either.
    let snapshot = pilot_in(flying(300.0, 100.0));

    assert_eq!(classify_connected(&snapshot), Context::Flight);
    assert_eq!(
        classify_from(&snapshot, Context::Approach),
        Context::Approach
    );
}

#[test]
fn climbing_above_400_m_with_gear_up_leaves_approach() {
    let snapshot = pilot_in(flying(401.0, 50.0));

    assert_eq!(classify_from(&snapshot, Context::Approach), Context::Flight);
}

#[test]
fn speeding_above_120_m_s_with_gear_up_leaves_approach() {
    let snapshot = pilot_in(flying(100.0, 121.0));

    assert_eq!(classify_from(&snapshot, Context::Approach), Context::Flight);
}

#[test]
fn gear_down_keeps_approach_even_high_and_fast() {
    let vehicle = VehicleSnapshot {
        gear: Some(Deployment::Deployed),
        ..flying(500.0, 150.0)
    };

    assert_eq!(
        classify_from(&pilot_in(vehicle), Context::Approach),
        Context::Approach
    );
}

// --- Missing data, Flight and Crew ---

#[test]
fn pilot_with_no_flight_data_is_flight() {
    let snapshot = pilot_in(VehicleSnapshot::default());

    assert_eq!(classify_connected(&snapshot), Context::Flight);
}

#[test]
fn crew_seat_with_no_mode_is_crew() {
    let snapshot = Snapshot {
        crew_role: Some(CrewRole::Crew),
        ..seated(None)
    };

    assert_eq!(classify_connected(&snapshot), Context::Crew);
}

#[test]
fn seated_with_a_flight_mode_is_not_crew() {
    // Crew is only for seats with no operator mode, even when the role is unknown.
    let snapshot = seated(Some(OperatorMode::Flight));

    assert_eq!(classify_connected(&snapshot), Context::Flight);
}

// --- ModeResolver: debounce ---

/// An input that is connected and alive, around the given snapshot.
fn input(snapshot: &Snapshot) -> ResolverInput<'_> {
    ResolverInput {
        connection: Connection::Connected,
        downed: false,
        snapshot,
    }
}

/// A resolver that already shows Flight at `start`.
fn flying_resolver(start: Instant) -> ModeResolver {
    let mut resolver = ModeResolver::default();
    let flight = pilot_in(flying(2000.0, 200.0));
    assert_eq!(resolver.update(&input(&flight), start), Context::Flight);
    resolver
}

/// A seat mode with its own page (Scanning), for the switching tests.
fn scanning() -> Snapshot {
    Snapshot {
        operator_mode: Some(OperatorMode::Scanning),
        ..pilot_in(flying(2000.0, 0.0))
    }
}

#[test]
fn new_resolver_starts_offline() {
    assert_eq!(ModeResolver::default().current(), Context::Offline);
}

#[test]
fn immediate_contexts_switch_at_once() {
    let start = Instant::now();
    let mut resolver = ModeResolver::default();
    let loading = Snapshot {
        game_state: Some(GameState::Loading),
        ..in_game()
    };

    assert_eq!(resolver.update(&input(&loading), start), Context::NotInGame);
    assert_eq!(resolver.current(), Context::NotInGame);
}

#[test]
fn on_foot_waits_500_ms() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut resolver = flying_resolver(start);
    let walking = Snapshot {
        locomotion: Some(Locomotion::OnFoot),
        ..in_game()
    };

    assert_eq!(resolver.update(&input(&walking), at(0)), Context::Flight);
    assert_eq!(resolver.update(&input(&walking), at(499)), Context::Flight);
    assert_eq!(resolver.update(&input(&walking), at(500)), Context::OnFoot);
}

#[test]
fn seat_mode_waits_300_ms() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut resolver = flying_resolver(start);

    assert_eq!(resolver.update(&input(&scanning()), at(0)), Context::Flight);
    assert_eq!(
        resolver.update(&input(&scanning()), at(299)),
        Context::Flight
    );
    assert_eq!(
        resolver.update(&input(&scanning()), at(300)),
        Context::Scanning
    );
}

#[test]
fn flicker_back_cancels_the_switch() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut resolver = flying_resolver(start);
    let flight = pilot_in(flying(2000.0, 200.0));

    // Scanning for 200 ms, then back to Flight: the switch is cancelled.
    resolver.update(&input(&scanning()), at(0));
    resolver.update(&input(&scanning()), at(200));
    assert_eq!(resolver.update(&input(&flight), at(250)), Context::Flight);

    // Scanning again from 300 ms: the timer starts over.
    resolver.update(&input(&scanning()), at(300));
    assert_eq!(
        resolver.update(&input(&scanning()), at(550)),
        Context::Flight
    );
    assert_eq!(
        resolver.update(&input(&scanning()), at(600)),
        Context::Scanning
    );
}

#[test]
fn a_different_candidate_restarts_the_timer() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut resolver = flying_resolver(start);
    let landed = pilot_in(VehicleSnapshot {
        is_landed: true,
        ..flying(0.0, 0.0)
    });

    // Scanning for 200 ms, then Landed: Landed needs its own full second.
    resolver.update(&input(&scanning()), at(0));
    resolver.update(&input(&landed), at(200));
    assert_eq!(resolver.update(&input(&landed), at(1100)), Context::Flight);
    assert_eq!(resolver.update(&input(&landed), at(1200)), Context::Landed);
}

#[test]
fn offline_switches_at_once_from_any_page() {
    let start = Instant::now();
    let mut resolver = flying_resolver(start);
    let snapshot = in_game();
    let lost = ResolverInput {
        connection: Connection::NotConnected,
        downed: false,
        snapshot: &snapshot,
    };

    assert_eq!(resolver.update(&lost, start), Context::Offline);
}

// --- Quantum exit delay and the pin ---

/// A seated pilot whose quantum drive is in the given state.
fn pilot_with_quantum(state: QuantumState) -> Snapshot {
    pilot_in(VehicleSnapshot {
        quantum: Some(state),
        ..flying(2000.0, 200.0)
    })
}

#[test]
fn quantum_page_holds_3_s_after_the_jump() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut resolver = flying_resolver(start);
    let traveling = pilot_with_quantum(QuantumState::Traveling);
    let idle = pilot_with_quantum(QuantumState::Idle);

    assert_eq!(resolver.update(&input(&traveling), at(0)), Context::Quantum);

    // The jump ends at 10 s; the Quantum page stays for 3 more seconds.
    assert_eq!(resolver.update(&input(&idle), at(10_000)), Context::Quantum);
    assert_eq!(resolver.update(&input(&idle), at(12_999)), Context::Quantum);
    assert_eq!(resolver.update(&input(&idle), at(13_000)), Context::Flight);
}

#[test]
fn losing_the_game_during_quantum_is_immediate() {
    let start = Instant::now();
    let mut resolver = flying_resolver(start);
    let traveling = pilot_with_quantum(QuantumState::Traveling);
    resolver.update(&input(&traveling), start);
    let lost = ResolverInput {
        connection: Connection::NotConnected,
        downed: false,
        snapshot: &traveling,
    };

    assert_eq!(resolver.update(&lost, start), Context::Offline);
}

#[test]
fn pinned_page_shows_instead_of_auto() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut resolver = flying_resolver(start);
    let flight = pilot_in(flying(2000.0, 200.0));

    resolver.pin(Context::Mining);

    assert_eq!(resolver.shown(), Context::Mining);
    assert_eq!(resolver.current(), Context::Flight);
    // `update` must return the page to draw, also when nothing changed.
    assert_eq!(resolver.update(&input(&flight), at(100)), Context::Mining);
}

#[test]
fn any_page_can_be_pinned() {
    let start = Instant::now();
    let mut resolver = flying_resolver(start);

    resolver.pin(Context::Approach);

    assert_eq!(resolver.shown(), Context::Approach);
}

#[test]
fn auto_keeps_tracking_under_a_pin() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut resolver = flying_resolver(start);
    let landed = pilot_in(VehicleSnapshot {
        is_landed: true,
        ..VehicleSnapshot::default()
    });

    resolver.pin(Context::Mining);
    resolver.update(&input(&landed), at(0));
    let drawn = resolver.update(&input(&landed), at(1000));

    assert_eq!(resolver.current(), Context::Landed);
    assert_eq!(drawn, Context::Mining);
}

#[test]
fn urgent_page_beats_the_pin_and_the_pin_returns() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut resolver = flying_resolver(start);
    let flight = pilot_in(flying(2000.0, 200.0));
    let lost = ResolverInput {
        connection: Connection::NotConnected,
        downed: false,
        snapshot: &flight,
    };

    resolver.pin(Context::Mining);

    assert_eq!(resolver.update(&lost, at(100)), Context::Offline);
    assert_eq!(resolver.update(&input(&flight), at(200)), Context::Mining);
}

#[test]
fn unpin_returns_to_auto() {
    let start = Instant::now();
    let mut resolver = flying_resolver(start);

    resolver.pin(Context::Mining);
    resolver.unpin();

    assert_eq!(resolver.shown(), Context::Flight);
}

#[test]
fn leaving_the_seat_clears_the_pin() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut resolver = flying_resolver(start);
    let walking = Snapshot {
        locomotion: Some(Locomotion::OnFoot),
        ..in_game()
    };

    resolver.pin(Context::Mining);
    resolver.update(&input(&walking), at(0));

    assert_eq!(resolver.update(&input(&walking), at(500)), Context::OnFoot);
    assert_eq!(resolver.shown(), Context::OnFoot);
}

// --- Property tests: the page never flickers ---

use proptest::prelude::*;

/// Any of the seat modes that need 300 ms to take over.
fn seat_mode() -> impl Strategy<Value = OperatorMode> {
    prop::sample::select(vec![
        OperatorMode::Combat,
        OperatorMode::Missile,
        OperatorMode::Mining,
        OperatorMode::Salvage,
        OperatorMode::Scanning,
        OperatorMode::Refuel,
    ])
}

/// The page each seat mode leads to once it has been held.
fn page_for(mode: OperatorMode) -> Context {
    if mode == OperatorMode::Missile {
        return Context::Missiles; // holding missile mode is a sign of a fight
    }
    let snapshot = Snapshot {
        operator_mode: Some(mode),
        ..pilot_in(flying(2000.0, 200.0))
    };
    classify_connected(&snapshot)
}

proptest! {
    /// Seat modes that each last less than 300 ms never change the page.
    #[test]
    fn short_seat_modes_never_change_the_page(
        bursts in prop::collection::vec((seat_mode(), 1u64..300, 0u64..1000), 1..20)
    ) {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut resolver = flying_resolver(start);
        let flight = pilot_in(flying(2000.0, 200.0));
        let mut t = 0;

        for (mode, burst_ms, gap_ms) in bursts {
            let busy = Snapshot {
                operator_mode: Some(mode),
                ..flight.clone()
            };

            // A short burst of the seat mode, one frame every 50 ms (the game's rate).
            let burst_end = t + burst_ms;
            while t < burst_end {
                prop_assert_eq!(resolver.update(&input(&busy), at(t)), Context::Flight);
                t += 50;
            }

            // Back to Flight for the gap: at least one frame.
            let gap_end = t + gap_ms;
            loop {
                prop_assert_eq!(resolver.update(&input(&flight), at(t)), Context::Flight);
                t += 50;
                if t > gap_end {
                    break;
                }
            }
        }
    }

    /// A seat mode held for 300 ms or more always shows its page, and not before.
    #[test]
    fn long_seat_modes_always_switch(mode in seat_mode(), hold_ms in 300u64..5000) {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut resolver = flying_resolver(start);
        let busy = Snapshot {
            operator_mode: Some(mode),
            ..pilot_in(flying(2000.0, 200.0))
        };

        resolver.update(&input(&busy), at(0));
        prop_assert_eq!(resolver.update(&input(&busy), at(299)), Context::Flight);
        prop_assert_eq!(resolver.update(&input(&busy), at(hold_ms)), page_for(mode));
    }
}

#[test]
fn crew_and_gunners_keep_their_page_during_a_jump() {
    for (role, mode, page) in [
        (CrewRole::Crew, None, Context::Crew),
        (
            CrewRole::Gunner,
            Some(OperatorMode::Turret),
            Context::Turret,
        ),
    ] {
        let snapshot = Snapshot {
            vehicle: vehicle_with_quantum(QuantumState::Traveling),
            crew_role: Some(role),
            ..seated(mode)
        };

        assert_eq!(classify_connected(&snapshot), page, "{role:?}");
    }
}
