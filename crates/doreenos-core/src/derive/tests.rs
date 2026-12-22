use super::*;
use crate::frames::FrameBuilder;
use crate::journal::LogKind;
use sc_telemetry_proto::v1::QuantumTravelState;

/// Feeds `frame(t)` once a second for `secs` seconds, starting at `start`.
fn feed(d: &mut Deriver, start: Instant, from: u64, secs: u64, frame: impl Fn(u64) -> Frame) {
    for t in from..from + secs {
        let f = frame(t);
        let snap = Snapshot::from_frame(&f);
        #[allow(clippy::cast_possible_wrap)]
        let wall = 1_000_000 + (t as i64) * 1000;
        d.update(Some(&f), &snap, start + Duration::from_secs(t), wall);
    }
}

fn text(d: &Derived, id: &str) -> Option<String> {
    d.get(id)
        .map(|v| format!("{} {}", v.text, v.unit).trim().to_string())
}

/// Burning 0.9 % of hydrogen a minute at 187 m/s.
fn cruising(t: u64) -> Frame {
    #[allow(clippy::cast_precision_loss)]
    let h2 = 0.64 - 0.009 * (t as f32) / 60.0;
    FrameBuilder::in_ship("Cutlass Black", "Drake")
        .flying(187.0, 3000.0)
        .fuel(h2, 0.41)
        .build()
}

#[test]
fn burn_time_to_empty_and_range_follow_the_last_minute() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    feed(&mut d, start, 0, 61, cruising);
    let v = d.values();
    assert_eq!(text(&v, "burn_rate").as_deref(), Some("0.9 %/min"));
    // 63.1 % left at 0.9 %/min is about 70 minutes.
    assert!(text(&v, "time_to_empty").unwrap().starts_with("1:10:"));
    // 187 m/s for ~4,207 s.
    assert_eq!(text(&v, "range").as_deref(), Some("≈ 787 km"));
}

#[test]
fn no_burn_shows_until_the_history_is_steady() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    feed(&mut d, start, 0, 10, cruising);
    assert!(d.values().get("burn_rate").is_none());
}

#[test]
fn refuelling_has_no_burn_and_a_full_stop_has_no_time_to_empty() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    #[allow(clippy::cast_precision_loss)]
    feed(&mut d, start, 0, 30, |t| {
        FrameBuilder::in_ship("Cutlass Black", "Drake")
            .landed()
            .fuel(0.2 + 0.01 * t as f32, 0.4)
            .build()
    });
    assert!(d.values().get("burn_rate").is_none());

    let (mut d, start) = (Deriver::default(), Instant::now());
    feed(&mut d, start, 0, 30, |_| {
        FrameBuilder::in_ship("Cutlass Black", "Drake")
            .landed()
            .fuel(0.5, 0.4)
            .build()
    });
    let v = d.values();
    assert_eq!(text(&v, "burn_rate").as_deref(), Some("0.0 %/min"));
    assert!(v.get("time_to_empty").is_none());
}

#[test]
fn a_new_ship_starts_a_new_burn_history() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    feed(&mut d, start, 0, 40, cruising);
    feed(&mut d, start, 40, 5, |_| {
        FrameBuilder::in_ship("Avenger Titan", "Aegis")
            .fuel(0.9, 0.9)
            .build()
    });
    assert!(d.values().get("burn_rate").is_none());
}

/// A jump from ARC-L1 to CRU-L4: align 5 s, travel 100 s over 20 Gm using 10 % fuel, cool down.
fn jump_frame(t: u64) -> Frame {
    let ship = FrameBuilder::in_ship("Cutlass Black", "Drake")
        .flying(0.0, 100_000.0)
        .location("Stanton", "ARC-L1", "ArcCorp", false);
    match t {
        0..5 => ship
            .fuel(0.8, 0.60)
            .quantum(QuantumTravelState::Aligning, 1.0, 1.0)
            .jump("CRU-L4", None)
            .build(),
        5..105 => {
            #[allow(clippy::cast_precision_loss)]
            let done = (t - 5) as f64 / 100.0;
            #[allow(clippy::cast_possible_truncation)]
            let qt = (0.60 - 0.10 * done) as f32;
            #[allow(clippy::cast_possible_truncation)]
            let eta = (100.0 - done * 100.0) as f32;
            ship.fuel(0.8, qt)
                .quantum(QuantumTravelState::Traveling, 1.0, 1.0)
                .jump("CRU-L4", Some((20e9 * (1.0 - done), eta)))
                .build()
        }
        _ => ship
            .fuel(0.8, 0.50)
            .quantum(QuantumTravelState::Cooldown, 0.0, 0.0)
            .jump("CRU-L4", None)
            .build(),
    }
}

