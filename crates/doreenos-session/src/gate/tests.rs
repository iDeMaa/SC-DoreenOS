use super::*;
use crate::run;
use doreenos_core::context::Context;
use doreenos_core::frames::FrameBuilder;
use doreenos_core::layout::Layouts;
use doreenos_core::resolver::ModeResolver;
use doreenos_link::input::{Choice, PageChoice};
use sc_telemetry_client::Passphrase;
use sc_telemetry_client::stream::{self, GameTask};
use sc_telemetry_mock::MockServer;
use sc_telemetry_proto::v1::TelemetryStreamResponse;
use tokio::task::JoinHandle;
use tokio::time::timeout;

/// A mock game, the session and the gate, all running.
struct Rig {
    mock: Option<MockServer>,
    stream: GameTask,
    tasks: Vec<JoinHandle<()>>,
    views: watch::Receiver<Views>,
    presses: mpsc::Sender<Press>,
    choices: mpsc::Sender<Choice>,
    log: ActivityLog,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.stream.abort();
        for task in &self.tasks {
            task.abort();
        }
    }
}

fn flying() -> Vec<TelemetryStreamResponse> {
    let frame = FrameBuilder::in_ship("Cutlass Black", "Drake")
        .flying(200.0, 3000.0)
        .lights(false)
        .build();
    vec![frame; 60]
}

/// Starts the rig. `allowed` is the game's allowlist; `edit` tunes the mock (trigger answers).
async fn rig(
    frames: Option<Vec<TelemetryStreamResponse>>,
    allowed: &[&str],
    edit: impl FnOnce(sc_telemetry_mock::MockServerBuilder) -> sc_telemetry_mock::MockServerBuilder,
) -> Rig {
    let mock = match frames {
        Some(frames) => Some(
            edit(
                MockServer::builder()
                    .frames(frames)
                    .interval(Duration::from_millis(20))
                    .actions(allowed.iter().map(|a| (*a, "vehicle")))
                    .passphrase("test"),
            )
            .start()
            .await,
        ),
        None => None,
    };
    let addr = mock
        .as_ref()
        .map_or("127.0.0.1:1".to_owned(), |m| m.addr().to_string());
    let (senders, receivers) = stream::channels();
    let channel = receivers.channel.clone();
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
        crate::JournalStore::none(),
    ));
    let (presses, gate_rx) = mpsc::channel(8);
    let log = ActivityLog::default();
    let gate = tokio::spawn(run_gate(gate_rx, views.clone(), channel, log.clone()));
    Rig {
        mock,
        stream,
        tasks: vec![session, gate],
        views,
        presses,
        choices,
        log,
    }
}

/// Waits until the view is on `page` with the lights button pressable or not.
async fn wait_until(rig: &mut Rig, page: Context, lights_pressable: bool) {
    timeout(Duration::from_secs(10), async {
        loop {
            {
                let views = rig.views.borrow_and_update();
                let view = &views.auto;
                if view.page == page && is_pressable(&view.content, "lights") == lights_pressable {
                    return;
                }
            }
            rig.views.changed().await.unwrap();
        }
    })
    .await
    .expect("the view never got there");
}

async fn press(rig: &Rig, page: Context, item: &str) -> PressOutcome {
    press_on(rig, 1, page, item).await
}

async fn press_on(rig: &Rig, device: u32, page: Context, item: &str) -> PressOutcome {
    let (press, outcome) = Press::for_test(device, page, item);
    rig.presses.send(press).await.unwrap();
    timeout(Duration::from_secs(5), outcome)
        .await
        .expect("the gate answered")
        .unwrap()
}

fn fired(rig: &Rig) -> Vec<String> {
    rig.mock.as_ref().unwrap().counters().trigger_calls
}

#[tokio::test]
async fn an_allowed_press_fires_its_catalog_action_once() {
    let mut rig = rig(Some(flying()), &["v_lights"], |b| b).await;
    wait_until(&mut rig, Context::Flight, true).await;

    assert_eq!(
        press(&rig, Context::Flight, "lights").await,
        PressOutcome::Sent
    );

    assert_eq!(fired(&rig), ["v_lights"]);
    let log = rig.log.lock().unwrap().clone();
    assert_eq!(log.len(), 1);
    assert_eq!((log[0].device, log[0].item.as_str()), (1, "lights"));
    assert_eq!(log[0].outcome, PressOutcome::Sent);
}

#[tokio::test]
async fn only_allowlisted_actions_are_pressable() {
    let mut rig = rig(Some(flying()), &["v_lights"], |b| b).await;
    wait_until(&mut rig, Context::Flight, true).await;

    // Engines are on the page, but the game didn't allow their action.
    assert_eq!(
        press(&rig, Context::Flight, "pwr_engines").await,
        PressOutcome::NotAllowed
    );
    // Not a button at all.
    assert_eq!(
        press(&rig, Context::Flight, "veh_name").await,
        PressOutcome::NotAllowed
    );
    assert!(fired(&rig).is_empty());
}

