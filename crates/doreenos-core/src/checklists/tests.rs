use super::*;
use crate::layout::Layout;

const NOW: i64 = 1_800_000_000_000;

fn list<'a>(lists: &'a [Checklist], id: &str) -> &'a Checklist {
    lists.iter().find(|l| l.id == id).unwrap()
}

/// The approach list's shown steps, as the device gets them.
fn on_device(checklists: &Checklists) -> Vec<RowSpec> {
    let mut layouts = Layouts::built_in();
    checklists.apply(&mut layouts);
    original(&layouts, "approach").unwrap().1.to_vec()
}

fn ids(rows: &[RowSpec]) -> Vec<&str> {
    rows.iter().map(|r| r.id.as_str()).collect()
}

fn add(text: &str) -> Edit {
    Edit::Add {
        list: "approach".into(),
        text: text.into(),
    }
}

fn delete(step: &str) -> Edit {
    Edit::Delete {
        list: "approach".into(),
        step: step.into(),
    }
}

fn hide(step: &str, hidden: bool) -> Edit {
    Edit::SetHidden {
        list: "approach".into(),
        step: step.into(),
        hidden,
    }
}

fn reword(step: &str, text: &str) -> Edit {
    Edit::Reword {
        list: "approach".into(),
        step: step.into(),
        text: text.into(),
    }
}

fn move_to(step: &str, to: usize) -> Edit {
    Edit::Move {
        list: "approach".into(),
        step: step.into(),
        to,
    }
}

/// Makes every change, each of which must work.
fn edited(edits: &[Edit]) -> Checklists {
    let mut checklists = Checklists::default();
    for edit in edits {
        checklists.edit(&Layouts::built_in(), edit, NOW).unwrap();
    }
    checklists
}

fn refused(checklists: &mut Checklists, edit: &Edit) -> EditError {
    let before = checklists.clone();
    let error = checklists
        .edit(&Layouts::built_in(), edit, NOW)
        .unwrap_err();
    assert_eq!(*checklists, before, "a refused change must change nothing");
    error
}

/// Step ids are in the players' files and in the ticks on their devices. Renaming one loses a
/// player's step, so this test changes only when a step is added or removed.
#[test]
fn the_original_steps_keep_their_permanent_ids() {
    let layouts = Layouts::built_in();
    let found: Vec<(&str, String)> = LISTS
        .iter()
        .map(|(id, ..)| (*id, ids(original(&layouts, id).unwrap().1).join(" ")))
        .collect();
    let expected = [
        (
            "preflight",
            "crew_aboard main_power engines doors locks fuel quantum_fuel hull cargo clearance",
        ),
        (
            "shutdown",
            "landed gear weapons_off lights_off engines_off flight_logged",
        ),
        ("cruise", "gear fuel quantum_fuel shields hull route"),
        (
            "prejump",
            "destination quantum_fuel gear spool calibration crew_seated",
        ),
        (
            "arrival",
            "gear lights return_fuel crew_seated hailed approach_briefed",
        ),
        (
            "approach",
            "clearance speed gear prox_assist crew_briefed lights doors touchdown",
        ),
        ("away_team", "helmet medpen_ammo comms ship_locked"),
        ("eva", "helmet buddy_check oxygen ship_in_sight exit_point"),
        ("downed", "call_crew beacon location wait_medic"),
    ]
    .map(|(id, steps)| (id, steps.to_owned()));
    assert_eq!(found, expected);
}

#[test]
fn the_original_words_fit_the_limits() {
    for list in Checklists::default().lists(&Layouts::built_in()) {
        assert!(!list.edited);
        assert!(list.shown() <= MAX_SHOWN, "{}", list.id);
        for step in &list.steps {
            assert!(step.text.chars().count() <= MAX_CHARS, "{}", step.text);
        }
    }
}

