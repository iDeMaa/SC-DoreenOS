//! Keeps the player's own checklists in `checklists.toml`, next to the settings, and publishes
//! the page layouts with them. What a change does is in [`doreenos_core::checklists`].
//!
//! Every call reads the files again, so an edit never overwrites something saved meanwhile.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use doreenos_core::checklists::Checklists;
pub use doreenos_core::checklists::{
    Checklist, Edit, EditError, MAX_CHARS, MAX_SHOWN, Step, TickedBy,
};
use doreenos_core::layout::Layouts;
use doreenos_core::protocol::ChecklistCount;
use serde::Serialize;
use tokio::sync::watch;
use tracing::warn;

/// The file name inside the settings folder.
pub const FILE_NAME: &str = "checklists.toml";

/// What the PC app's Checklists page shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChecklistsPage {
    /// Every checklist, with the player's changes.
    pub lists: Vec<Checklist>,
    /// When the file was last saved, in ms since 1970 (UTC). `None` while there is no file.
    pub saved_at: Option<i64>,
    /// The file is damaged and the originals are in use. A copy of it is kept.
    pub damaged: bool,
}

/// Why a change wasn't saved. The messages are meant for the player.
#[derive(Debug, thiserror::Error)]
pub enum ChecklistError {
    /// The change isn't allowed.
    #[error(transparent)]
    Edit(#[from] EditError),
    /// Reading or writing the file failed. Nothing was changed.
    #[error("Could not save the checklists: {0}")]
    Io(#[from] io::Error),
}

/// Reads and changes the player's checklists. Clones share one store.
#[derive(Clone)]
pub struct ChecklistStore(Arc<Inner>);

struct Inner {
    /// The settings folder.
    dir: PathBuf,
    /// The layouts the devices show, checklists included.
    layouts: watch::Sender<Layouts>,
    /// One change at a time.
    busy: Mutex<()>,
}

/// What the checklists file holds.
enum Saved {
    /// The player's lists; none without a file.
    Lists(Checklists),
    /// It makes no sense. The bytes are what is in it.
    Damaged(Vec<u8>),
}

impl ChecklistStore {
    /// The store for a settings folder, and the layouts it publishes.
    pub fn new(settings_dir: &Path) -> (ChecklistStore, watch::Receiver<Layouts>) {
        let (layouts, receiver) = watch::channel(Layouts::default());
        let store = ChecklistStore(Arc::new(Inner {
            dir: settings_dir.to_owned(),
            layouts,
            busy: Mutex::new(()),
        }));
        store.reload();
        (store, receiver)
    }

    /// Every checklist, for the editor.
    pub fn page(&self) -> io::Result<ChecklistsPage> {
        let _busy = self.lock();
        self.read_page()
    }

    /// Makes one change, saves it and shows it on the devices.
    pub fn edit(&self, edit: &Edit) -> Result<ChecklistsPage, ChecklistError> {
        let _busy = self.lock();
        let mut lists = match self.read()? {
            Saved::Lists(lists) => lists,
            // Saving replaces the damaged file, so its copy has to be there first.
            Saved::Damaged(bytes) => {
                self.keep_copy(&bytes)?;
                Checklists::default()
            }
        };
        let (mut layouts, _) = self.originals();
        lists.edit(&layouts, edit, unix_ms(SystemTime::now()))?;
        self.write(&lists)?;
        lists.apply(&mut layouts);
        self.0.layouts.send_replace(layouts);
        Ok(self.read_page()?)
    }

    /// The player has read that the file is damaged: goes on with the originals. The copy stays.
    pub fn dismiss_damaged(&self) -> Result<ChecklistsPage, ChecklistError> {
        let _busy = self.lock();
        if let Saved::Damaged(bytes) = self.read()? {
            self.keep_copy(&bytes)?;
            std::fs::remove_file(self.path())?;
        }
        Ok(self.read_page()?)
    }

    /// How many lists the player changed, for the device's Settings page.
    pub(crate) fn count(&self) -> ChecklistCount {
        self.page().map_or_else(
            |_| ChecklistCount::default(),
            |page| ChecklistCount {
                edited: page.lists.iter().filter(|l| l.edited).count(),
                total: page.lists.len(),
            },
        )
    }

    /// Reads the layout files and the checklists again and publishes them. A file with a problem
    /// keeps the built-in version and says why in the log.
    pub(crate) fn reload(&self) {
        let _busy = self.lock();
        let (mut layouts, problems) = self.originals();
        for problem in problems {
            warn!("layout not used, keeping the built-in one: {problem}");
        }
        match self.read() {
            Ok(Saved::Lists(lists)) => lists.apply(&mut layouts),
            Ok(Saved::Damaged(bytes)) => {
                if let Err(error) = self.keep_copy(&bytes) {
                    warn!(%error, "could not copy the damaged checklists file");
                }
            }
            Err(error) => warn!(%error, "checklists not readable, using the originals"),
        }
        self.0.layouts.send_replace(layouts);
    }

    /// Changes whenever a layout file or the checklists file is added, saved or removed.
    pub(crate) fn stamp(&self) -> Vec<Option<(SystemTime, u64)>> {
        let mut stamp = Layouts::stamp(&self.layouts_dir());
        let meta = std::fs::metadata(self.path()).ok();
        stamp.push(meta.and_then(|m| Some((m.modified().ok()?, m.len()))));
        stamp
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.0.busy.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn path(&self) -> PathBuf {
        self.0.dir.join(FILE_NAME)
    }

    fn layouts_dir(&self) -> PathBuf {
        self.0.dir.join("layouts")
    }

    /// The layouts without the player's checklists.
    fn originals(&self) -> (Layouts, Vec<String>) {
        Layouts::with_overrides(&self.layouts_dir())
    }

    fn read_page(&self) -> io::Result<ChecklistsPage> {
        let (lists, damaged) = match self.read()? {
            Saved::Lists(lists) => (lists, false),
            Saved::Damaged(_) => (Checklists::default(), true),
        };
        let saved_at = std::fs::metadata(self.path())
            .and_then(|m| m.modified())
            .ok()
            .filter(|_| !damaged)
            .map(unix_ms);
        Ok(ChecklistsPage {
            lists: lists.lists(&self.originals().0),
            saved_at,
            damaged,
        })
    }

    /// The file's lists. An error means the file is there but couldn't be opened.
    fn read(&self) -> io::Result<Saved> {
        let bytes = match std::fs::read(self.path()) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(Saved::Lists(Checklists::default()));
            }
            Err(error) => return Err(error),
        };
        let parsed = std::str::from_utf8(&bytes)
            .map_err(|error| error.to_string())
            .and_then(|text| Checklists::parse(text).map_err(|error| error.to_string()));
        Ok(match parsed {
            Ok(lists) => Saved::Lists(lists),
            Err(problem) => {
                warn!("{FILE_NAME} is damaged, using the original checklists: {problem}");
                Saved::Damaged(bytes)
            }
        })
    }

    /// Writes a new file and swaps it in, so a crash halfway can't damage the lists.
    fn write(&self, lists: &Checklists) -> io::Result<()> {
        std::fs::create_dir_all(&self.0.dir)?;
        let fresh = self.0.dir.join("checklists.toml.new");
        std::fs::write(&fresh, lists.to_toml())?;
        std::fs::rename(&fresh, self.path())
    }

    /// Keeps a damaged file as `checklists.damaged.toml` (then `checklists.damaged-2.toml`, and
    /// so on), unless a copy with the same content is there already.
    fn keep_copy(&self, bytes: &[u8]) -> io::Result<()> {
        for n in 1.. {
            let name = match n {
                1 => "checklists.damaged.toml".to_owned(),
                n => format!("checklists.damaged-{n}.toml"),
            };
            let path = self.0.dir.join(name);
            match std::fs::read(&path) {
                Ok(copy) if copy == bytes => return Ok(()),
                Ok(_) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    return std::fs::write(&path, bytes);
                }
                Err(error) => return Err(error),
            }
        }
        unreachable!("there is always a next number")
    }
}

fn unix_ms(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests;
