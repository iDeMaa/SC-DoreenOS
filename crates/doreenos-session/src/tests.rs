use super::*;
use doreenos_core::context::Context;
use sc_telemetry_client::Passphrase;
use sc_telemetry_client::stream::{self, GameTask};
use sc_telemetry_mock::MockServer;
use sc_telemetry_proto::v1::{
    ActorCrewRole, ActorFrame, ActorLocomotionState, ActorOperatorMode, ActorState, GameFrame,
    GameState, VehicleComponentDeploymentState, VehicleFlight, VehicleFlightInstruments,
    VehicleFlightState, VehicleFrame, VehicleState,
};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

/// A pilot in their seat, either landed with gear down or cruising high and fast.
fn pilot(landed: bool) -> TelemetryStreamResponse {
    let (gear, altitude, speed) = if landed {
        (VehicleComponentDeploymentState::Deployed, 0.0, 0.0)
    } else {
        (VehicleComponentDeploymentState::Retracted, 3000.0, 200.0)
    };
    TelemetryStreamResponse {
        game: Some(GameFrame {
            state: GameState::InGame as i32,
            ..GameFrame::default()
        }),
        actor: Some(ActorFrame {
            state: Some(ActorState {
                locomotion: ActorLocomotionState::Seated as i32,
                crew_role: ActorCrewRole::Pilot as i32,
                operator_mode: Some(ActorOperatorMode::Flight as i32),
                ..ActorState::default()
            }),
            ..ActorFrame::default()
        }),
        vehicle: Some(VehicleFrame {
            state: Some(VehicleState {
                name: "Test ship".to_owned(),
                flight: Some(VehicleFlight {
                    state: Some(VehicleFlightState {
                        is_landed: landed,
                        gear: Some(gear as i32),
                        ..VehicleFlightState::default()
                    }),
                    instruments: Some(VehicleFlightInstruments {
                        speed,
                        radar_altitude: altitude,
                        ..VehicleFlightInstruments::default()
                    }),
                    ..VehicleFlight::default()
                }),
                ..VehicleState::default()
            }),
        }),
        ..TelemetryStreamResponse::default()
    }
}

/// `seconds` of the same frame at 20 frames per second.
fn hold(frame: TelemetryStreamResponse, seconds: f32) -> Vec<TelemetryStreamResponse> {
    std::iter::repeat_n(frame, (seconds * 20.0) as usize).collect()
}

/// Everything a test keeps alive: dropping the mock stops the fake game.
struct Running {
    choices: mpsc::Sender<Choice>,
    _mock: Option<MockServer>,
    stream: GameTask,
    session: JoinHandle<()>,
    views: watch::Receiver<Views>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.session.abort();
        self.stream.abort();
    }
}

/// Starts a mock game with `frames` (or none at all) and runs the session against it.
async fn start(frames: Option<Vec<TelemetryStreamResponse>>) -> Running {
    let mock = match frames {
        Some(frames) => Some(
            MockServer::builder()
                .frames(frames)
                .interval(Duration::from_millis(50))
                .passphrase("test")
                .start()
                .await,
        ),
        None => None,
    };
    // With no mock, dial a port where nothing listens.
    let addr = mock
        .as_ref()
        .map_or("127.0.0.1:1".to_owned(), |m| m.addr().to_string());

    let (senders, receivers) = stream::channels();
    let stream = stream::spawn(
        stream::Dial {
            addr,
            passphrase: Passphrase::parse("test").unwrap(),
            after_rejection: false,
            fast_until: None,
        },
        senders,
    );
    let (tx, views) = watch::channel(Views::default());
    let (choices, choices_rx) = mpsc::channel(8);
    let session = tokio::spawn(run(
        receivers,
        ModeResolver::default(),
        watch::channel(Layouts::built_in()).1,
        tx,
        choices_rx,
        JournalStore::none(),
    ));
    Running {
        choices,
        _mock: mock,
        stream,
        session,
        views,
    }
}