#[test]
fn an_edited_list_replaces_the_original_on_its_page_only() {
    let checklists = edited(&[
        add("  Ramp cameras\n checked "),
        move_to("own-1800000000000", 5),
        reword("clearance", "Hangar assigned"),
        hide("prox_assist", true),
        delete("crew_briefed"),
    ]);
    let rows = on_device(&checklists);
    assert_eq!(
        ids(&rows),
        [
            "clearance",
            "speed",
            "gear",
            "own-1800000000000",
            "lights",
            "doors",
            "touchdown"
        ]
    );
    assert_eq!(rows[0].text, "Hangar assigned");
    assert_eq!(rows[3].text, "Ramp cameras checked");
    assert!(matches!(rows[3].kind, RowKind::Check));
    // A step the game ticks keeps its test, value and button.
    assert_eq!(rows[2].press, "gear");
    assert!(matches!(rows[2].kind, RowKind::When { value: Some(_), .. }));

    let lists = checklists.lists(&Layouts::built_in());
    let changed: Vec<&str> = lists
        .iter()
        .filter(|l| l.edited)
        .map(|l| l.id.as_str())
        .collect();
    assert_eq!(changed, ["approach"]);
    let approach = list(&lists, "approach");
    assert_eq!((approach.steps.len(), approach.shown()), (8, 7));
    assert!(approach.steps[3].hidden, "a hidden step keeps its place");
}

#[test]
fn a_saved_file_reads_back_the_same() {
    let checklists = edited(&[
        add("Say \"o7\" = 100 % # done"),
        hide("speed", true),
        delete("clearance"),
    ]);
    let text = checklists.to_toml();
    assert_eq!(Checklists::parse(&text).unwrap(), checklists, "{text}");
    // Only the changed list is in there.
    assert!(!text.contains("preflight"), "{text}");
    assert_eq!(
        Checklists::parse(&Checklists::default().to_toml()).unwrap(),
        Checklists::default()
    );
}

#[test]
fn deleting_and_bringing_back_a_step_is_no_change() {
    let mut checklists = edited(&[delete("crew_briefed")]);
    let back = Edit::Restore {
        list: "approach".into(),
        step: "crew_briefed".into(),
        text: "Crew briefed, seats taken".into(),
        to: 4,
    };
    checklists.edit(&Layouts::built_in(), &back, NOW).unwrap();
    assert_eq!(checklists, Checklists::default());
    assert_eq!(refused(&mut checklists, &back), EditError::CantRestore);

    // Only a step the player ticks can be deleted, so only such a step comes back.
    for step in ["nonsense", "gear"] {
        let edit = Edit::Restore {
            list: "approach".into(),
            step: step.into(),
            text: "x".into(),
            to: 0,
        };
        assert_eq!(refused(&mut checklists, &edit), EditError::CantRestore);
    }
}

#[test]
fn reset_brings_back_the_exact_original() {
    let checklists = edited(&[
        add("Mine"),
        delete("clearance"),
        hide("gear", true),
        Edit::Reset {
            list: "approach".into(),
        },
    ]);
    assert_eq!(checklists, Checklists::default());
}

#[test]
fn steps_the_game_ticks_can_only_move_and_hide() {
    let mut checklists = Checklists::default();
    assert_eq!(
        refused(&mut checklists, &reword("gear", "Wheels out")),
        EditError::GameStep
    );
    assert_eq!(
        refused(&mut checklists, &delete("gear")),
        EditError::GameStep
    );
    // Words for such a step in the file are ignored.
    let by_hand = Checklists::parse(
        "version = 1\n[checklists.approach]\nsteps = [{ id = \"gear\", text = \"Wheels out\" }]",
    )
    .unwrap();
    assert_eq!(on_device(&by_hand)[0].text, "Landing gear down");
}

#[test]
fn words_have_limits() {
    let mut checklists = Checklists::default();
    assert_eq!(refused(&mut checklists, &add(" \n ")), EditError::Empty);
    assert_eq!(
        refused(&mut checklists, &add(&"é".repeat(MAX_CHARS + 1))),
        EditError::TooLong
    );
    edited(&[add(&"é".repeat(MAX_CHARS))]);
}

