use doreenos_core::protocol::{PressOutcome, Views};
use doreenos_core::resolver::Connection;
use doreenos_core::view::{PageView, Panel};
use doreenos_link::input::Press;
use sc_telemetry_client::stream::ChannelReceiver;
use sc_telemetry_client::{service_client, with_rpc_timeout};
use sc_telemetry_proto::v1::{TriggerGameActionRequest, TriggerGameActionStatus};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use tokio::sync::{mpsc, watch};
use tracing::{info, warn};

/// The same action can't fire again sooner than this.
pub const MIN_GAP: Duration = Duration::from_millis(300);

/// How many presses the activity log keeps.
pub const ACTIVITY_LEN: usize = 30;

/// One press as the activity log keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct Activity {
    /// When the gate answered.
    pub at: SystemTime,
    /// The paired device that pressed.
    pub device: u32,
    /// The button's field id, such as `lights`.
    pub item: String,
    /// What happened.
    pub outcome: PressOutcome,
}

/// The newest presses, newest last. Shared with the tray app.
pub type ActivityLog = Arc<Mutex<VecDeque<Activity>>>;

/// The action gate: the only code that fires game actions. It takes presses from paired
/// devices one at a time, checks each against the view that device should be looking at, and
/// fires the button's catalog action on the game's current session (`channel`).
///
/// Runs until every sender of `presses` is gone.
pub async fn run_gate(
    mut presses: mpsc::Receiver<Press>,
    views: watch::Receiver<Views>,
    channel: ChannelReceiver,
    log: ActivityLog,
) {
    let mut last_fired: HashMap<String, Instant> = HashMap::new();
    while let Some(press) = presses.recv().await {
        let outcome = decide(&press, &views, &channel, &mut last_fired).await;
        info!(
            device = press.device(),
            item = press.item(),
            ?outcome,
            "press"
        );
        {
            let mut log = log.lock().unwrap();
            if log.len() == ACTIVITY_LEN {
                log.pop_front();
            }
            log.push_back(Activity {
                at: SystemTime::now(),
                device: press.device(),
                item: press.item().to_owned(),
                outcome,
            });
        }
        press.answer(outcome);
    }
}

/// Checks one press and, if it passes, fires its action.
async fn decide(
    press: &Press,
    views: &watch::Receiver<Views>,
    channel: &ChannelReceiver,
    last_fired: &mut HashMap<String, Instant>,
) -> PressOutcome {
    // Read what the device should see, and let go of the view before awaiting the game.
    let (connected, page, pressable) = {
        let views = views.borrow();
        let view = views.of(press.device());
        (
            view.game == Connection::Connected,
            view.page,
            pressable_action(&view.content, press.item()),
        )
    };
    if !connected {
        return PressOutcome::GameOffline;
    }
    if page != press.page() {
        return PressOutcome::StalePage;
    }
    let Some((action, holdable)) = pressable else {
        return PressOutcome::NotAllowed;
    };
    let now = Instant::now();
    if last_fired
        .get(&action)
        .is_some_and(|at| now.duration_since(*at) < MIN_GAP)
    {
        return PressOutcome::TooFast;
    }
    let Some(link) = channel.borrow().clone() else {
        return PressOutcome::GameOffline;
    };
    last_fired.insert(action.clone(), now);
    // The game takes a hold only for holdable actions (others answer HOLD_NOT_ALLOWED, so a
    // hold on them becomes a plain tap) and clamps it to 10 s.
    let hold_ms = press
        .hold_ms()
        .filter(|ms| holdable && *ms > 0)
        .map(|ms| ms.min(MAX_HOLD_MS));
    call_game(&link, &action, hold_ms).await
}

/// The longest hold the game accepts.
pub const MAX_HOLD_MS: u32 = 10_000;

/// Sends one TriggerGameAction to the game and logs the request and the full answer
/// (status and the game's own message) to the console.
async fn call_game(
    link: &sc_telemetry_client::Link,
    action: &str,
    hold_ms: Option<u32>,
) -> PressOutcome {
    let request = TriggerGameActionRequest {
        action_name: action.to_owned(),
        hold_ms,
    };
    info!(action, hold_ms = ?request.hold_ms, "game request: TriggerGameAction");
    let mut client = service_client(link);
    match with_rpc_timeout(client.trigger_game_action(request)).await {
        Ok(reply) => {
            let reply = reply.into_inner();
            info!(
                action,
                status = ?reply.status(),
                message = %reply.message,
                "game response: TriggerGameAction"
            );
            outcome_of(reply.status())
        }
        Err(status) => {
            warn!(
                action,
                code = ?status.code(),
                message = %status.message(),
                "game call failed: TriggerGameAction"
            );
            PressOutcome::GameError
        }
    }
}

/// The game action of the pressable button with this id on the page, if there is one.
fn pressable_action(content: &PageView, item: &str) -> Option<(String, bool)> {
    content
        .panels
        .iter()
        .flat_map(|panel| match panel {
            Panel::Toggles { items, .. } => items.as_slice(),
            _ => &[],
        })
        .chain(&content.header)
        .find(|t| t.id == item && t.pressable)
        .map(|t| (t.action.clone(), t.holdable))
}

/// Whether the page shows a pressable button with this id.
#[cfg(test)]
fn is_pressable(content: &PageView, item: &str) -> bool {
    pressable_action(content, item).is_some()
}

/// What the game's answer means for the button.
fn outcome_of(status: TriggerGameActionStatus) -> PressOutcome {
    match status {
        TriggerGameActionStatus::Ok => PressOutcome::Sent,
        TriggerGameActionStatus::UnknownAction => PressOutcome::NotAllowed,
        TriggerGameActionStatus::RateLimited => PressOutcome::TooFast,
        TriggerGameActionStatus::MapInactive | TriggerGameActionStatus::Filtered => {
            PressOutcome::Blocked
        }
        TriggerGameActionStatus::Unspecified
        | TriggerGameActionStatus::Failed
        | TriggerGameActionStatus::HoldNotAllowed => PressOutcome::GameError,
    }
}

#[cfg(test)]
mod tests;