#[test]
fn a_jump_in_travel_shows_speed_arrival_and_fuel_at_arrival() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    feed(&mut d, start, 0, 56, jump_frame); // halfway through travel
    let v = d.values();
    assert_eq!(text(&v, "qt_speed").as_deref(), Some("200 Mm/s"));
    // Half the fuel use is still ahead: 55 % now, about 50 % at arrival.
    assert_eq!(text(&v, "qt_fuel_at_arrival").as_deref(), Some("~50 %"));
    let arrive = v.get("qt_arrival_clock").unwrap();
    // Last frame at t = 55 with an ETA of 50 s.
    assert_eq!(arrive.at_unix_ms, Some(1_000_000 + 55_000 + 50_000));
    assert_eq!(text(&v, "jump_from").as_deref(), Some("ARC-L1"));
    assert_eq!(text(&v, "jump_progress").as_deref(), Some("50 %"));
    assert_eq!(text(&v, "jump_length").as_deref(), Some("20.0 Gm"));
}

#[test]
fn a_finished_jump_is_logged_and_sets_the_per_jump_average() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    feed(&mut d, start, 0, 110, jump_frame);
    let [jump] = d.jumps() else {
        panic!("expected one jump, got {:?}", d.jumps())
    };
    assert_eq!((jump.from.as_str(), jump.to.as_str()), ("ARC-L1", "CRU-L4"));
    assert!((jump.distance_m - 20e9).abs() < 1e6);
    assert_eq!(jump.duration, Duration::from_secs(100));
    assert!((jump.qt_used - 10.0).abs() < 0.2);
    let record = &d.journal().current.as_ref().unwrap().jumps[0];
    assert_eq!(
        (record.from.as_str(), record.to.as_str()),
        ("ARC-L1", "CRU-L4")
    );
    assert_eq!((record.at, record.duration_s), (1_005_000, 100.0));
    assert_eq!(record.ship, "Cutlass Black");

    let v = d.values();
    assert_eq!(text(&v, "qt_per_jump").as_deref(), Some("≈ 10 %"));
    assert_eq!(text(&v, "qt_jumps_left").as_deref(), Some("≈ 5"));
    assert_eq!(
        text(&v, "last_jump").as_deref(),
        Some("20.0 Gm in 1:40 · avg 200 Mm/s")
    );
    assert_eq!(
        text(&v, "jump_total").as_deref(),
        Some("20.0 Gm · QT -10 %")
    );
    assert!(v.get("jump_progress").is_none());
    assert!(v.get("qt_speed").is_none());
}

#[test]
fn a_cancelled_alignment_logs_no_jump() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    feed(&mut d, start, 0, 4, jump_frame);
    feed(&mut d, start, 4, 3, |_| {
        FrameBuilder::in_ship("Cutlass Black", "Drake")
            .quantum(QuantumTravelState::Idle, 0.0, 0.0)
            .build()
    });
    assert!(d.jumps().is_empty());
}

#[test]
fn numbers_read_like_the_design() {
    assert_eq!(hms(4260.0), "1:11:00");
    assert_eq!(hms(245.0), "4:05");
    assert_eq!(distance(800_400.0), ("800".into(), "km"));
    assert_eq!(distance(1_240_000.0), ("1.2".into(), "Mm"));
    assert_eq!(distance(13.6e9), ("13.6".into(), "Gm"));
    assert_eq!(thousands(18_400.0), "18,400");
    assert_eq!(thousands(-1_234_567.0), "-1,234,567");
}

#[test]
fn without_a_frame_live_values_go_but_the_session_stays() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    feed(&mut d, start, 0, 61, cruising);
    d.update(
        None,
        &Snapshot::default(),
        start + Duration::from_secs(62),
        0,
    );
    let v = d.values();
    assert!(v.get("burn_rate").is_none() && v.get("range").is_none());
    assert_eq!(text(&v, "session_time").as_deref(), Some("1:00"));
}

