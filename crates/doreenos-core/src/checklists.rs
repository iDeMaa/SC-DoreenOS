//! The player's own checklists.
//!
//! `checklists.toml` holds only the lists the player changed: the steps in their order, which
//! ones are hidden, and the words of the steps they tick by hand. [`Checklists::apply`] puts
//! those lists into the page layouts, so a device gets them in the same form as the originals.
//! A step the game ticks always keeps its own words, test, value and button.

use crate::context::Context;
use crate::layout::{Body, Layouts, PanelSpec, RowKind, RowSpec};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The most characters in a step, so it fits on a phone.
pub const MAX_CHARS: usize = 32;

/// The most steps a checklist shows.
pub const MAX_SHOWN: usize = 12;

/// The file's version. A file with a higher one comes from a newer DoreenOS.
const VERSION: u32 = 1;

/// The ids of the player's own steps start with this.
const OWN_PREFIX: &str = "own-";

/// Written above the lists, so someone opening the file knows what it is.
const HEADER: &str = "# Your DoreenOS checklists. Change them in DoreenOS on your PC, under Checklists.\n\
                      # Only the lists you changed are in here. Leave the ids and the version alone.\n\n";

/// Every checklist the player can change, in the editor's order: id, page, panel. The ids are
/// in saved files, so they never change. Readiness (Combat) is a status display and Refuel's
/// page is switched off, so both stay out.
const LISTS: [(&str, Context, &str); 9] = [
    ("preflight", Context::Landed, "preflight"),
    ("shutdown", Context::Landed, "shutdown"),
    ("cruise", Context::Flight, "procedure"),
    ("prejump", Context::Quantum, "prejump"),
    ("arrival", Context::Quantum, "arrival"),
    ("approach", Context::Approach, "procedure"),
    ("away_team", Context::OnFoot, "procedure"),
    ("eva", Context::Eva, "procedure"),
    ("downed", Context::Downed, "procedure"),
];

/// Who ticks a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TickedBy {
    /// The player, on the device. These can be reworded and deleted.
    You,
    /// The game. These can only be moved and hidden.
    Game,
}

/// One checklist as the editor shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Checklist {
    /// Its id, for [`Edit`].
    pub id: String,
    /// Its name, such as "Approach & landing".
    pub title: String,
    /// The page that shows it.
    pub page: Context,
    /// Whether it differs from the original.
    pub edited: bool,
    /// Every step in order, hidden ones too.
    pub steps: Vec<Step>,
}

impl Checklist {
    /// How many steps the device shows.
    pub fn shown(&self) -> usize {
        self.steps.iter().filter(|s| !s.hidden).count()
    }
}

/// One step of a [`Checklist`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    /// Permanent id, unique in its list.
    pub id: String,
    /// The words.
    pub text: String,
    /// Who ticks it.
    pub ticked_by: TickedBy,
    /// Kept in the list, but not on the device.
    pub hidden: bool,
}

/// One change to a checklist. `list` and `step` are ids; a place counts every step from 0,
/// hidden ones too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Edit {
    /// Adds a step the player ticks, at the end.
    Add {
        /// The list.
        list: String,
        /// The words.
        text: String,
    },
    /// Changes the words of a step the player ticks.
    Reword {
        /// The list.
        list: String,
        /// The step.
        step: String,
        /// The new words.
        text: String,
    },
    /// Deletes a step the player ticks.
    Delete {
        /// The list.
        list: String,
        /// The step.
        step: String,
    },
    /// Undoes a [`Edit::Delete`]: the step comes back with its id, so its ticks still count.
    Restore {
        /// The list.
        list: String,
        /// The deleted step's id.
        step: String,
        /// Its words.
        text: String,
        /// Its old place.
        to: usize,
    },
    /// Moves a step.
    Move {
        /// The list.
        list: String,
        /// The step.
        step: String,
        /// Its new place, counted without the step itself.
        to: usize,
    },
    /// Takes a step off the device, or brings it back.
    SetHidden {
        /// The list.
        list: String,
        /// The step.
        step: String,
        /// Whether it is hidden.
        hidden: bool,
    },
    /// Brings the original list back. The player's own steps in it are gone.
    Reset {
        /// The list.
        list: String,
    },
}

impl Edit {
    /// The list it changes.
    pub fn list(&self) -> &str {
        match self {
            Edit::Add { list, .. }
            | Edit::Reword { list, .. }
            | Edit::Delete { list, .. }
            | Edit::Restore { list, .. }
            | Edit::Move { list, .. }
            | Edit::SetHidden { list, .. }
            | Edit::Reset { list } => list,
        }
    }
}

/// Why an [`Edit`] was refused. The messages are meant for the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    /// The list isn't there, such as when a layout file of the player's own leaves it out.
    #[error("This checklist isn't there")]
    NoList,
    /// The step isn't there (any more).
    #[error("This step isn't in the list any more")]
    NoStep,
    /// A restored step is already back, or never was one the player can tick.
    #[error("This step can't be brought back")]
    CantRestore,
    /// No words.
    #[error("A step needs some words")]
    Empty,
    /// Too many characters.
    #[error("A step can have {MAX_CHARS} characters at most")]
    TooLong,
    /// The list is full.
    #[error("A checklist shows {MAX_SHOWN} steps at most")]
    Full,
    /// The last shown step.
    #[error("The last step stays")]
    LastStep,
    /// Reword or delete on a step the game ticks.
    #[error("The game ticks this step, so you can only move or hide it")]
    GameStep,
}

