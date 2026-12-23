use crate::input::{Choice, DeviceRequest, LogbookRequest, PageChoice, Press, SettingsRequest};
use axum::extract::ws::{Message, WebSocket};
use doreenos_core::context::Context;
use doreenos_core::logbook::LogbookReply;
use doreenos_core::protocol::{
    ClientMessage, PROTOCOL_VERSION, PressOutcome, ServerMessage, SettingsReply, Views,
};
use std::net::SocketAddr;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, watch};
use tracing::{debug, info};

/// Where a device's input goes: presses to the action gate, choices to the session.
#[derive(Clone, Default)]
pub(crate) struct Inputs {
    /// The action gate. `None` refuses every press.
    pub(crate) presses: Option<mpsc::Sender<Press>>,
    /// The session's choices. `None` ignores them.
    pub(crate) choices: Option<mpsc::Sender<Choice>>,
    /// The PC's settings. `None` refuses every Settings ask.
    pub(crate) settings: Option<mpsc::Sender<SettingsRequest>>,
    /// The logbook. `None` refuses every Logbook ask.
    pub(crate) logbook: Option<mpsc::Sender<LogbookRequest>>,
}

impl Inputs {
    /// Passes a choice on. The session takes them in within 50 ms, so this hardly waits.
    async fn choose(&self, choice: Choice) {
        if let Some(choices) = &self.choices {
            let _ = choices.send(choice).await;
        }
    }
}

/// Runs one device connection from start to end, and logs when it comes and goes.
/// Ends early if `device` is forgotten.
pub(crate) async fn handle_socket(
    socket: WebSocket,
    addr: SocketAddr,
    device: u32,
    views: watch::Receiver<Views>,
    revoked: broadcast::Receiver<u32>,
    inputs: Inputs,
) {
    info!(%addr, "device connected");
    push_views(socket, device, views, revoked, inputs).await;
    info!(%addr, "device left");
}

/// Sends hello and the device's current view, then every change of it and a heartbeat every 2 s,
/// until the device goes away or the game session ends. Passes the device's presses to the
/// gate and sends each outcome back.
async fn push_views(
    mut socket: WebSocket,
    device: u32,
    mut views: watch::Receiver<Views>,
    mut revoked: broadcast::Receiver<u32>,
    inputs: Inputs,
) {
    // Outcomes come back here from small waiting tasks, so a slow game call never holds up
    // the views.
    let (results, mut outcomes) = mpsc::channel::<(u64, PressOutcome)>(8);
    let (replies, mut answers) = mpsc::channel::<(u64, SettingsReply)>(4);
    let (pages, mut logbook) = mpsc::channel::<(u64, LogbookReply)>(4);
    if send(
        &mut socket,
        &ServerMessage::Hello {
            protocol: PROTOCOL_VERSION,
        },
    )
    .await
    .is_err()
    {
        return;
    }

    let view = views.borrow_and_update().of(device).clone();
    let mut sent = view.rev;
    if send(&mut socket, &ServerMessage::View(view)).await.is_err() {
        return;
    }

    let mut heartbeat = tokio::time::interval(Duration::from_secs(2));
    heartbeat.tick().await;
    loop {
        tokio::select! {
            _ = heartbeat.tick() => {
                let rev = views.borrow().of(device).rev;
                if send(&mut socket, &ServerMessage::Heartbeat { rev }).await.is_err() {
                    break;
                }
            },
            changed = views.changed() => {
                if changed.is_err() {
                    break;
                }

                let view = views.borrow_and_update().of(device).clone();
                if view.rev == sent {
                    continue; // only another device's page changed
                }
                sent = view.rev;
                if send(&mut socket, &ServerMessage::View(view)).await.is_err() {
                    break;
                }
            },
            gone = revoked.recv() => {
                match gone {
                    // This device was forgotten: hang up.
                    Ok(id) if id == device => break,
                    // The server is shutting down, so nobody can forget devices any more.
                    // Without this break, recv() would fail instantly forever and spin.
                    Err(broadcast::error::RecvError::Closed) => break,
                    // Another device, or we missed some old news (Lagged): keep going.
                    _ => {}
                }
            },
            Some((seq, outcome)) = outcomes.recv() => {
                if send(&mut socket, &ServerMessage::PressResult { seq, outcome }).await.is_err() {
                    break;
                }
            },
            Some((seq, reply)) = answers.recv() => {
                if send(&mut socket, &ServerMessage::Settings { seq, reply }).await.is_err() {
                    break;
                }
            },
            Some((seq, reply)) = logbook.recv() => {
                if send(&mut socket, &ServerMessage::Logbook { seq, reply }).await.is_err() {
                    break;
                }
            },
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        match serde_json::from_str::<ClientMessage>(&text) {
                            Ok(ClientMessage::Press { seq, page, item, hold_ms }) => {
                                press(device, seq, page, item, hold_ms, inputs.presses.as_ref(), &results);
                            }
                            Ok(ClientMessage::Pin { page }) => {
                                info!(device, ?page, "page pinned");
                                inputs.choose(Choice::Page(PageChoice { device, page: Some(page) })).await;
                            }
                            Ok(ClientMessage::FollowAuto) => {
                                info!(device, "following auto");
                                inputs.choose(Choice::Page(PageChoice { device, page: None })).await;
                            }
                            Ok(ClientMessage::VolatileTimer { run }) => {
                                info!(device, run, "volatile timer");
                                inputs.choose(Choice::VolatileTimer(run)).await;
                            }
                            Ok(ClientMessage::Settings { seq, ask }) => {
                                let refused = |text: &str| SettingsReply {
                                    ok: false,
                                    text: text.into(),
                                    ..SettingsReply::default()
                                };
                                hand_on(device, seq, ask, inputs.settings.as_ref(), &replies, refused);
                            }
                            Ok(ClientMessage::Logbook { seq, ask }) => {
                                let refused = |text: &str| LogbookReply::Failed { text: text.into() };
                                hand_on(device, seq, ask, inputs.logbook.as_ref(), &pages, refused);
                            }
                            Ok(ClientMessage::Hello { .. }) => {}
                            Err(error) => debug!(%error, "message not understood"),
                        }
                    }
                    Some(Err(_)) | Some(Ok(Message::Close(_))) | None => break,
                    Some(_) => {}
                }
            }
        }
    }
}