/// Takes off from Area18 at t = 2, flies at 100 m/s, then sinks at 0.6 m/s and lands at t = 62.
fn hop(t: u64) -> Frame {
    let ship = FrameBuilder::in_ship("Cutlass Black", "Drake")
        .location("Stanton", "Area18", "ArcCorp", false)
        .wallet(1_000 + i64::try_from(t).unwrap() * 10, 0);
    match t {
        0..2 => ship.landed().fuel(0.80, 0.50).build(),
        2..58 => ship.flying(100.0, 500.0).fuel(0.78, 0.50).build(),
        58..62 => ship
            .flying(5.0, 1.0)
            .vertical(-0.6, 0.0)
            .fuel(0.75, 0.50)
            .build(),
        _ => ship.landed().fuel(0.75, 0.50).build(),
    }
}

#[test]
fn a_flight_logs_take_off_and_a_graded_landing_with_a_debrief() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    feed(&mut d, start, 0, 66, hop);
    let v = d.values();
    let titles: Vec<_> = v.log.iter().map(|e| (e.kind, e.title.as_str())).collect();
    assert_eq!(
        titles,
        [
            (LogKind::Departed, "Departed Area18"),
            (LogKind::Landed, "Landed Area18")
        ]
    );
    assert_eq!(v.log[1].detail, "SMOOTH · -0.6 m/s");
    assert_eq!(
        text(&v, "touchdown_grade").as_deref(),
        Some("SMOOTH · -0.6 m/s")
    );
    assert_eq!(v.get("touchdown_grade").unwrap().severity, Severity::Good);
    assert_eq!(text(&v, "last_flight_time").as_deref(), Some("1:00"));
    assert_eq!(text(&v, "last_flight_h2").as_deref(), Some("5 %"));
    // 55 s at 100 m/s after the lift-off frame, and 4 s at 5 m/s.
    assert_eq!(
        text(&v, "last_flight_distance").as_deref(),
        Some("≈ 5.5 km")
    );
    assert_eq!(text(&v, "uec_session").as_deref(), Some("+650"));
    assert_eq!(v.get("uec_session").unwrap().severity, Severity::Good);
    assert_eq!(text(&v, "last_flight_uec").as_deref(), Some("+620"));
    assert_eq!(text(&v, "session_flights").as_deref(), Some("1"));
    assert_eq!(text(&v, "phase").as_deref(), Some("shutdown"));
    assert!(v.get("predicted_grade").is_none(), "landed: no prediction");
    assert!(d.take_changed());
    assert!(!d.take_changed());

    // The same for the logbook, as records.
    let session = d.journal().current.as_ref().unwrap();
    let [landing] = session.landings.as_slice() else {
        panic!("expected one landing, got {:?}", session.landings)
    };
    assert_eq!(
        (landing.place.as_str(), landing.ship.as_str()),
        ("Area18", "Cutlass Black")
    );
    assert_eq!((landing.at, landing.grade.as_str()), (1_062_000, "SMOOTH"));
    assert!((landing.vsi + 0.6).abs() < 0.01);
    let [flight] = session.flights.as_slice() else {
        panic!("expected one flight, got {:?}", session.flights)
    };
    assert_eq!((flight.at, flight.duration_s), (1_002_000, 60.0));
    assert_eq!(
        (
            flight.from.as_str(),
            flight.to.as_str(),
            flight.ship.as_str()
        ),
        ("Area18", "Area18", "Cutlass Black")
    );
}

#[test]
fn a_landing_in_another_ship_is_not_the_first_ships_flight() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    feed(&mut d, start, 0, 40, hop); // the Cutlass takes off
    feed(&mut d, start, 40, 5, |_| FrameBuilder::on_foot().build());
    feed(&mut d, start, 45, 20, |t| {
        let ship = FrameBuilder::in_ship("Avenger Titan", "Aegis");
        if t < 55 {
            ship.flying(50.0, 100.0).build()
        } else {
            ship.landed().build()
        }
    });
    let session = d.journal().current.as_ref().unwrap();
    assert_eq!(session.landings.len(), 1);
    assert_eq!(session.landings[0].ship, "Avenger Titan");
    assert!(session.flights.is_empty());
}

#[test]
fn a_flight_cut_off_by_the_session_gap_does_not_run_into_the_next_session() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    // A jump first, so the old session's totals are higher than the new one's.
    feed(&mut d, start, 0, 110, jump_frame);
    feed(&mut d, start, 110, 40, |t| hop(t - 110));
    assert!(d.take_changed());
    let gone = 150 + 16 * 60;
    let wall = 1_000_000 + i64::try_from(gone).unwrap() * 1000;
    let at = start + Duration::from_secs(gone);
    d.update(None, &Snapshot::default(), at, wall);
    assert!(d.take_changed(), "the ended session gets saved");
    assert!(d.journal().current.is_none());

    // Back in the air, then down.
    feed(&mut d, start, gone, 40, |t| hop(t - gone + 40));
    let old = d.journal().previous.as_ref().unwrap();
    assert_eq!((old.stats.jumps, old.jumps.len()), (1, 1));
    let new = d.journal().current.as_ref().unwrap();
    assert_eq!((new.landings.len(), new.flights.len()), (1, 0));
}