/// Waits up to 10 s for the view to show `page`, and returns every view seen on the way.
async fn wait_for(views: &mut watch::Receiver<Views>, page: Context) -> Vec<View> {
    let mut seen = vec![views.borrow_and_update().auto.clone()];
    timeout(Duration::from_secs(10), async {
        while seen.last().unwrap().page != page {
            views.changed().await.expect("session still running");
            seen.push(views.borrow_and_update().auto.clone());
        }
    })
    .await
    .unwrap_or_else(|_| panic!("never reached {page:?}, saw {seen:?}"));
    seen
}

#[tokio::test]
async fn views_follow_the_game_from_landed_to_flight() {
    let mut frames = hold(pilot(true), 2.0);
    frames.extend(hold(pilot(false), 1.0));
    let mut running = start(Some(frames)).await;

    let seen = wait_for(&mut running.views, Context::Flight).await;

    let pages: Vec<Context> = seen.iter().map(|v| v.page).collect();
    let landed_at = pages.iter().position(|p| *p == Context::Landed);
    assert!(landed_at.is_some(), "Landed never showed: {pages:?}");
    assert_eq!(seen.last().unwrap().game, Connection::Connected);
    assert!(!seen.last().unwrap().pinned);
}

#[tokio::test]
async fn rev_only_goes_up_on_a_real_change() {
    let mut frames = hold(pilot(true), 2.0);
    frames.extend(hold(pilot(false), 1.0));
    let mut running = start(Some(frames)).await;

    let seen = wait_for(&mut running.views, Context::Flight).await;

    // A slow reader can skip a rev, but revs never repeat or go down,
    // and each new rev really is a different view.
    for pair in seen.windows(2) {
        assert!(pair[1].rev > pair[0].rev, "rev did not go up: {pair:?}");
        let same = View {
            rev: pair[0].rev,
            ..pair[1].clone()
        };
        assert_ne!(pair[0], same, "rev went up without a change");
    }
}

#[tokio::test]
async fn rev_stays_put_while_nothing_changes() {
    // The mock repeats the last frame, so the game stays landed.
    let mut running = start(Some(hold(pilot(true), 1.0))).await;
    let landed = wait_for(&mut running.views, Context::Landed).await;
    let rev = landed.last().unwrap().rev;

    sleep(Duration::from_millis(600)).await;

    assert!(!running.views.has_changed().unwrap(), "readers were woken");
    assert_eq!(running.views.borrow().auto.rev, rev);
}

#[tokio::test]
async fn no_game_stays_offline_at_rev_0() {
    let running = start(None).await;

    sleep(Duration::from_millis(400)).await;

    let view = running.views.borrow().auto.clone();
    // The header's ATC button is drawn on every page; offline it is never pressable.
    assert!(view.content.header.iter().all(|t| !t.pressable));
    assert_eq!(view, View::default());
}

#[tokio::test]
async fn session_stops_when_every_receiver_is_gone() {
    let (_senders, receivers) = stream::channels();
    let (tx, rx) = watch::channel(Views::default());
    let session = tokio::spawn(run(
        receivers,
        ModeResolver::default(),
        watch::channel(Layouts::built_in()).1,
        tx,
        mpsc::channel(1).1,
        JournalStore::none(),
    ));

    drop(rx);

    let finished = timeout(Duration::from_secs(1), session).await;
    assert!(finished.is_ok(), "run kept going with nobody listening");
}

#[tokio::test]
async fn a_new_value_on_the_same_page_is_sent() {
    use doreenos_core::frames::FrameBuilder;
    use doreenos_core::view::Panel;

    let flying = |speed| {
        FrameBuilder::in_ship("Cutlass Black", "Drake")
            .flying(speed, 3000.0)
            .build()
    };
    let mut frames = hold(flying(100.0), 2.0);
    frames.extend(hold(flying(150.0), 1.0));
    let mut running = start(Some(frames)).await;
    wait_for(&mut running.views, Context::Flight).await;

    let speed_shown = |view: &View| match view.content.panels.first() {
        Some(Panel::Readouts { items, .. }) => items[0].text.clone(),
        _ => String::new(),
    };
    timeout(Duration::from_secs(10), async {
        while speed_shown(&running.views.borrow_and_update().auto) != "150.0" {
            running
                .views
                .changed()
                .await
                .expect("session still running");
        }
    })
    .await
    .expect("the new speed never reached the view");
    assert_eq!(running.views.borrow().auto.page, Context::Flight);
}