#[tokio::test]
async fn actions_the_game_ignores_are_not_pressable() {
    // Only runs while ESP is on the list.
    if !doreenos_core::builder::IGNORED_BY_GAME.contains(&"v_ifcs_toggle_esp") {
        return;
    }
    let mut rig = rig(Some(flying()), &["v_lights", "v_ifcs_toggle_esp"], |b| b).await;
    wait_until(&mut rig, Context::Flight, true).await;

    assert!(!is_pressable(&rig.views.borrow().auto.content, "ifcs_esp"));
    assert_eq!(
        press(&rig, Context::Flight, "ifcs_esp").await,
        PressOutcome::NotAllowed
    );
    assert!(fired(&rig).is_empty());
}

#[tokio::test]
async fn a_press_from_a_page_the_pc_left_is_refused() {
    let mut rig = rig(Some(flying()), &["v_lights"], |b| b).await;
    wait_until(&mut rig, Context::Flight, true).await;

    assert_eq!(
        press(&rig, Context::Landed, "lights").await,
        PressOutcome::StalePage
    );
    assert!(fired(&rig).is_empty());
}

#[tokio::test]
async fn a_press_counts_on_the_page_of_its_own_device() {
    let mut rig = rig(Some(flying()), &["v_atc_request"], |b| b).await;
    wait_until(&mut rig, Context::Flight, false).await;
    let choice = PageChoice {
        device: 2,
        page: Some(Context::Quantum),
    };
    rig.choices.send(Choice::Page(choice)).await.unwrap();
    let pinned = rig.views.wait_for(|views| {
        views.of(2).page == Context::Quantum && views.auto.content.header[0].pressable
    });
    timeout(Duration::from_secs(5), pinned)
        .await
        .unwrap()
        .unwrap();

    // ATC is on every page.
    let on = async |device, page| press_on(&rig, device, page, "atc").await;
    assert_eq!(on(1, Context::Quantum).await, PressOutcome::StalePage);
    assert_eq!(on(2, Context::Flight).await, PressOutcome::StalePage);
    assert_eq!(on(1, Context::Flight).await, PressOutcome::Sent);
    // The same action from two devices at once still counts once.
    assert_eq!(on(2, Context::Quantum).await, PressOutcome::TooFast);
    tokio::time::sleep(MIN_GAP).await;
    assert_eq!(on(2, Context::Quantum).await, PressOutcome::Sent);
}

#[tokio::test]
async fn the_same_action_twice_within_300_ms_fires_once() {
    let mut rig = rig(Some(flying()), &["v_lights"], |b| b).await;
    wait_until(&mut rig, Context::Flight, true).await;

    assert_eq!(
        press(&rig, Context::Flight, "lights").await,
        PressOutcome::Sent
    );
    assert_eq!(
        press(&rig, Context::Flight, "lights").await,
        PressOutcome::TooFast
    );
    tokio::time::sleep(MIN_GAP).await;
    assert_eq!(
        press(&rig, Context::Flight, "lights").await,
        PressOutcome::Sent
    );

    assert_eq!(fired(&rig), ["v_lights", "v_lights"]);
}

#[tokio::test]
async fn the_games_refusal_comes_back_to_the_device() {
    let mut rig = rig(Some(flying()), &["v_lights"], |b| {
        b.trigger_status(TriggerGameActionStatus::Filtered)
    })
    .await;
    wait_until(&mut rig, Context::Flight, true).await;

    assert_eq!(
        press(&rig, Context::Flight, "lights").await,
        PressOutcome::Blocked
    );
}

#[tokio::test]
async fn without_a_game_every_press_is_offline() {
    let rig = rig(None, &[], |b| b).await;

    assert_eq!(
        press(&rig, Context::Offline, "lights").await,
        PressOutcome::GameOffline
    );
}

#[tokio::test]
async fn the_log_keeps_only_the_newest_presses() {
    let rig = rig(None, &[], |b| b).await;
    for _ in 0..ACTIVITY_LEN + 5 {
        press(&rig, Context::Offline, "lights").await;
    }
    assert_eq!(rig.log.lock().unwrap().len(), ACTIVITY_LEN);
}

#[test]
fn every_game_answer_maps_to_an_outcome() {
    use TriggerGameActionStatus as S;
    assert_eq!(outcome_of(S::Ok), PressOutcome::Sent);
    assert_eq!(outcome_of(S::UnknownAction), PressOutcome::NotAllowed);
    assert_eq!(outcome_of(S::RateLimited), PressOutcome::TooFast);
    assert_eq!(outcome_of(S::MapInactive), PressOutcome::Blocked);
    assert_eq!(outcome_of(S::Failed), PressOutcome::GameError);
}