#[test]
fn leaving_the_ship_remembers_it_as_it_was() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    feed(&mut d, start, 0, 3, |_| {
        FrameBuilder::in_ship("Cutlass Black", "Drake")
            .landed()
            .doors(false, false)
            .fuel(0.64, 0.41)
            .location("Stanton", "Area18", "ArcCorp", false)
            .build()
    });
    feed(&mut d, start, 3, 2, |_| {
        FrameBuilder::on_foot()
            .location("Stanton", "Area18", "ArcCorp", false)
            .build()
    });
    let v = d.values();
    assert_eq!(text(&v, "last_ship").as_deref(), Some("Cutlass Black"));
    assert_eq!(text(&v, "last_ship_parked").as_deref(), Some("LANDED"));
    assert_eq!(text(&v, "last_ship_h2").as_deref(), Some("64 %"));
    assert_eq!(v.get("last_ship_left").unwrap().at_unix_ms, Some(1_003_000));
    assert_eq!(
        v.get("last_ship_locks").unwrap().severity,
        Severity::Warning
    );
    assert_eq!(v.log.last().unwrap().title, "Left Cutlass Black");
}

#[test]
fn a_new_contract_and_going_down_are_logged() {
    let contract = |title: &str| Contract {
        title: title.into(),
        giver: "Covalex".into(),
        objective: String::new(),
        done: 0,
        total: 3,
        ends_at_unix_ms: None,
    };
    let mut d = Deriver::default();
    // The contract already tracked at start is not news.
    d.note_contract(Some(&contract("Old delivery")), 1);
    d.note_contract(Some(&contract("Covalex delivery")), 2);
    d.note_downed(true, "Area18", 3);
    d.note_downed(true, "Area18", 4);
    d.note_downed(false, "Area18", 5);
    let log: Vec<_> = d
        .values()
        .log
        .iter()
        .map(|e| format!("{} | {}", e.title, e.detail))
        .collect();
    assert_eq!(
        log,
        [
            "Covalex delivery | Covalex · 3 objectives",
            "Incapacitated | Area18",
            "Back on your feet | Area18"
        ]
    );
}

#[test]
fn a_descent_predicts_the_touchdown() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    feed(&mut d, start, 0, 61, hop);
    let v = d.values();
    assert_eq!(text(&v, "predicted_grade").as_deref(), Some("SMOOTH"));
    assert_eq!(v.get("predicted_grade").unwrap().severity, Severity::Good);
    assert!(v.get("time_to_touchdown").is_some());
}

/// Lands at t = 20 at -3 m/s, bounces up for a second, touches again gently, then stays down.
fn bouncy(t: u64) -> Frame {
    let ship = FrameBuilder::in_ship("Cutlass Black", "Drake")
        .location("Stanton", "Area18", "ArcCorp", false);
    match t {
        0..2 => ship.landed().build(),
        2..18 => ship.flying(50.0, 100.0).build(),
        18..20 => ship.flying(3.0, 2.0).vertical(-0.6, 0.0).build(),
        20 => ship.landed().build(),
        // The bounce comes down harder than the first touch.
        21 => ship.flying(1.0, 0.5).vertical(-3.0, 0.0).build(),
        _ => ship.landed().build(),
    }
}

#[test]
fn a_bounce_is_one_landing_graded_by_its_first_touch() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    feed(&mut d, start, 0, 30, bouncy);
    let v = d.values();
    let kinds: Vec<_> = v.log.iter().map(|e| e.kind).collect();
    assert_eq!(kinds, [LogKind::Departed, LogKind::Landed]);
    assert_eq!(v.log[1].detail, "SMOOTH · -0.6 m/s");
    assert_eq!(v.log[1].at, 1_020_000);
}

#[test]
fn a_hop_on_the_pad_is_not_a_flight() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    feed(&mut d, start, 0, 10, |t| {
        let ship = FrameBuilder::in_ship("Cutlass Black", "Drake");
        if t == 4 {
            ship.flying(1.0, 0.5).build()
        } else {
            ship.landed().build()
        }
    });
    assert!(d.values().log.is_empty());
}

