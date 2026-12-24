//! Black-box tests for `doreenos::start_in` and `Game::from_arg`: the same calls the terminal
//! program and the tray app make, with a temporary settings folder and an in-memory store.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use doreenos::{
    Game, PASSPHRASE_KEY, Running, check_passphrase, save_passphrase, start_in,
    start_with_mock_interval,
};
use doreenos_link::store::{MemoryStore, SecretStore};
use sc_telemetry_mock::MockServer;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[test]
fn mock_flag_means_the_fake_game() {
    assert!(matches!(
        Game::from_arg(Some("--mock".to_owned())),
        Game::Mock
    ));
}

#[test]
fn any_other_argument_is_the_passphrase() {
    let game = Game::from_arg(Some("my-passphrase".to_owned()));
    assert!(matches!(game, Game::Live { passphrase, .. } if passphrase == "my-passphrase"));
}

#[test]
fn mock_with_a_name_plays_one_scenario_and_replay_plays_a_file() {
    assert_eq!(
        Game::from_arg(Some("--mock=eva".to_owned())),
        Game::Scenario("eva".to_owned())
    );
    assert_eq!(
        Game::from_arg(Some("--replay=run.sctel".to_owned())),
        Game::Replay("run.sctel".into())
    );
}

#[test]
fn the_sign_in_start_flag_is_not_a_passphrase() {
    let game = Game::parse([doreenos::AUTOSTART_ARG.to_owned()]);
    assert_eq!(
        game,
        Game::Live {
            passphrase: String::new(),
            record: None,
        }
    );
}

#[test]
fn record_goes_with_the_live_game_in_any_order() {
    let game = Game::parse(["--record=run.sctel".to_owned(), "pass".to_owned()]);
    assert_eq!(
        game,
        Game::Live {
            passphrase: "pass".to_owned(),
            record: Some("run.sctel".into()),
        }
    );
    assert!(!game.is_fake());
    assert!(Game::Mock.is_fake());
}

#[tokio::test]
async fn an_unknown_scenario_names_the_known_ones() {
    let dir = tempfile::tempdir().unwrap();
    let error = start_in(
        Game::Scenario("nope".to_owned()),
        dir.path(),
        Arc::new(MemoryStore::default()),
    )
    .await
    .err()
    .expect("an unknown scenario must not start");
    let text = format!("{error:#}");
    assert!(text.contains("nope") && text.contains("eva"), "{text}");
}

#[tokio::test]
async fn a_recording_replays_frame_for_frame() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("settings.toml"),
        "link_ip = \"127.0.0.1\"\nhttps_port = 0\nhttp_port = 0\n",
    )
    .unwrap();
    // Record a live session against a fake game on the game's side.
    let frames = (doreenos_core::scenarios::find("eva").unwrap().frames)();
    let game = MockServer::builder()
        .frames(frames.clone())
        // The link keeps only the newest frame. Windows timers tick about every 16 ms, so
        // frames sent faster than that are mostly skipped there and the check below fails.
        .interval(Duration::from_millis(25))
        .end_stream()
        .passphrase("secret")
        .start()
        .await;
    let file = dir.path().join("run.sctel");
    let (senders, receivers) = sc_telemetry_client::stream::channels();
    let task = sc_telemetry_client::stream::spawn(
        sc_telemetry_client::stream::Dial {
            addr: game.addr().to_string(),
            passphrase: sc_telemetry_client::Passphrase::parse("secret").unwrap(),
            after_rejection: false,
            fast_until: None,
        },
        senders,
    );
    let recorder = tokio::spawn(doreenos::record_frames(
        file.clone(),
        receivers.frames.clone(),
    ));
    tokio::time::timeout(Duration::from_secs(10), async {
        while game.counters().frames_sent < frames.len() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    task.abort();
    drop(receivers);
    let _ = tokio::time::timeout(Duration::from_secs(2), recorder).await;

    let recorded = sc_telemetry_mock::capture::read_file(&file).unwrap();
    // The link may skip a frame under load, but never invents or reorders one.
    assert!(
        recorded.len() > frames.len() / 2,
        "only {} frames",
        recorded.len()
    );
    assert!(recorded.iter().all(|f| frames.contains(f)));

    // And --replay plays it.
    let running = start_in(
        Game::Replay(file),
        dir.path(),
        Arc::new(MemoryStore::default()),
    )
    .await
    .unwrap();
    assert!(running.mock_frames_sent().is_some());
}

#[test]
fn no_argument_means_live_with_an_empty_passphrase() {
    let game = Game::from_arg(None);
    assert!(matches!(game, Game::Live { passphrase, .. } if passphrase.is_empty()));
}

/// Starts DoreenOS in mock mode on this PC only, on free ports picked by the system.
/// Returns the folder too: it must live as long as the test, or it's deleted early.
async fn start_mock() -> (Running, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("settings.toml"),
        "link_ip = \"127.0.0.1\"\nhttps_port = 0\nhttp_port = 0\n",
    )
    .unwrap();
    let running = start_in(Game::Mock, dir.path(), Arc::new(MemoryStore::default()))
        .await
        .unwrap();
    (running, dir)
}

