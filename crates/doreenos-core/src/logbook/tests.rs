use super::*;
use crate::journal::LogKind;
use serde_json::json;

const HOUR: i64 = 3_600_000;

/// An hour-long session that started at `started`, with a landing at each given speed.
fn played(started: i64, speeds: &[f64]) -> Session {
    let mut s = Session {
        started,
        last_seen: started + HOUR,
        recorded: true,
        ..Session::default()
    };
    s.stats.play_s = 3600.0;
    s.stats.flights = u32::try_from(speeds.len()).unwrap();
    s.stats.distance_m = 1000.0;
    for (i, vsi) in (0..).zip(speeds) {
        s.landings.push(Landing {
            at: started + i,
            vsi: *vsi,
            grade: crate::journal::grade(*vsi).into(),
            ..Landing::default()
        });
    }
    s
}

#[test]
fn sessions_come_in_pages_newest_first() {
    let all: Vec<Session> = (0..120).map(|i| played(i * 2 * HOUR, &[])).collect();
    let all: Vec<&Session> = all.iter().collect();
    let newest = 119 * 2 * HOUR;
    let mut seen = vec![];
    let mut before = None;
    loop {
        let LogbookReply::Sessions {
            total,
            since,
            sessions: page,
            more,
        } = sessions(&all, before, Some(newest), newest + HOUR)
        else {
            panic!("wrong answer")
        };
        assert_eq!((total, since), (120, Some(0)));
        before = page.last().map(|s| s.started);
        seen.extend(page);
        if !more {
            break;
        }
    }
    assert_eq!(seen.len(), 120, "none twice, none missing");
    assert!(seen.windows(2).all(|w| w[0].started > w[1].started));
    assert!(seen[0].live && !seen[1].live);
}

#[test]
fn an_empty_logbook_answers_everything() {
    assert_eq!(
        serde_json::to_value(sessions(&[], None, None, 0)).unwrap(),
        json!({"what": "sessions", "total": 0, "sessions": [], "more": false})
    );
    assert_eq!(
        serde_json::to_value(landings(&[], None)).unwrap(),
        json!({
            "what": "landings",
            "summary": {"total": 0, "smooth": 0, "rough": 0, "hard": 0},
            "landings": [],
            "more": false
        })
    );
    let LogbookReply::Trends { points, .. } = trends(&[], 10) else {
        panic!("wrong answer")
    };
    assert!(points.is_empty());
}

#[test]
fn a_sessions_log_goes_by_time_newest_first() {
    let entry = |at| LogEntry {
        at,
        kind: LogKind::Jump,
        title: String::new(),
        detail: String::new(),
    };
    let mut s = played(0, &[]);
    s.log = vec![entry(1), entry(5), entry(3)];
    let LogbookReply::Session { head, log } = session(&s, true, HOUR + SESSION_GAP_MS + 1) else {
        panic!("wrong answer")
    };
    assert_eq!(log.iter().map(|e| e.at).collect::<Vec<_>>(), [5, 3, 1]);
    assert!(!head.live, "the game has been away too long");
}

#[test]
fn landings_are_counted_and_paged() {
    let a = played(0, &[-1.0, -5.0]);
    let b = played(2 * HOUR, &[-9.0; 100]);
    let LogbookReply::Landings {
        summary,
        landings: page,
        more,
    } = landings(&[&a, &b], None)
    else {
        panic!("wrong answer")
    };
    assert_eq!(
        (summary.total, summary.smooth, summary.rough, summary.hard),
        (102, 1, 1, 100)
    );
    assert_eq!((summary.softest, summary.hardest), (Some(-1.0), Some(-9.0)));
    assert!((summary.average.unwrap() + 906.0 / 102.0).abs() < 1e-9);
    assert!(more && page.len() == 100);

    let LogbookReply::Landings {
        landings: rest,
        more,
        ..
    } = landings(&[&a, &b], page.last().map(|l| l.at))
    else {
        panic!("wrong answer")
    };
    assert_eq!(rest.iter().map(|l| l.at).collect::<Vec<_>>(), [1, 0]);
    assert!(!more);
}

#[test]
fn trends_take_the_last_long_sessions() {
    let mut a = played(0, &[-9.0]);
    a.stats.uec_start = Some(100);
    a.stats.uec_now = Some(400);
    let mut quick = played(2 * HOUR, &[]);
    quick.stats.play_s = 299.0;
    let mut b = played(4 * HOUR, &[-1.0, -3.0]);
    b.stats.uec_start = Some(400);
    b.stats.uec_now = Some(300);
    let c = played(6 * HOUR, &[]);
    let all = [&a, &quick, &b, &c];

    let LogbookReply::Trends {
        total,
        average,
        points,
    } = trends(&all, 0)
    else {
        panic!("wrong answer")
    };
    assert_eq!(points.len(), 3, "the quick login is left out");
    assert_eq!((points[0].uec, points[2].uec), (Some(300), None));
    assert_eq!((points[1].vsi, points[2].vsi), (Some(-2.0), None));
    assert_eq!((total.flights, total.uec), (3, Some(200)));
    assert!((total.vsi.unwrap() + 13.0 / 3.0).abs() < 1e-9);
    // Per session with a wallet, not per session.
    assert_eq!((average.play_s, average.uec), (3600.0, Some(100.0)));

    let LogbookReply::Trends { points, .. } = trends(&all, 2) else {
        panic!("wrong answer")
    };
    assert_eq!(
        points.iter().map(|p| p.started).collect::<Vec<_>>(),
        [4 * HOUR, 6 * HOUR]
    );
}
