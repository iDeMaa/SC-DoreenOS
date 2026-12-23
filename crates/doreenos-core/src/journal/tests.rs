use super::*;

const MIN: i64 = 60 * 1000;
const DAY: i64 = 24 * 60 * MIN;

#[test]
fn a_long_gap_starts_a_new_session_and_keeps_the_old_one() {
    let mut j = Journal::default();
    j.session_at(1_000).stats.jumps = 2;
    j.session_at(1_000 + 10 * MIN).stats.jumps += 1;
    assert_eq!(j.current.as_ref().unwrap().stats.jumps, 3);

    j.session_at(1_000 + 40 * MIN);
    assert_eq!(j.previous.as_ref().unwrap().stats.jumps, 3);
    let now = j.current.as_ref().unwrap();
    assert_eq!((now.started, now.stats.jumps), (1_000 + 40 * MIN, 0));
}

#[test]
fn pruning_drops_old_entries_but_keeps_totals() {
    let entry = |at| LogEntry {
        at,
        kind: LogKind::Jump,
        title: "Quantum jump".into(),
        detail: String::new(),
    };
    let mut j = Journal::default();
    j.session_at(0).log.push(entry(0));
    j.session_at(0).stats.jumps = 1;
    j.session_at(9 * DAY)
        .log
        .extend([entry(9 * DAY), entry(9 * DAY + 1)]);
    j.prune(9 * DAY + 2, 7);
    let old = j.previous.as_ref().unwrap();
    assert_eq!((old.log.len(), old.stats.jumps), (0, 1));
    assert_eq!(j.current.as_ref().unwrap().log.len(), 2);

    // 0 keeps everything.
    let mut keep = Journal::default();
    keep.session_at(0).log.push(entry(0));
    keep.prune(400 * DAY, 0);
    assert_eq!(keep.current.unwrap().log.len(), 1);
}

#[test]
fn touchdown_grades_follow_the_vsi_bands() {
    assert_eq!(grade(-0.6), "SMOOTH");
    assert_eq!(grade(-3.9), "SMOOTH");
    assert_eq!(grade(-4.0), "ROUGH");
    assert_eq!(grade(-7.9), "ROUGH");
    assert_eq!(grade(-8.0), "HARD");
}

#[test]
fn the_journal_survives_a_round_trip_through_json() {
    let mut j = Journal::default();
    let s = j.session_at(5);
    s.stats.distance_m = 1200.0;
    s.log.push(LogEntry {
        at: 5,
        kind: LogKind::LeftShip,
        title: "Left Cutlass Black".into(),
        detail: "Area18".into(),
    });
    let text = serde_json::to_string(&j).unwrap();
    assert!(text.contains(r#""kind":"left_ship""#));
    assert_eq!(serde_json::from_str::<Journal>(&text).unwrap(), j);
}

#[test]
fn a_session_from_before_the_logbook_ends_and_stays_out_of_it() {
    // As v0.2 saved it: no landings, flights, jumps or `recorded`.
    let mut j: Journal = serde_json::from_str(
        r#"{"current":{"started":1,"last_seen":2,"stats":{"play_s":60.0,"flight_s":0.0,
        "scm_s":0.0,"distance_m":0.0,"top_speed":0.0,"peak_g":0.0,"jumps":0,"flights":0,
        "uec_start":null,"uec_now":null},"log":[]}}"#,
    )
    .unwrap();
    j.end_unrecorded();
    assert!(!j.previous.as_ref().unwrap().belongs_in_logbook());
    let now = j.session_at(3);
    assert_eq!((now.started, now.recorded), (3, true));
    j.end_unrecorded();
    assert!(j.current.is_some(), "a recorded session goes on");
}

#[test]
fn the_volatile_timer_survives_a_restart_but_not_a_new_session() {
    let mut j = Journal::default();
    j.session_at(1000);
    j.volatile_since = Some(1000);
    let saved = serde_json::to_string(&j).unwrap();
    let mut j: Journal = serde_json::from_str(&saved).unwrap();
    assert_eq!(j.volatile_at(1000 + SESSION_GAP_MS), Some(1000));

    // The game has been away too long: gone at once, and for good with the next session.
    let later = 1001 + SESSION_GAP_MS;
    assert_eq!(j.volatile_at(later), None);
    j.session_at(later);
    assert_eq!(j.volatile_at(later), None);
}