/// Picks a page on `device`, as the link server passes it on.
async fn choose(running: &Running, device: u32, page: Option<Context>) {
    let choice = doreenos_link::input::PageChoice { device, page };
    running.choices.send(Choice::Page(choice)).await.unwrap();
}

/// Waits up to 10 s until `device` shows `page` and returns that view.
async fn device_shows(running: &mut Running, device: u32, page: Context) -> View {
    let shown = running
        .views
        .wait_for(|views| views.of(device).page == page);
    let views = timeout(Duration::from_secs(10), shown)
        .await
        .unwrap_or_else(|_| panic!("device {device} never showed {page:?}"))
        .unwrap();
    views.of(device).clone()
}

#[tokio::test]
async fn a_pin_changes_only_its_device_until_follow_auto() {
    let mut running = start(Some(hold(pilot(true), 1.0))).await;
    let before = device_shows(&mut running, 1, Context::Landed).await;

    choose(&running, 1, Some(Context::Quantum)).await;
    choose(&running, 2, Some(Context::Flight)).await;
    let first = device_shows(&mut running, 1, Context::Quantum).await;
    let second = device_shows(&mut running, 2, Context::Flight).await;

    assert!(first.pinned && second.pinned);
    assert_eq!(
        (first.pin, first.auto),
        (Some(Context::Quantum), Context::Landed)
    );
    assert!(first.rev > before.rev, "the device would skip its new page");
    let third = running.views.borrow().of(3).clone();
    assert_eq!((third.page, third.pinned), (Context::Landed, false));

    choose(&running, 1, None).await;
    let back = device_shows(&mut running, 1, Context::Landed).await;
    assert!(!back.pinned && back.pin.is_none());
    assert!(
        back.rev > first.rev,
        "the device would skip the page it goes back to"
    );
    assert_eq!(running.views.borrow().of(2).page, Context::Flight);
}

#[tokio::test]
async fn a_pin_stays_when_the_player_leaves_the_seat() {
    use doreenos_core::frames::FrameBuilder;

    let mut frames = hold(pilot(false), 2.0);
    frames.extend(hold(FrameBuilder::on_foot().build(), 1.0));
    let mut running = start(Some(frames)).await;
    device_shows(&mut running, 2, Context::Flight).await;
    choose(&running, 1, Some(Context::Quantum)).await;
    device_shows(&mut running, 1, Context::Quantum).await;

    // The device on auto goes on foot, the pinned one stays.
    device_shows(&mut running, 2, Context::OnFoot).await;
    let view = running.views.borrow().of(1).clone();
    assert_eq!((view.page, view.pinned), (Context::Quantum, true));
    assert_eq!(view.auto, Context::OnFoot);
}

#[test]
fn the_allowlist_says_which_buttons_take_a_hold() {
    let button = |id: &str, action: &str| doreenos_core::view::Toggle {
        id: id.into(),
        label: id.into(),
        button: id.into(),
        text: String::new(),
        on: None,
        available: true,
        severity: doreenos_core::view::Severity::Normal,
        pressable: false,
        arm: false,
        momentary: true,
        action: action.into(),
        holdable: false,
    };
    let mut content = PageView::default();
    content.panels.push(doreenos_core::view::Panel::Toggles {
        id: "buttons".into(),
        title: String::new(),
        items: vec![
            button("ping", "v_invoke_ping"),
            button("scm", "v_master_mode_set_scm"),
        ],
    });
    let listed = |name: &str, holdable: bool| TriggerableAction {
        action_name: name.into(),
        holdable,
        ..TriggerableAction::default()
    };
    let allowed = [
        listed("v_invoke_ping", true),
        listed("v_master_mode_set_scm", false),
    ];
    mark_pressable(&mut content, Some(&allowed));
    let doreenos_core::view::Panel::Toggles { items, .. } = &content.panels[0] else {
        panic!("not toggles")
    };
    assert!(items.iter().all(|t| t.pressable));
    assert_eq!((items[0].holdable, items[1].holdable), (true, false));
}

