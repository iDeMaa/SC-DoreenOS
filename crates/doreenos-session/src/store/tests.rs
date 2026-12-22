use super::*;
use doreenos_core::journal::{Landing, LastShip, LogEntry, LogKind};

const DAY: i64 = 24 * 3600 * 1000;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("doreenos-store-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn a_saved_journal_loads_back() {
    let dir = temp_dir("round");
    let store = JournalStore::in_dir(&dir, 7);
    let journal = Journal {
        current: Some(Session {
            started: 1_000,
            last_seen: 2_000,
            ..Session::default()
        }),
        last_ship: Some(LastShip {
            name: "Cutlass Black".into(),
            ..LastShip::default()
        }),
        ..Journal::default()
    };
    store.save(&journal);
    assert_eq!(store.load(), journal);
    assert!(!dir.join("session.json.tmp").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_or_broken_file_gives_an_empty_journal() {
    let dir = temp_dir("broken");
    let store = JournalStore::in_dir(&dir, 7);
    assert_eq!(store.load(), Journal::default());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(FILE_NAME), "{not json").unwrap();
    assert_eq!(store.load(), Journal::default());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn memory_only_saves_nothing() {
    let store = JournalStore::none();
    store.save(&Journal::default());
    assert_eq!(store.load(), Journal::default());
}

/// A finished session of an hour with one log entry and one landing.
fn session(started: i64) -> Session {
    let mut s = Session {
        started,
        last_seen: started + 3_600_000,
        recorded: true,
        ..Session::default()
    };
    s.stats.play_s = 3600.0;
    s.log.push(LogEntry {
        at: started,
        kind: LogKind::Landed,
        title: "Landed Area18".into(),
        detail: String::new(),
    });
    s.landings.push(Landing {
        at: started,
        place: "Area18".into(),
        ship: "Cutlass Black".into(),
        grade: "SMOOTH".into(),
        vsi: -0.9,
        g: Some(1.0),
    });
    s
}

fn ended(session: Session) -> Journal {
    Journal {
        previous: Some(session),
        ..Journal::default()
    }
}

fn logbook(dir: &Path) -> Vec<Session> {
    let Ok(files) = std::fs::read_dir(dir.join(LOGBOOK_DIR)) else {
        return vec![];
    };
    let mut all: Vec<Session> = files
        .map(|f| {
            serde_json::from_str(&std::fs::read_to_string(f.unwrap().path()).unwrap()).unwrap()
        })
        .collect();
    all.sort_by_key(|s| s.started);
    all
}

#[test]
fn every_ended_session_gets_its_own_logbook_file() {
    let dir = temp_dir("logbook");
    let store = JournalStore::in_dir(&dir, 0);
    for day in 1..=3 {
        store.save(&ended(session(day * DAY)));
        store.save(&ended(session(day * DAY))); // saving again adds nothing
    }
    let expected: Vec<Session> = (1..=3).map(|day| session(day * DAY)).collect();
    assert_eq!(logbook(&dir), expected);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn old_and_empty_sessions_stay_out_of_the_logbook() {
    let dir = temp_dir("stay-out");
    let store = JournalStore::in_dir(&dir, 0);
    store.save(&ended(Session {
        recorded: false,
        ..session(DAY)
    }));
    store.save(&ended(Session {
        started: 2 * DAY,
        recorded: true,
        ..Session::default()
    }));
    assert!(logbook(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_shorter_keep_removes_only_old_entries() {
    let dir = temp_dir("keep");
    let store = JournalStore::in_dir(&dir, 7);
    for day in [1, 19] {
        store.save(&ended(session(day * DAY)));
    }
    std::fs::write(dir.join(LOGBOOK_DIR).join("5.json"), "{broken").unwrap();
    store.prune_logbook(20 * DAY);

    let broken = dir.join(LOGBOOK_DIR).join("5.json");
    assert_eq!(std::fs::read_to_string(&broken).unwrap(), "{broken");
    std::fs::remove_file(broken).unwrap();
    let without_log = Session {
        log: vec![],
        ..session(DAY)
    };
    assert_eq!(logbook(&dir), [without_log, session(19 * DAY)]);

    // 0 keeps everything.
    JournalStore::in_dir(&dir, 0).prune_logbook(400 * DAY);
    assert_eq!(logbook(&dir)[1].log.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clearing_removes_the_session_and_the_logbook() {
    let dir = temp_dir("clear");
    let store = JournalStore::in_dir(&dir, 0);
    store.save(&ended(session(DAY)));
    clear(&dir).unwrap();
    assert_eq!(store.load(), Journal::default());
    assert!(!dir.join(LOGBOOK_DIR).exists());
    clear(&dir).unwrap(); // nothing left is fine too
    let _ = std::fs::remove_dir_all(&dir);
}
