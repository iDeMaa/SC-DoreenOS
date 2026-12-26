// The program is a small shell script here, so these run where there is a shell.
#![cfg(unix)]

use super::*;
use std::sync::Arc;

const QUICK: Pace = Pace {
    rest: Duration::from_millis(5),
    good: Duration::from_secs(60),
    end: Duration::from_millis(500),
};

/// The VR switch with `script` in the place of the panel's program.
fn started(dir: &Path, script: &'static str) -> Arc<Vr> {
    let vr = Arc::new(Vr::load(dir));
    let kept = vr.clone();
    let folder = dir.to_owned();
    tokio::spawn(async move {
        let program = || {
            let mut shell = command(Path::new("sh"));
            shell.args(["-c", script]).current_dir(&folder);
            shell
        };
        kept.keep(QUICK, program, || {}).await;
    });
    vr
}

async fn wait_for(vr: &Vr, state: State) {
    let wait = async {
        while vr.state() != state {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    };
    let waited = tokio::time::timeout(Duration::from_secs(5), wait).await;
    assert!(waited.is_ok(), "still {:?}, not {state:?}", vr.state());
}

fn starts(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join("starts")).map_or(0, |text| text.lines().count())
}

#[tokio::test]
async fn off_by_default_and_then_nothing_runs() {
    let dir = tempfile::tempdir().unwrap();
    let vr = started(dir.path(), "echo x >> starts");
    tokio::time::sleep(Duration::from_millis(50)).await;

    assert!(!vr.is_on());
    assert_eq!((vr.state(), starts(dir.path())), (State::Off, 0));
}

#[tokio::test]
async fn the_switch_starts_and_ends_the_panel_and_is_remembered() {
    let dir = tempfile::tempdir().unwrap();
    // As the panel does: the token first, then until the input closes.
    let script = "read token; echo $token > token; echo shown; cat; echo bye > ended";
    let vr = started(dir.path(), script);

    vr.turn(true).unwrap();
    wait_for(&vr, State::Shown).await;
    let given = std::fs::read_to_string(dir.path().join("token")).unwrap();
    let ours = vr
        .token
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .as_str()
        .to_owned();
    assert_eq!(given.trim(), ours);
    assert!(Vr::load(dir.path()).is_on());

    vr.turn(false).unwrap();
    wait_for(&vr, State::Off).await;
    assert!(dir.path().join("ended").exists(), "it ended by itself");
    assert!(vr.token.lock().unwrap().is_none());
    assert!(!Vr::load(dir.path()).is_on());
}

#[tokio::test]
async fn a_panel_that_hangs_is_ended() {
    let dir = tempfile::tempdir().unwrap();
    let vr = started(dir.path(), "echo shown; exec sleep 60");
    vr.turn(true).unwrap();
    wait_for(&vr, State::Shown).await;

    vr.turn(false).unwrap();
    wait_for(&vr, State::Off).await;
}

#[tokio::test]
async fn after_a_crash_it_tries_three_times_and_then_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let vr = started(dir.path(), "echo x >> starts; exit 1");
    vr.turn(true).unwrap();
    wait_for(&vr, State::Stopped).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(starts(dir.path()), 3);

    // Off and on starts over.
    vr.turn(false).unwrap();
    wait_for(&vr, State::Off).await;
    vr.turn(true).unwrap();
    wait_for(&vr, State::Stopped).await;
    assert_eq!(starts(dir.path()), 6);

    // So does "Try again".
    vr.try_again();
    while starts(dir.path()) < 9 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    wait_for(&vr, State::Stopped).await;
}

#[tokio::test]
async fn steamvr_closing_is_no_crash() {
    let dir = tempfile::tempdir().unwrap();
    let vr = started(dir.path(), "echo x >> starts");
    vr.turn(true).unwrap();
    while starts(dir.path()) < 8 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_ne!(vr.state(), State::Stopped);
}

#[test]
fn the_window_reads_the_states_like_this() {
    let json = |state: State| serde_json::to_string(&state).unwrap();
    // As ui/pages/settings.js reads them.
    assert_eq!(json(State::NoHands), r#"{"name":"no_hands"}"#);
    assert_eq!(json(State::Again(2)), r#"{"name":"again","start":2}"#);
}