#[test]
fn the_header_atc_button_lights_up_when_the_game_lists_it() {
    let mut content = doreenos_core::builder::build(None, None);
    let listed = TriggerableAction {
        action_name: "v_atc_request".into(),
        ..TriggerableAction::default()
    };
    assert!(!content.header[0].pressable);
    mark_pressable(&mut content, Some(&[listed]));
    assert_eq!(content.header[0].button, "ATC");
    assert!(content.header[0].pressable);
}

#[test]
fn a_session_that_ended_while_doreenos_was_off_moves_to_the_logbook() {
    let dir = std::env::temp_dir().join(format!("doreenos-open-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = JournalStore::in_dir(&dir, 0);
    let mut journal = Journal::default();
    journal.session_at(1_000).stats.play_s = 60.0;
    store.save(&journal);
    let file = dir.join(store::LOGBOOK_DIR).join("1000.json");

    // Back within 15 min: the same session goes on.
    assert_eq!(open_journal(&store, 60_000).current, journal.current);
    assert!(!file.exists());

    let later = open_journal(&store, 3_600_000);
    assert_eq!((later.current, later.previous), (None, journal.current));
    assert!(file.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn every_page_knows_when_the_ship_travels() {
    use doreenos_core::frames::FrameBuilder;
    use sc_telemetry_proto::v1::QuantumTravelState;

    let ship = |state| {
        FrameBuilder::in_ship("Cutlass Black", "Drake")
            .flying(100.0, 100_000.0)
            .quantum(state, 1.0, 1.0)
            .build()
    };
    let mut frames = hold(ship(QuantumTravelState::Aligning), 2.0);
    frames.extend(hold(ship(QuantumTravelState::Traveling), 2.0));
    let mut running = start(Some(frames)).await;
    choose(&running, 1, Some(Context::Flight)).await;
    device_shows(&mut running, 1, Context::Flight).await;

    let traveling = running.views.wait_for(|views| views.of(1).traveling);
    let views = timeout(Duration::from_secs(10), traveling)
        .await
        .expect("traveling never showed")
        .unwrap();
    assert_eq!(views.of(1).page, Context::Flight);
    assert!(views.auto.traveling);
}

#[test]
fn guns_are_logged_again_only_when_the_list_changes() {
    use doreenos_core::frames::FrameBuilder;
    let ship = |ready, name| {
        FrameBuilder::in_ship("Cutlass Black", "Drake Interplanetary")
            .guns(&[(name, ready, 2, 0, true), ("RAW_Gun_S1 ", 1, 1, 0, true)])
            .build()
    };
    let mut logged = Guns::new();
    log_guns(&mut logged, Some(&ship(2, "RAW_Gun_S3")));
    let first = Guns::from([("RAW_Gun_S3".into(), 2), ("RAW_Gun_S1 ".into(), 1)]);
    assert_eq!(logged, first, "the names stay as sent");

    // A shot and a walk outside leave the list as it was; another gun changes it.
    assert_eq!(guns(&ship(0, "RAW_Gun_S3")), first);
    log_guns(&mut logged, None);
    log_guns(&mut logged, Some(&FrameBuilder::on_foot().build()));
    assert_eq!(logged, first);
    log_guns(&mut logged, Some(&ship(2, "RAW_Gun_S4")));
    assert!(logged.contains_key("RAW_Gun_S4"));
}

#[tokio::test]
async fn every_device_sees_the_one_volatile_timer() {
    let mut running = start(Some(hold(pilot(true), 1.0))).await;
    device_shows(&mut running, 1, Context::Landed).await;
    choose(&running, 2, Some(Context::Mining)).await;
    device_shows(&mut running, 2, Context::Mining).await;

    let mut timer = async |run: bool| {
        let choice = Choice::VolatileTimer(run);
        running.choices.send(choice).await.unwrap();
        let shown = running
            .views
            .wait_for(|v| [1, 2].iter().all(|d| v.of(*d).volatile.is_some() == run));
        let views = timeout(Duration::from_secs(10), shown)
            .await
            .expect("both devices follow the timer")
            .unwrap();
        (views.of(1).volatile, views.of(2).volatile)
    };
    let (first, second) = timer(true).await;
    assert_eq!(first, second);
    assert_eq!(timer(true).await.0, first, "a second start resets nothing");
    assert_eq!(timer(false).await, (None, None));
}