/// Hands one press to the gate and, in its own task, waits for the outcome.
fn press(
    device: u32,
    seq: u64,
    page: Context,
    item: String,
    hold_ms: Option<u32>,
    gate: Option<&mpsc::Sender<Press>>,
    results: &mpsc::Sender<(u64, PressOutcome)>,
) {
    let results = results.clone();
    let Some(gate) = gate else {
        let _ = results.try_send((seq, PressOutcome::NotAllowed));
        return;
    };
    let (press, outcome) = Press::from_device(device, seq, page, item, hold_ms);
    if let Err(error) = gate.try_send(press) {
        let outcome = match error {
            // The gate is still busy with earlier presses.
            mpsc::error::TrySendError::Full(_) => PressOutcome::TooFast,
            mpsc::error::TrySendError::Closed(_) => PressOutcome::GameOffline,
        };
        let _ = results.try_send((seq, outcome));
        return;
    }
    tokio::spawn(async move {
        // A dropped press (the gate stopped) counts as offline.
        let outcome = outcome.await.unwrap_or(PressOutcome::GameOffline);
        let _ = results.send((seq, outcome)).await;
    });
}

/// Hands one Settings or Logbook ask on and, in its own task, waits for the answer. `refused`
/// makes the reply for an ask that can't be answered, from the text to show.
fn hand_on<Ask, Reply>(
    device: u32,
    seq: u64,
    ask: Ask,
    to: Option<&mpsc::Sender<DeviceRequest<Ask, Reply>>>,
    replies: &mpsc::Sender<(u64, Reply)>,
    refused: impl Fn(&str) -> Reply + Send + 'static,
) where
    Ask: Send + 'static,
    Reply: Send + 'static,
{
    let replies = replies.clone();
    let handed = to.ok_or("NOT AVAILABLE ON THIS PC").and_then(|to| {
        let (request, answer) = DeviceRequest::from_device(device, ask);
        to.try_send(request)
            .map(|()| answer)
            .map_err(|_| "THE PC IS BUSY, TRY AGAIN")
    });
    tokio::spawn(async move {
        let reply = match handed {
            Ok(answer) => answer
                .await
                .unwrap_or_else(|_| refused("THE PC IS RESTARTING")),
            Err(why) => refused(why),
        };
        let _ = replies.send((seq, reply)).await;
    });
}

/// Turns a message into JSON and sends it as one text frame.
async fn send(socket: &mut WebSocket, msg: &ServerMessage) -> Result<(), axum::Error> {
    let text = serde_json::to_string(msg).expect("protocol messages always serialise");
    socket.send(Message::Text(text.into())).await
}