/// "http://127.0.0.1:1234" becomes 127.0.0.1:1234.
fn addr_of(url: &str) -> SocketAddr {
    url.split("://").nth(1).unwrap().parse().unwrap()
}

/// Sends a bare HTTP/1.0 GET and returns the whole response as text.
async fn http_get(addr: SocketAddr, path: &str) -> String {
    let mut socket = TcpStream::connect(addr).await.unwrap();
    socket
        .write_all(format!("GET {path} HTTP/1.0\r\nHost: {addr}\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut response = String::new();
    socket.read_to_string(&mut response).await.unwrap();
    response
}

#[tokio::test]
async fn start_serves_the_helper_page_and_writes_the_ca() {
    let (running, dir) = start_mock().await;

    let response = http_get(addr_of(&running.setup_url), "/ca.crt").await;

    assert!(response.starts_with("HTTP/1.0 200"), "{response}");
    assert!(response.contains("BEGIN CERTIFICATE"));
    assert!(dir.path().join("ca.crt").exists());
    assert!(running.app_url.starts_with("https://127.0.0.1:"));
}

#[tokio::test]
async fn start_plays_the_mock_flight_into_the_views() {
    let (running, _dir) = start_mock().await;
    let mut views = running.views.clone();

    // The scripted flight changes the page within a few seconds.
    let changed = tokio::time::timeout(Duration::from_secs(10), views.changed()).await;

    assert!(changed.is_ok(), "no page change within 10 s");
    assert!(views.borrow().auto.rev > 0);
}

#[tokio::test]
async fn dropping_running_stops_the_servers() {
    let (running, _dir) = start_mock().await;
    let app = addr_of(&running.app_url);
    let helper = addr_of(&running.setup_url);
    assert!(TcpStream::connect(app).await.is_ok());

    drop(running);

    // An aborted task stops at its next await, so give it a moment.
    let mut both_closed = false;
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if TcpStream::connect(app).await.is_err() && TcpStream::connect(helper).await.is_err() {
            both_closed = true;
            break;
        }
    }
    assert!(both_closed, "a server still accepts connections after drop");
}

/// The design's safety test: a whole mock flight, with every button action allowed and the
/// gate running, but nobody tapping. The game must see zero actions.
#[tokio::test]
async fn a_whole_flight_without_taps_fires_no_action() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("settings.toml"),
        "link_ip = \"127.0.0.1\"\nhttps_port = 0\nhttp_port = 0\n",
    )
    .unwrap();
    let running = start_with_mock_interval(
        Game::Mock,
        dir.path(),
        Arc::new(MemoryStore::default()),
        Duration::from_millis(2),
    )
    .await
    .unwrap();
    let total = doreenos_core::scenarios::all_frames().len();

    let played = tokio::time::timeout(Duration::from_secs(30), async {
        while running.mock_frames_sent().unwrap() < total {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;

    assert!(played.is_ok(), "the mock flight didn't finish");
    assert!(
        running.views.borrow().auto.rev > 5,
        "the session didn't follow the flight"
    );
    assert_eq!(running.mock_trigger_calls().unwrap(), Vec::<String>::new());
}

#[test]
fn a_saved_passphrase_is_trimmed_and_a_bad_one_refused() {
    let store = MemoryStore::default();

    save_passphrase(&store, "  abc-123  ").unwrap();
    assert_eq!(
        store.get(PASSPHRASE_KEY).unwrap().as_deref(),
        Some("abc-123")
    );

    assert!(save_passphrase(&store, "caf\u{e9}").is_err());
    assert_eq!(
        store.get(PASSPHRASE_KEY).unwrap().as_deref(),
        Some("abc-123")
    );

    // An empty paste clears it.
    save_passphrase(&store, "   ").unwrap();
    assert_eq!(store.get(PASSPHRASE_KEY).unwrap().as_deref(), Some(""));
}

#[tokio::test]
async fn checking_a_passphrase_says_what_is_wrong() {
    let game = MockServer::builder()
        .passphrase("right")
        .actions([
            ("v_lights", "vehicle"),
            ("v_toggle_landing_system", "vehicle"),
        ])
        .start()
        .await;
    let addr = game.addr().to_string();

    assert_eq!(check_passphrase(&addr, "right").await, Ok(2));
    let wrong = check_passphrase(&addr, "wrong").await.unwrap_err();
    assert!(wrong.contains("passphrase"), "{wrong}");
    let none = check_passphrase("127.0.0.1:1", "right").await.unwrap_err();
    assert!(none.contains("not running"), "{none}");
}

#[test]
fn buttons_and_outcomes_have_plain_names() {
    assert_eq!(doreenos::button_label("gear"), "Landing Gear");
    assert_eq!(doreenos::button_label("no_such_field"), "no_such_field");
    assert_eq!(
        doreenos::outcome_text(doreenos_core::protocol::PressOutcome::Blocked),
        "Blocked by the game"
    );
}

#[test]
fn a_saved_passphrase_is_noticed_and_an_empty_one_is_not() {
    let store = MemoryStore::default();
    assert!(!doreenos::has_saved_passphrase(&store));
    save_passphrase(&store, "abc").unwrap();
    assert!(doreenos::has_saved_passphrase(&store));
    save_passphrase(&store, "").unwrap();
    assert!(!doreenos::has_saved_passphrase(&store));
}

#[tokio::test]
async fn a_mock_flight_never_touches_the_real_session_or_logbook() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("settings.toml"),
        "link_ip = \"127.0.0.1\"\nhttps_port = 0\nhttp_port = 0\n",
    )
    .unwrap();
    let test = dir.path().join(doreenos::TEST_DIR);
    // Real history, and a mock run that was asked to clear its own.
    let real = dir.path().join("logbook").join("1.json");
    std::fs::create_dir_all(real.parent().unwrap()).unwrap();
    std::fs::write(&real, "real").unwrap();
    std::fs::write(dir.path().join("session.json"), "real").unwrap();
    std::fs::create_dir_all(test.join("logbook")).unwrap();
    std::fs::write(test.join(doreenos::CLEAR_MARKER), "").unwrap();

    let running = start_in(
        Game::Scenario("eva".to_owned()),
        dir.path(),
        Arc::new(MemoryStore::default()),
    )
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        while !test.join("session.json").exists() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the mock session is saved in the test folder");
    drop(running);

    assert!(
        !test.join("logbook").exists(),
        "the test logbook is cleared"
    );
    assert_eq!(std::fs::read_to_string(real).unwrap(), "real");
    let session = std::fs::read_to_string(dir.path().join("session.json")).unwrap();
    assert_eq!(session, "real");
}