/// A checklists file that can't be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FileError {
    /// Not valid TOML, or a key DoreenOS doesn't know.
    #[error("{0}")]
    Toml(String),
    /// Written by a newer DoreenOS.
    #[error("it comes from a newer DoreenOS (version {0})")]
    Newer(u32),
    /// The same id twice.
    #[error("`{0}` is in there twice")]
    Twice(String),
}

/// The lists the player changed, by list id. Empty means every list is the original.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checklists {
    lists: BTreeMap<String, SavedList>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedList {
    /// Ids of the original steps the player deleted. An original step that is in neither list
    /// came with a newer DoreenOS.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    deleted: Vec<String>,
    #[serde(default)]
    steps: Vec<SavedStep>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedStep {
    id: String,
    /// The words. Only for steps the player ticks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    hidden: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u32,
    #[serde(default)]
    checklists: BTreeMap<String, SavedList>,
}

impl Checklists {
    /// Reads a checklists file.
    pub fn parse(text: &str) -> Result<Checklists, FileError> {
        // The version first: a newer file may hold keys this one doesn't know.
        #[derive(Deserialize)]
        struct Version {
            version: u32,
        }
        let toml_error = |e: toml::de::Error| FileError::Toml(e.to_string());
        let Version { version } = toml::from_str(text).map_err(toml_error)?;
        if version > VERSION {
            return Err(FileError::Newer(version));
        }
        let file: File = toml::from_str(text).map_err(toml_error)?;
        for list in file.checklists.values() {
            let mut seen = std::collections::HashSet::new();
            if let Some(step) = list.steps.iter().find(|s| !seen.insert(&s.id)) {
                return Err(FileError::Twice(step.id.clone()));
            }
        }
        Ok(Checklists {
            lists: file.checklists,
        })
    }

    /// The file's text.
    pub fn to_toml(&self) -> String {
        let file = File {
            version: VERSION,
            checklists: self.lists.clone(),
        };
        // Plain strings and flags always turn into TOML, so expect is safe here.
        let text = toml::to_string(&file).expect("checklists serialize");
        format!("{HEADER}{text}")
    }

    /// Every checklist with the player's changes, for the editor. `originals` are the layouts
    /// without them.
    pub fn lists(&self, originals: &Layouts) -> Vec<Checklist> {
        LISTS
            .iter()
            .filter_map(|(id, page, _)| {
                let (panel, rows) = original(originals, id)?;
                Some(Checklist {
                    id: (*id).to_string(),
                    title: panel.title.clone(),
                    page: *page,
                    edited: self.lists.contains_key(*id),
                    steps: self
                        .merged(id, rows)
                        .into_iter()
                        .map(|(row, hidden)| Step {
                            ticked_by: ticked_by(&row),
                            id: row.id,
                            text: row.text,
                            hidden,
                        })
                        .collect(),
                })
            })
            .collect()
    }

    /// Puts the player's lists into the layouts. A list with nothing left to show (its steps
    /// were taken out of a layout file) stays the original, so a page never has an empty box.
    pub fn apply(&self, layouts: &mut Layouts) {
        for (id, page, panel_id) in LISTS {
            if !self.lists.contains_key(id) {
                continue;
            }
            let panel = layouts
                .get_mut(page)
                .and_then(|l| l.panels.iter_mut().find(|p| p.id == panel_id));
            let Some(Body::Procedure { rows, .. }) = panel.map(|p| &mut p.body) else {
                continue;
            };
            let shown: Vec<RowSpec> = self
                .merged(id, rows)
                .into_iter()
                .filter_map(|(row, hidden)| (!hidden).then_some(row))
                .collect();
            if !shown.is_empty() {
                *rows = shown;
            }
        }
    }

    /// Makes one change. `now_ms` (Unix ms) becomes part of a new step's id, so an id is never
    /// used again and an old tick on a device can't land on a new step.
    pub fn edit(&mut self, originals: &Layouts, edit: &Edit, now_ms: i64) -> Result<(), EditError> {
        let list = edit.list();
        let (_, rows) = original(originals, list).ok_or(EditError::NoList)?;
        let before = self.merged(list, rows);
        let mut steps = before.clone();
        let shown = steps.iter().filter(|(_, hidden)| !hidden).count();
        let find = |step: &str| {
            before
                .iter()
                .position(|(row, _)| row.id == step)
                .ok_or(EditError::NoStep)
        };
        let find_yours = |step: &str| match find(step)? {
            at if ticked_by(&before[at].0) == TickedBy::Game => Err(EditError::GameStep),
            at => Ok(at),
        };

        match edit {
            Edit::Add { text, .. } => {
                let text = clean(text)?;
                if shown >= MAX_SHOWN {
                    return Err(EditError::Full);
                }
                let id = (now_ms..)
                    .map(|n| format!("{OWN_PREFIX}{n}"))
                    .find(|id| find(id).is_err())
                    .expect("a free id");
                steps.push((yours(id, text), false));
            }
            Edit::Reword { step, text, .. } => steps[find_yours(step)?].0.text = clean(text)?,
            Edit::Delete { step, .. } => {
                let at = find_yours(step)?;
                if shown == 1 && !steps[at].1 {
                    return Err(EditError::LastStep);
                }
                steps.remove(at);
            }
            Edit::Restore { step, text, to, .. } => {
                let known = match rows.iter().find(|r| r.id == *step) {
                    Some(row) => ticked_by(row) == TickedBy::You,
                    None => step.starts_with(OWN_PREFIX),
                };
                if !known || find(step).is_ok() {
                    return Err(EditError::CantRestore);
                }
                if shown >= MAX_SHOWN {
                    return Err(EditError::Full);
                }
                let row = yours(step.clone(), clean(text)?);
                steps.insert((*to).min(steps.len()), (row, false));
            }
            Edit::Move { step, to, .. } => {
                let moved = steps.remove(find(step)?);
                steps.insert((*to).min(steps.len()), moved);
            }
            Edit::SetHidden { step, hidden, .. } => {
                let at = find(step)?;
                if steps[at].1 != *hidden {
                    if *hidden && shown == 1 {
                        return Err(EditError::LastStep);
                    }
                    if !*hidden && shown >= MAX_SHOWN {
                        return Err(EditError::Full);
                    }
                    steps[at].1 = *hidden;
                }
            }
            Edit::Reset { .. } => {
                self.lists.remove(list);
                return Ok(());
            }
        }

        // Back to the original by hand (such as after an undo): nothing to save.
        let same = steps.len() == rows.len()
            && steps
                .iter()
                .zip(rows)
                .all(|((step, hidden), row)| !hidden && step.id == row.id && step.text == row.text);
        if same {
            self.lists.remove(list);
            return Ok(());
        }
        let deleted = rows
            .iter()
            .filter(|r| !steps.iter().any(|(s, _)| s.id == r.id))
            .map(|r| r.id.clone())
            .collect();
        let steps = steps
            .into_iter()
            .map(|(row, hidden)| SavedStep {
                text: (ticked_by(&row) == TickedBy::You).then_some(row.text),
                id: row.id,
                hidden,
            })
            .collect();
        self.lists
            .insert(list.to_string(), SavedList { deleted, steps });
        Ok(())
    }

    /// A list's steps with the player's changes, and whether each is hidden.
    fn merged(&self, list: &str, originals: &[RowSpec]) -> Vec<(RowSpec, bool)> {
        let Some(saved) = self.lists.get(list) else {
            return originals.iter().map(|r| (r.clone(), false)).collect();
        };
        let mut steps: Vec<(RowSpec, bool)> = saved
            .steps
            .iter()
            .filter_map(|step| {
                let original = originals.iter().find(|r| r.id == step.id);
                let row = match (original, &step.text) {
                    (Some(row), _) if ticked_by(row) == TickedBy::Game => row.clone(),
                    (_, Some(text)) => yours(step.id.clone(), text.clone()),
                    (Some(row), None) => row.clone(),
                    // A step the game ticked that this DoreenOS no longer has.
                    (None, None) => return None,
                };
                Some((row, step.hidden))
            })
            .collect();
        // Original steps this list doesn't know came with a newer DoreenOS. They start hidden,
        // after the step they follow in the original.
        for (i, row) in originals.iter().enumerate() {
            if saved.deleted.contains(&row.id) || steps.iter().any(|(s, _)| s.id == row.id) {
                continue;
            }
            let after = originals[..i]
                .iter()
                .rev()
                .find_map(|r| steps.iter().position(|(s, _)| s.id == r.id));
            steps.insert(after.map_or(0, |at| at + 1), (row.clone(), true));
        }
        steps
    }
}

/// A list's panel in the layouts, and its rows.
fn original<'a>(layouts: &'a Layouts, list: &str) -> Option<(&'a PanelSpec, &'a [RowSpec])> {
    let (_, page, panel) = LISTS.iter().find(|(id, ..)| *id == list)?;
    let panel = layouts.get(*page)?.panels.iter().find(|p| p.id == *panel)?;
    match &panel.body {
        Body::Procedure { rows, .. } => Some((panel, rows)),
        _ => None,
    }
}

fn ticked_by(row: &RowSpec) -> TickedBy {
    match row.kind {
        RowKind::Check => TickedBy::You,
        RowKind::When { .. } => TickedBy::Game,
    }
}

/// A step the player ticks.
fn yours(id: String, text: String) -> RowSpec {
    RowSpec {
        id,
        text,
        kind: RowKind::Check,
        press: String::new(),
    }
}

/// The words on one line, without spare spaces.
fn clean(text: &str) -> Result<String, EditError> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.chars().count() {
        0 => Err(EditError::Empty),
        n if n > MAX_CHARS => Err(EditError::TooLong),
        _ => Ok(text),
    }
}

#[cfg(test)]
mod tests;
