use super::*;
use crate::store::LOGBOOK_DIR;
use doreenos_core::journal::{Journal, Landing, LogEntry, LogKind};
use std::time::{Duration, Instant};

const HOUR: i64 = 3_600_000;

fn session(started: i64, entries: i64) -> Session {
    let mut s = Session {
        started,
        last_seen: started + HOUR,
        recorded: true,
        ..Session::default()
    };
    s.stats.play_s = 3600.0;
    s.log = (0..entries)
        .map(|i| LogEntry {
            at: started + i,
            kind: LogKind::Departed,
            title: "Departed Area18".into(),
            detail: "ArcCorp".into(),
        })
        .collect();
    s.landings.push(Landing {
        at: started,
        place: "Area18".into(),
        ship: "Cutlass Black".into(),
        grade: "SMOOTH".into(),
        vsi: -0.9,
        g: None,
    });
    s
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("doreenos-logbook-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn starts(reply: &LogbookReply) -> Vec<i64> {
    let LogbookReply::Sessions { sessions, .. } = reply else {
        panic!("wrong answer: {reply:?}")
    };
    sessions.iter().map(|s| s.started).collect()
}

#[test]
fn the_session_going_on_is_on_top_and_moves_when_it_ends() {
    let dir = temp_dir("live");
    let store = JournalStore::in_dir(&dir, 0);
    let mut book = Logbook::new(store.clone());
    let list = LogbookAsk::Sessions { before: None };
    assert!(starts(&book.answer(&list, 0)).is_empty(), "nothing saved");

    let (old, now) = (session(HOUR, 1), session(10 * HOUR, 2));
    let mut journal = Journal {
        previous: Some(old),
        current: Some(now),
        last_ship: None,
        ..Journal::default()
    };
    store.save(&journal);
    let reply = book.answer(&list, 11 * HOUR);
    assert_eq!(starts(&reply), [10 * HOUR, HOUR]);
    let LogbookReply::Sessions { sessions, .. } = reply else {
        unreachable!()
    };
    assert!(sessions[0].live && !sessions[1].live);

    // It ends and is filed: still there once, no longer live.
    journal.end_stale(12 * HOUR);
    store.save(&journal);
    let reply = book.answer(&list, 12 * HOUR);
    assert_eq!(starts(&reply), [10 * HOUR, HOUR]);
    let one = book.answer(&LogbookAsk::Session { started: 10 * HOUR }, 12 * HOUR);
    assert!(matches!(one, LogbookReply::Session { head, log } if !head.live && log.len() == 2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn damaged_and_unknown_sessions_dont_stop_the_rest() {
    let dir = temp_dir("damaged");
    let store = JournalStore::in_dir(&dir, 0);
    store.save(&Journal {
        previous: Some(session(HOUR, 1)),
        ..Journal::default()
    });
    let folder = dir.join(LOGBOOK_DIR);
    std::fs::write(folder.join("5.json"), "{broken").unwrap();
    std::fs::write(folder.join("notes.txt"), "mine").unwrap();
    let mut book = Logbook::new(store);
    let reply = book.answer(&LogbookAsk::Sessions { before: None }, 0);
    assert_eq!(starts(&reply), [HOUR]);
    for started in [5, 6] {
        let reply = book.answer(&LogbookAsk::Session { started }, 0);
        assert!(matches!(reply, LogbookReply::Failed { .. }));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_thousand_sessions_answer_quickly() {
    let dir = temp_dir("thousand");
    let folder = dir.join(LOGBOOK_DIR);
    std::fs::create_dir_all(&folder).unwrap();
    for i in 1..=1000 {
        let text = serde_json::to_string(&session(i * 2 * HOUR, 100)).unwrap();
        std::fs::write(folder.join(format!("{}.json", i * 2 * HOUR)), text).unwrap();
    }
    let mut book = Logbook::new(JournalStore::in_dir(&dir, 0));
    let mut before = None;
    let mut seen = 0;
    let mut first = None;
    loop {
        let begun = Instant::now();
        let reply = book.answer(&LogbookAsk::Sessions { before }, 0);
        first.get_or_insert(begun.elapsed());
        let page = starts(&reply);
        seen += page.len();
        before = page.last().copied();
        if !matches!(reply, LogbookReply::Sessions { more: true, .. }) {
            break;
        }
    }
    assert_eq!(seen, 1000);
    let begun = Instant::now();
    let trends = book.answer(&LogbookAsk::Trends { last: 0 }, 0);
    let landings = book.answer(&LogbookAsk::Landings { before: None }, 0);
    let rest = begun.elapsed();
    println!("first ask {first:?}, trends and landings {rest:?}");
    assert!(matches!(trends, LogbookReply::Trends { points, .. } if points.len() == 1000));
    assert!(matches!(landings, LogbookReply::Landings { summary, .. } if summary.total == 1000));
    // Generous: this is a debug build on a slow test machine.
    assert!(rest < Duration::from_secs(2), "{rest:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