/// The EVA checklist's words in the view the devices get, once `wanted` says they are right.
async fn eva_steps(running: &mut Running, wanted: impl Fn(&[String]) -> bool) -> Vec<String> {
    let steps = |view: &doreenos_core::protocol::View| -> Vec<String> {
        view.content
            .panels
            .iter()
            .find_map(|panel| match panel {
                doreenos_core::view::Panel::Procedure { rows, .. } => {
                    Some(rows.iter().map(|row| row.text.clone()).collect())
                }
                _ => None,
            })
            .unwrap_or_default()
    };
    let view = tokio::time::timeout(
        Duration::from_secs(20),
        running.views.wait_for(|view| wanted(&steps(&view.auto))),
    )
    .await
    .expect("the checklist never showed")
    .unwrap();
    steps(&view.auto)
}

#[tokio::test]
async fn checklist_changes_reach_the_devices_while_doreenos_runs() {
    use doreenos::checklists::Edit;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("settings.toml"),
        "link_ip = \"127.0.0.1\"\nhttps_port = 0\nhttp_port = 0\n",
    )
    .unwrap();
    let mut running = start_in(
        Game::Scenario("eva".to_owned()),
        dir.path(),
        Arc::new(MemoryStore::default()),
    )
    .await
    .unwrap();
    eva_steps(&mut running, |steps| {
        steps.len() == 5 && steps[0] == "Helmet sealed"
    })
    .await;

    // Changed in the PC app.
    let edit = Edit::Add {
        list: "eva".into(),
        text: "Wave at the ship".into(),
    };
    running.checklists.edit(&edit).unwrap();
    let steps = eva_steps(&mut running, |steps| steps.len() == 6).await;
    assert_eq!(steps[5], "Wave at the ship");

    // Changed from outside: it shows without a restart.
    std::fs::write(
        dir.path().join("checklists.toml"),
        "version = 1\n[checklists.eva]\nsteps = [{ id = \"oxygen\" }]",
    )
    .unwrap();
    let steps = eva_steps(&mut running, |steps| steps.len() == 1).await;
    assert_eq!(steps, ["O2 above safe return"]);
}