#[test]
fn a_list_shows_twelve_steps_at_most_and_one_at_least() {
    let mut full = edited(&["1", "2", "3", "4"].map(add));
    assert_eq!(on_device(&full).len(), MAX_SHOWN);
    assert_eq!(refused(&mut full, &add("5")), EditError::Full);
    let originals = Layouts::built_in();
    full.edit(&originals, &hide("gear", true), NOW).unwrap();
    full.edit(&originals, &add("5"), NOW).unwrap();
    assert_eq!(refused(&mut full, &hide("gear", false)), EditError::Full);

    let mut last = edited(&[
        delete("crew_briefed"),
        hide("speed", true),
        hide("gear", true),
        hide("prox_assist", true),
        hide("lights", true),
        hide("doors", true),
        hide("touchdown", true),
    ]);
    assert_eq!(ids(&on_device(&last)), ["clearance"]);
    assert_eq!(
        refused(&mut last, &delete("clearance")),
        EditError::LastStep
    );
    assert_eq!(
        refused(&mut last, &hide("clearance", true)),
        EditError::LastStep
    );
}

#[test]
fn new_steps_never_share_an_id() {
    let checklists = edited(&[add("One"), add("Two")]);
    let rows = on_device(&checklists);
    assert_eq!(rows[8].id, "own-1800000000000");
    assert_eq!(rows[9].id, "own-1800000000001");
}

#[test]
fn unknown_lists_and_steps_are_refused() {
    let mut checklists = Checklists::default();
    let reset = Edit::Reset {
        list: "readiness".into(),
    };
    assert_eq!(refused(&mut checklists, &reset), EditError::NoList);
    assert_eq!(
        refused(&mut checklists, &move_to("nope", 0)),
        EditError::NoStep
    );
}

/// The approach page as another DoreenOS version (or a layout file) has it.
fn other_version(rows: &str) -> Layouts {
    let mut layouts = Layouts::built_in();
    *layouts.get_mut(Context::Approach).unwrap() = Layout::parse(&format!(
        "[[panel]]\nid = \"procedure\"\nkind = \"procedure\"\nrows = [{rows}]"
    ))
    .unwrap();
    layouts
}

#[test]
fn a_new_original_step_starts_hidden_and_a_deleted_one_stays_away() {
    let old = other_version(
        r#"{ id = "a", text = "A", check = true }, { id = "b", text = "B", check = true },
           { id = "c", text = "C", check = true }"#,
    );
    let mut checklists = Checklists::default();
    checklists.edit(&old, &delete("b"), NOW).unwrap();
    let newer = other_version(
        r#"{ id = "a", text = "A, new words", check = true }, { id = "b", text = "B", check = true },
           { id = "new", text = "New", check = true }, { id = "c", text = "C", check = true }"#,
    );
    let steps: Vec<(String, String, bool)> = list(&checklists.lists(&newer), "approach")
        .steps
        .iter()
        .map(|s| (s.id.clone(), s.text.clone(), s.hidden))
        .collect();
    let step = |id: &str, text: &str, hidden| (id.to_owned(), text.to_owned(), hidden);
    assert_eq!(
        steps,
        [
            step("a", "A", false),
            step("new", "New", true),
            step("c", "C", false)
        ]
    );
}

#[test]
fn a_list_with_nothing_left_shows_the_original() {
    let checklists = Checklists::parse(
        "version = 1\n[checklists.approach]\nsteps = [{ id = \"gone\" }, { id = \"gear\", hidden = true }]",
    )
    .unwrap();
    assert_eq!(on_device(&checklists).len(), 8);
}

#[test]
fn damaged_and_newer_files_are_refused() {
    for bad in ["", "version = ", "version = 1\nlists = 3"] {
        assert!(
            matches!(Checklists::parse(bad), Err(FileError::Toml(_))),
            "{bad}"
        );
    }
    assert_eq!(
        Checklists::parse("version = 2\nper_ship = true"),
        Err(FileError::Newer(2))
    );
    assert_eq!(
        Checklists::parse(
            "version = 1\n[checklists.eva]\nsteps = [{ id = \"a\" }, { id = \"a\" }]"
        ),
        Err(FileError::Twice("a".into()))
    );
}
