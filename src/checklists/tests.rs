use super::*;

fn add(text: &str) -> Edit {
    Edit::Add {
        list: "eva".into(),
        text: text.into(),
    }
}

/// The EVA list's words on the devices.
fn eva(layouts: &watch::Receiver<Layouts>) -> Vec<String> {
    use doreenos_core::{context::Context, layout::Body};
    let layouts = layouts.borrow();
    let panels = &layouts.get(Context::Eva).unwrap().panels;
    panels
        .iter()
        .find_map(|p| match &p.body {
            Body::Procedure { rows, .. } => Some(rows.iter().map(|r| r.text.clone()).collect()),
            _ => None,
        })
        .unwrap()
}

#[test]
fn an_edit_shows_at_once_and_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (store, layouts) = ChecklistStore::new(dir.path());
    assert_eq!(store.page().unwrap().saved_at, None);
    let page = store.edit(&add("Wave at the ship")).unwrap();
    assert!(page.saved_at.is_some() && !page.damaged);
    assert_eq!(eva(&layouts).last().unwrap(), "Wave at the ship");
    assert_eq!(
        store.count(),
        ChecklistCount {
            edited: 1,
            total: 9
        }
    );

    let (again, layouts) = ChecklistStore::new(dir.path());
    assert_eq!(eva(&layouts).last().unwrap(), "Wave at the ship");
    assert_eq!(again.page().unwrap(), page);
}

#[test]
fn a_refused_edit_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _layouts) = ChecklistStore::new(dir.path());
    let error = store.edit(&add("")).unwrap_err();
    assert_eq!(error.to_string(), "A step needs some words");
    assert!(!dir.path().join(FILE_NAME).exists());
}

#[test]
fn a_damaged_file_is_copied_and_the_originals_are_used() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(FILE_NAME);
    let copy = dir.path().join("checklists.damaged.toml");
    std::fs::write(&file, b"version = 1\n\xff\xfe").unwrap();
    let (store, layouts) = ChecklistStore::new(dir.path());
    assert_eq!(eva(&layouts).len(), 5);
    let page = store.page().unwrap();
    assert!(page.damaged && page.saved_at.is_none());
    assert_eq!(std::fs::read(&copy).unwrap(), b"version = 1\n\xff\xfe");

    // Reading it again makes no second copy, and OK takes the damaged file away.
    store.reload();
    assert!(!store.dismiss_damaged().unwrap().damaged);
    assert!(!file.exists() && copy.exists());
    assert!(!dir.path().join("checklists.damaged-2.toml").exists());

    // Another damaged file gets its own copy; an edit then starts from the originals.
    std::fs::write(&file, "nonsense").unwrap();
    let page = store.edit(&add("Mine")).unwrap();
    assert!(!page.damaged);
    assert_eq!(eva(&layouts).len(), 6);
    let second = std::fs::read(dir.path().join("checklists.damaged-2.toml")).unwrap();
    assert_eq!(second, b"nonsense");
}

#[test]
fn a_file_changed_from_outside_changes_the_stamp_and_reloads() {
    let dir = tempfile::tempdir().unwrap();
    let (store, layouts) = ChecklistStore::new(dir.path());
    let before = store.stamp();
    std::fs::write(
        dir.path().join(FILE_NAME),
        "version = 1\n[checklists.eva]\nsteps = [{ id = \"oxygen\" }]",
    )
    .unwrap();
    assert_ne!(store.stamp(), before);
    store.reload();
    // The other original steps count as new ones, so they are hidden.
    assert_eq!(eva(&layouts), ["O2 above safe return"]);
}
