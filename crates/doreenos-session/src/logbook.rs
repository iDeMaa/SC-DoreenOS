//! Answers a device's Logbook page from the files on the PC (see [`crate::store`]). Works
//! without the game: only DoreenOS has to run.

use crate::store::{JournalStore, read_session};
use doreenos_core::journal::Session;
use doreenos_core::logbook::{self, LogbookAsk, LogbookReply};
use std::collections::BTreeMap;
use std::path::PathBuf;
use tracing::warn;

/// The logbook, ready to answer. Finished sessions never change, so each file is read once and
/// kept without its log; a log is read when a device asks for that session.
#[derive(Debug, Default)]
pub struct Logbook {
    store: JournalStore,
    /// By start time. `None` for a file that can't be read, so it's tried and logged only once.
    finished: BTreeMap<i64, Option<Session>>,
}

impl Logbook {
    /// The logbook of `store`. Reads nothing yet.
    pub fn new(store: JournalStore) -> Logbook {
        Logbook {
            store,
            finished: BTreeMap::new(),
        }
    }

    /// The answer to `ask` at `now_ms`. Reads files, so call it where blocking is fine.
    pub fn answer(&mut self, ask: &LogbookAsk, now_ms: i64) -> LogbookReply {
        let files = self.store.logbook_files();
        // The session going on, and one that ended a moment ago and may not be filed yet.
        let journal = self.store.load();
        let current = journal.current.as_ref().map(|s| s.started);
        let open: Vec<Session> = [journal.current, journal.previous]
            .into_iter()
            .flatten()
            .filter(|s| s.belongs_in_logbook() && !files.contains_key(&s.started))
            .collect();

        if let LogbookAsk::Session { started } = ask {
            let found = open
                .into_iter()
                .find(|s| s.started == *started)
                .or_else(|| read_session(files.get(started)?).ok());
            return found.map_or_else(
                || LogbookReply::Failed {
                    text: "SESSION NOT FOUND".into(),
                },
                |s| logbook::session(&s, current == Some(s.started), now_ms),
            );
        }

        self.catch_up(&files);
        let mut all: Vec<&Session> = self.finished.values().flatten().chain(&open).collect();
        all.sort_by_key(|s| s.started);
        match ask {
            LogbookAsk::Sessions { before } => logbook::sessions(&all, *before, current, now_ms),
            LogbookAsk::Landings { before } => logbook::landings(&all, *before),
            LogbookAsk::Trends { last } => logbook::trends(&all, *last),
            LogbookAsk::Session { .. } => unreachable!("answered above"),
        }
    }

    /// Reads the files that are new since the last ask and forgets the ones that are gone.
    fn catch_up(&mut self, files: &BTreeMap<i64, PathBuf>) {
        self.finished
            .retain(|started, _| files.contains_key(started));
        for (started, path) in files {
            self.finished.entry(*started).or_insert_with(|| {
                read_session(path)
                    .map(|s| Session {
                        // The file name is the id a device asks for.
                        started: *started,
                        log: vec![],
                        flights: vec![],
                        jumps: vec![],
                        ..s
                    })
                    .inspect_err(|error| {
                        warn!(path = %path.display(), %error, "logbook file unreadable, left out");
                    })
                    .ok()
            });
        }
    }
}

#[cfg(test)]
mod tests;
