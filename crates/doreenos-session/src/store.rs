//! Saves the session journal and the logbook on the PC, so a restart of DoreenOS loses nothing.
//!
//! `session.json` holds the session going on. When a session ends it moves to `logbook/`, one
//! file per session named after its start (Unix ms), so a damaged file never takes others with
//! it.

use doreenos_core::journal::{Journal, Session, oldest_kept};
use serde::Serialize;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use tracing::warn;

/// The file name inside the settings folder.
pub const FILE_NAME: &str = "session.json";

/// The folder inside the settings folder with one file per finished session.
pub const LOGBOOK_DIR: &str = "logbook";

/// Where the journal and the logbook live and how long log entries are kept.
/// [`JournalStore::none`] keeps the journal in memory only (tests).
#[derive(Debug, Clone, Default)]
pub struct JournalStore {
    dir: Option<PathBuf>,
    keep_days: u32,
}

impl JournalStore {
    /// Memory only.
    pub fn none() -> JournalStore {
        JournalStore::default()
    }

    /// `dir/session.json` and `dir/logbook`, keeping `keep_days` of log entries (0 keeps
    /// everything).
    pub fn in_dir(dir: impl Into<PathBuf>, keep_days: u32) -> JournalStore {
        JournalStore {
            dir: Some(dir.into()),
            keep_days,
        }
    }

    /// How many days of log entries to keep.
    pub fn keep_days(&self) -> u32 {
        self.keep_days
    }

    /// The saved journal, or an empty one when there is none or it can't be read.
    pub fn load(&self) -> Journal {
        let Some(dir) = &self.dir else {
            return Journal::default();
        };
        let path = dir.join(FILE_NAME);
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|error| {
                warn!(path = %path.display(), %error, "session journal unreadable, starting fresh");
                Journal::default()
            }),
            Err(_) => Journal::default(),
        }
    }

    /// Writes the journal. A session that ended goes to the logbook first; if that fails, it's
    /// still in the journal and the next save tries again.
    pub fn save(&self, journal: &Journal) {
        let Some(dir) = &self.dir else { return };
        if let Some(ended) = journal.previous.as_ref().filter(|s| s.belongs_in_logbook()) {
            let path = dir
                .join(LOGBOOK_DIR)
                .join(format!("{}.json", ended.started));
            if !path.exists() {
                write(&path, ended);
            }
        }
        write(&dir.join(FILE_NAME), journal);
    }

    /// The logbook's files by the start time in their names. Other files are left out.
    pub(crate) fn logbook_files(&self) -> BTreeMap<i64, PathBuf> {
        let files = self
            .dir
            .as_ref()
            .and_then(|dir| std::fs::read_dir(dir.join(LOGBOOK_DIR)).ok());
        files
            .into_iter()
            .flatten()
            .flatten()
            .map(|file| file.path())
            .filter(|path| path.extension().is_some_and(|e| e == "json"))
            .filter_map(|path| Some((path.file_stem()?.to_str()?.parse().ok()?, path)))
            .collect()
    }

    /// Drops log entries that are too old from the logbook. Totals, landings, flights and jumps
    /// stay. A file that can't be read is left alone.
    pub fn prune_logbook(&self, now_ms: i64) {
        let Some(oldest) = oldest_kept(now_ms, self.keep_days) else {
            return;
        };
        for path in self.logbook_files().into_values() {
            match read_session(&path) {
                Ok(mut session) => {
                    if session.prune_log(oldest) {
                        write(&path, &session);
                    }
                }
                Err(error) => {
                    warn!(path = %path.display(), %error, "logbook file unreadable, left alone");
                }
            }
        }
    }
}

/// One session from its logbook file.
pub(crate) fn read_session(path: &Path) -> io::Result<Session> {
    let text = std::fs::read_to_string(path)?;
    Ok(serde_json::from_str(&text)?)
}

/// Deletes the session file and the whole logbook in `dir`.
pub fn clear(dir: &Path) -> io::Result<()> {
    let gone = |result: io::Result<()>| match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    };
    gone(std::fs::remove_file(dir.join(FILE_NAME)))?;
    gone(std::fs::remove_dir_all(dir.join(LOGBOOK_DIR)))
}

/// Writes `value` as JSON: to a temporary file first, then renamed, so a crash mid-write never
/// leaves half a file. A failure is logged.
fn write(path: &Path, value: &impl Serialize) {
    let tmp = path.with_extension("json.tmp");
    let result = serde_json::to_string(value)
        .map_err(io::Error::from)
        .and_then(|text| {
            path.parent().map_or(Ok(()), std::fs::create_dir_all)?;
            std::fs::write(&tmp, text)?;
            std::fs::rename(&tmp, path)
        });
    if let Err(error) = result {
        warn!(path = %path.display(), %error, "not saved");
    }
}

#[cfg(test)]
mod tests;