/// Settings with an address no PC has (it's reserved for examples), on free ports.
fn write_lost_address(dir: &std::path::Path) {
    std::fs::write(
        dir.join("settings.toml"),
        "version = 1\nlink_ip = \"203.0.113.9\"\nhttps_port = 0\nhttp_port = 0\n",
    )
    .unwrap();
}

/// What stopped 1.0.0 from opening: the router had given the PC another address.
#[tokio::test]
async fn a_lost_address_does_not_stop_the_start() {
    let dir = tempfile::tempdir().unwrap();
    write_lost_address(dir.path());

    let running = start_in(Game::Mock, dir.path(), Arc::new(MemoryStore::default()))
        .await
        .unwrap();

    assert!(!running.app_url.contains("203.0.113.9"));
    let response = http_get(addr_of(&running.setup_url), "/ca.crt").await;
    assert!(response.starts_with("HTTP/1.0 200"), "{response}");
    // Nobody is paired, so there's nobody to tell.
    assert!(!running.moved);
}

#[tokio::test]
async fn a_new_address_is_told_until_dismissed_and_keeps_the_certificate_and_devices() {
    use doreenos_link::settings::Settings;
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(MemoryStore::default());
    // A normal start makes the certificate and pairs a device.
    std::fs::write(
        dir.path().join("settings.toml"),
        "version = 1\nlink_ip = \"127.0.0.1\"\nhttps_port = 0\nhttp_port = 0\n",
    )
    .unwrap();
    drop(
        start_in(Game::Mock, dir.path(), store.clone())
            .await
            .unwrap(),
    );
    let certificate = std::fs::read_to_string(dir.path().join("ca.crt")).unwrap();
    let mut devices = doreenos_link::pairing::DeviceRegistry::default();
    let now = std::time::Instant::now();
    let mut pairing = doreenos_link::pairing::Pairing::default();
    let code = pairing.start(now);
    let token = pairing.try_code(code.as_str(), now).unwrap();
    devices.add("Phone", &token, std::time::SystemTime::now());
    devices.save(store.as_ref()).unwrap();

    write_lost_address(dir.path());
    let mut running = start_in(Game::Mock, dir.path(), store.clone())
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("ca.crt")).unwrap(),
        certificate
    );
    assert_eq!(running.state.devices().len(), 1);

    // A PC without any network keeps the old address and has nothing to tell yet.
    let saved = Settings::load_or_create(dir.path()).unwrap();
    if saved.link_ip == Some("203.0.113.9".parse().unwrap()) {
        assert!(!running.moved && !running.just_moved);
        return;
    }
    assert!(running.moved && running.just_moved);
    drop(running);
    running = start_in(Game::Mock, dir.path(), store.clone())
        .await
        .unwrap();
    assert!(running.moved && !running.just_moved);
    running.dismiss_moved().unwrap();
    drop(running);
    running = start_in(Game::Mock, dir.path(), store).await.unwrap();
    assert!(!running.moved);
}