#[test]
fn hunger_and_thirst_tell_when_to_eat_and_drink() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    // Hunger drops 0.5 % a minute from 60 %, thirst 1 % a minute from 40 %, over 5 min.
    #[allow(clippy::cast_precision_loss)]
    feed(&mut d, start, 0, 300, |t| {
        let m = t as f32 / 60.0;
        FrameBuilder::on_foot()
            .vitals(92.0, 98.0, 60.0 - 0.5 * m, 40.0 - m, 36.8, 84.0)
            .build()
    });
    let v = d.values();
    assert_eq!(text(&v, "note_hunger").as_deref(), Some("EAT ~1 h 55"));
    assert_eq!(text(&v, "note_thirst").as_deref(), Some("DRINK ~35 min"));
    assert_eq!(v.get("note_thirst").unwrap().severity, Severity::Warning);
    assert_eq!(text(&v, "note_health").as_deref(), Some("stable"));
    assert_eq!(text(&v, "note_body_temp").as_deref(), Some("normal"));
}

#[test]
fn an_eva_counts_its_time_oxygen_and_dose() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    d.note_eva(true, 1_000_000);
    // Suit oxygen falls 2 % a minute from 62 %, radiation 0.08 a minute.
    #[allow(clippy::cast_precision_loss)]
    feed(&mut d, start, 0, 61, |t| {
        FrameBuilder::eva()
            .vitals(95.0, 62.0 - 2.0 * t as f32 / 60.0, 60.0, 60.0, 36.6, 96.0)
            .surroundings(false, 0.0, -212.0, 0.08, 0.0)
            .build()
    });
    let v = d.values();
    assert_eq!(text(&v, "o2_left").as_deref(), Some("~30 min"));
    assert_eq!(text(&v, "note_oxygen").as_deref(), Some("RETURN AT 40 %"));
    assert_eq!(v.get("eva_time").unwrap().since_unix_ms, Some(1_000_000));
    assert_eq!(text(&v, "rad_dose").as_deref(), Some("0.1"));
    d.note_eva(false, 2_000_000);
    assert!(d.values().get("eva_time").is_none());
}

#[test]
fn going_down_starts_the_downed_clock() {
    let mut d = Deriver::default();
    d.note_downed(true, "Area18", 5_000);
    assert_eq!(
        d.values().get("downed_for").unwrap().since_unix_ms,
        Some(5_000)
    );
    d.note_downed(false, "Area18", 9_000);
    assert!(d.values().get("downed_for").is_none());
}

#[test]
fn the_summary_sums_up_the_session_and_ends_it_after_the_gap() {
    let (mut d, start) = (Deriver::default(), Instant::now());
    assert!(d.summary(0).is_none(), "nothing played yet");
    feed(&mut d, start, 0, 66, hop);
    let s = d.summary(1_066_000).unwrap();
    assert_eq!((s.flights, s.jumps), (1, 0));
    assert_eq!(s.best_landing, "SMOOTH");
    assert_eq!(
        (s.distance.as_str(), s.distance_unit.as_str()),
        ("5.6", "km"),
        "the whole session, pad moves too"
    );
    assert_eq!((s.uec.as_str(), s.uec_severity), ("+650", Severity::Good));
    assert_eq!(s.play, "0:01");
    assert_eq!(s.ended % 60_000, 0, "to the minute");
    assert_eq!(s.log[0].kind, LogKind::Landed, "newest first");
    assert!(s.live);
    assert!(!d.summary(1_066_000 + SESSION_GAP_MS + 60_000).unwrap().live);
}

#[test]
fn grades_compare_best_first() {
    use crate::journal::better;
    assert!(better("SMOOTH", "ROUGH"));
    assert!(better("HARD", ""));
    assert!(!better("HARD", "ROUGH"));
}

#[test]
fn the_pc_app_knows_the_ship_and_place_on_any_page() {
    let texts = |frame: FrameBuilder| {
        let known = Whereabouts::of(&frame.build());
        (known.ship, known.place, known.system)
    };
    let ship = FrameBuilder::in_ship("Cutlass Black", "Drake")
        .location("Stanton", "Area18", "ArcCorp", true);
    assert_eq!(
        texts(ship),
        ("Cutlass Black".into(), "Area18".into(), "Stanton".into())
    );
    // Out of a ship, and only the star system is known: named once.
    let space = FrameBuilder::on_foot().location("Stanton", "Stanton", "UEE", false);
    assert_eq!(
        texts(space),
        (String::new(), "Stanton".into(), String::new())
    );
}
