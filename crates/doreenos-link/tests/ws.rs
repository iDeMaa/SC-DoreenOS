//! WebSocket tests: a real server on a random local port and a real WebSocket client.
//! No tablet and no game needed.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use doreenos_core::context::Context;
use doreenos_core::protocol::{View, Views};
use doreenos_core::resolver::Connection;
use doreenos_link::input::{Choice, PageChoice};
use doreenos_link::server::{LinkState, bind, serve};
use doreenos_link::store::MemoryStore;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::COOKIE;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;

fn view(rev: u64, page: Context) -> View {
    View {
        rev,
        page,
        pinned: false,
        game: Connection::Connected,
        ..View::default()
    }
}

/// A running link server with one paired device.
struct Link {
    addr: SocketAddr,
    /// The game session's side of the view channel.
    tx: watch::Sender<Views>,
    /// A clone of the server's state, to forget devices.
    state: LinkState,
    /// `dos_device=<token>`, ready for a `Cookie` header.
    cookie: String,
    /// The session's side of the choice channel.
    choices: mpsc::Receiver<Choice>,
}

/// Starts the link on 127.0.0.1 with a free port and pairs one device through `POST /pair`.
async fn start_link(first: View) -> Link {
    let (tx, rx) = watch::channel(first.into());
    let (choices_tx, choices) = mpsc::channel(4);
    let state = LinkState::new(rx, Arc::new(MemoryStore::default()))
        .unwrap()
        .with_choices(choices_tx);
    let listener = bind("127.0.0.1:0".parse().unwrap()).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(serve(listener, state.clone()));
    let code = state.start_pairing();
    let (status, cookie) = post_pair(addr, code.as_str()).await;
    assert_eq!(status, 204, "pairing failed");
    Link {
        addr,
        tx,
        state,
        cookie: cookie.expect("a Set-Cookie header"),
        choices,
    }
}

/// Sends `POST /pair` over a plain socket, like a browser would.
/// Returns the status code and the cookie (`name=value`) if the server set one.
async fn post_pair(addr: SocketAddr, code: &str) -> (u16, Option<String>) {
    let body = format!(r#"{{"code":"{code}","name":"test"}}"#);
    let request = format!(
        "POST /pair HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();

    let status = response[9..12].parse().unwrap(); // "HTTP/1.1 204 ..."
    let cookie = response
        .lines()
        .find_map(|line| line.strip_prefix("set-cookie: "))
        .map(|value| value.split(';').next().unwrap().to_owned());
    (status, cookie)
}

/// Opens `/ws`, sending `cookie` if there is one.
async fn try_connect(
    addr: SocketAddr,
    cookie: Option<&str>,
) -> Result<Client, tokio_tungstenite::tungstenite::Error> {
    let mut request = format!("ws://{addr}/ws").into_client_request().unwrap();
    if let Some(cookie) = cookie {
        request
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(cookie).unwrap());
    }
    connect_async(request)
        .await
        .map(|(client, _response)| client)
}

/// Opens `/ws` as the paired device.
async fn connect(link: &Link) -> Client {
    try_connect(link.addr, Some(&link.cookie)).await.unwrap()
}

/// The next text message as JSON, or `None` if nothing arrives within `wait`
/// or the server closed the socket.
async fn next_within(client: &mut Client, wait: Duration) -> Option<Value> {
    timeout(wait, async {
        while let Some(msg) = client.next().await {
            match msg {
                Ok(Message::Text(text)) => return Some(serde_json::from_str(&text).unwrap()),
                Ok(Message::Close(_)) | Err(_) => return None,
                Ok(_) => continue, // pings and other frames
            }
        }
        None
    })
    .await
    .unwrap_or(None)
}

async fn next(client: &mut Client) -> Value {
    next_within(client, Duration::from_secs(5))
        .await
        .expect("a message within 5 s")
}

/// Connects and reads past the greeting (hello + current view).
async fn connect_and_greet(link: &Link) -> Client {
    let mut client = connect(link).await;
    assert_eq!(next(&mut client).await["type"], "hello");
    assert_eq!(next(&mut client).await["type"], "view");
    client
}

#[tokio::test]
async fn first_messages_are_hello_then_the_current_view() {
    let link = start_link(view(4, Context::Landed)).await;
    let mut client = connect(&link).await;

    assert_eq!(
        next(&mut client).await,
        serde_json::json!({"type": "hello", "protocol": 10})
    );
    assert_eq!(
        next(&mut client).await,
        serde_json::json!({
            "type": "view", "rev": 4, "page": "landed", "pinned": false, "auto": "offline",
            "game": "connected", "annunciators": [], "panels": [],
            "header": [{
                "id": "atc", "label": "Request landing", "button": "ATC", "text": "", "on": null,
                "available": true, "severity": "normal", "pressable": false, "arm": false,
                "momentary": true
            }]
        })
    );
}

#[tokio::test]
async fn a_change_reaches_the_client() {
    let link = start_link(view(1, Context::Landed)).await;
    let mut client = connect_and_greet(&link).await;

    link.tx.send(view(2, Context::Flight).into()).unwrap();

    let msg = next(&mut client).await;
    assert_eq!(msg["type"], "view");
    assert_eq!(msg["rev"], 2);
    assert_eq!(msg["page"], "flight");
}

#[tokio::test]
async fn slow_client_gets_only_the_newest_view() {
    let link = start_link(view(1, Context::Landed)).await;
    let mut client = connect_and_greet(&link).await;

    // Three changes before the server task gets a chance to run
    // (a #[tokio::test] runs everything on one thread).
    link.tx.send(view(2, Context::Approach).into()).unwrap();
    link.tx.send(view(3, Context::Flight).into()).unwrap();
    link.tx.send(view(4, Context::Quantum).into()).unwrap();

    let msg = next(&mut client).await;
    assert_eq!(msg["rev"], 4, "expected only the newest view, got {msg}");
    assert_eq!(msg["page"], "quantum");

    // No backlog of older views follows (a heartbeat would only come after 2 s).
    let extra = next_within(&mut client, Duration::from_millis(500)).await;
    assert_eq!(extra, None, "unexpected extra message");
}

#[tokio::test]
async fn heartbeat_arrives_every_2_s_with_the_current_rev() {
    let link = start_link(view(9, Context::Flight)).await;
    let mut client = connect_and_greet(&link).await;

    let msg = next_within(&mut client, Duration::from_secs(3))
        .await
        .expect("a heartbeat within 3 s");
    assert_eq!(msg, serde_json::json!({"type": "heartbeat", "rev": 9}));
}

#[tokio::test]
async fn client_messages_do_not_break_the_link() {
    let link = start_link(view(1, Context::Landed)).await;
    let mut client = connect_and_greet(&link).await;

    client
        .send(Message::Text(r#"{"type":"hello","client":"test"}"#.into()))
        .await
        .unwrap();
    client.send(Message::Text("not json".into())).await.unwrap();
    link.tx.send(view(2, Context::Flight).into()).unwrap();

    assert_eq!(next(&mut client).await["page"], "flight");
}

#[tokio::test]
async fn one_client_leaving_does_not_affect_others() {
    let link = start_link(view(1, Context::Landed)).await;
    let mut leaving = connect_and_greet(&link).await;
    let mut staying = connect_and_greet(&link).await;

    leaving.close(None).await.unwrap();
    drop(leaving);
    link.tx.send(view(2, Context::Flight).into()).unwrap();

    assert_eq!(next(&mut staying).await["page"], "flight");
    // And a new client can still connect and is greeted with the current view.
    let mut newcomer = connect(&link).await;
    assert_eq!(next(&mut newcomer).await["type"], "hello");
    assert_eq!(next(&mut newcomer).await["page"], "flight");
}

#[tokio::test]
async fn socket_closes_when_the_session_ends() {
    let link = start_link(view(1, Context::Landed)).await;
    let mut client = connect_and_greet(&link).await;

    drop(link.tx); // the game session is gone: views.changed() now fails

    let after = next_within(&mut client, Duration::from_secs(2)).await;
    assert_eq!(after, None, "expected the socket to close, got {after:?}");
}

#[tokio::test]
async fn ws_without_a_cookie_is_refused() {
    let link = start_link(view(1, Context::Landed)).await;

    let err = try_connect(link.addr, None)
        .await
        .expect_err("should be refused");

    match err {
        tokio_tungstenite::tungstenite::Error::Http(response) => {
            assert_eq!(response.status(), 401)
        }
        other => panic!("expected an HTTP 401, got {other:?}"),
    }
}

#[tokio::test]
async fn forgetting_the_device_closes_its_socket() {
    let link = start_link(view(1, Context::Landed)).await;
    let mut client = connect_and_greet(&link).await;

    assert!(link.state.forget(1));

    let after = next_within(&mut client, Duration::from_secs(2)).await;
    assert_eq!(after, None, "expected the socket to close, got {after:?}");
    // And it can't come back with the same cookie.
    assert!(try_connect(link.addr, Some(&link.cookie)).await.is_err());
}

#[tokio::test]
async fn forgetting_another_device_keeps_the_socket_open() {
    let link = start_link(view(1, Context::Landed)).await;
    let mut client = connect_and_greet(&link).await;

    assert!(!link.state.forget(99)); // nobody has id 99
    link.tx.send(view(2, Context::Flight).into()).unwrap();

    assert_eq!(next(&mut client).await["page"], "flight");
}

// ---- Who is connected ----

/// Waits until the server counts the device as connected (or not), up to 2 s.
async fn wait_until_connected(link: &Link, id: u32, expected: bool) {
    for _ in 0..100 {
        if link.state.is_connected(id) == expected {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("device {id}: is_connected never became {expected}");
}

#[tokio::test]
async fn a_device_counts_as_connected_while_its_socket_is_open() {
    let link = start_link(view(1, Context::Landed)).await;
    assert!(!link.state.is_connected(1), "paired, but not open yet");

    let client = connect_and_greet(&link).await;
    assert!(link.state.is_connected(1));

    drop(client);
    wait_until_connected(&link, 1, false).await;
}

#[tokio::test]
async fn a_forgotten_device_stops_counting_as_connected() {
    let link = start_link(view(1, Context::Landed)).await;
    let _client = connect_and_greet(&link).await;

    link.state.forget(1);

    wait_until_connected(&link, 1, false).await;
}

// ---- Presses ----

/// Like `start_link`, with a fake gate that answers every press with `outcome` and reports
/// what it got.
async fn start_link_with_gate(
    outcome: doreenos_core::protocol::PressOutcome,
) -> (Link, tokio::sync::mpsc::Receiver<(u32, Context, String)>) {
    let (tx, rx) = watch::channel(view(1, Context::Flight).into());
    let (gate_tx, mut gate_rx) = tokio::sync::mpsc::channel::<doreenos_link::input::Press>(8);
    let (seen_tx, seen_rx) = tokio::sync::mpsc::channel(8);
    tokio::spawn(async move {
        while let Some(press) = gate_rx.recv().await {
            let _ = seen_tx
                .send((press.device(), press.page(), press.item().to_owned()))
                .await;
            press.answer(outcome);
        }
    });
    let state = LinkState::new(rx, Arc::new(MemoryStore::default()))
        .unwrap()
        .with_presses(gate_tx);
    let listener = bind("127.0.0.1:0".parse().unwrap()).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(serve(listener, state.clone()));
    let code = state.start_pairing();
    let (status, cookie) = post_pair(addr, code.as_str()).await;
    assert_eq!(status, 204, "pairing failed");
    let link = Link {
        addr,
        tx,
        state,
        cookie: cookie.unwrap(),
        choices: mpsc::channel(1).1,
    };
    (link, seen_rx)
}

async fn send_press(client: &mut Client, seq: u64, item: &str) {
    let msg = serde_json::json!({"type": "press", "seq": seq, "page": "flight", "item": item});
    client
        .send(Message::Text(msg.to_string().into()))
        .await
        .unwrap();
}

/// The next message that isn't a heartbeat.
async fn next_result(client: &mut Client) -> Value {
    loop {
        let msg = next(client).await;
        if msg["type"] == "press_result" {
            return msg;
        }
    }
}

#[tokio::test]
async fn a_press_reaches_the_gate_and_its_outcome_comes_back() {
    use doreenos_core::protocol::PressOutcome;
    let (link, mut seen) = start_link_with_gate(PressOutcome::Sent).await;
    let mut client = connect_and_greet(&link).await;

    send_press(&mut client, 7, "lights").await;

    let result = next_result(&mut client).await;
    assert_eq!(
        result,
        serde_json::json!({"type": "press_result", "seq": 7, "outcome": "sent"})
    );
    let device = link.state.devices()[0].id;
    assert_eq!(
        seen.recv().await.unwrap(),
        (device, Context::Flight, "lights".to_owned())
    );
}

#[tokio::test]
async fn without_a_gate_every_press_is_refused() {
    let link = start_link(view(1, Context::Flight)).await;
    let mut client = connect_and_greet(&link).await;

    send_press(&mut client, 3, "lights").await;

    let result = next_result(&mut client).await;
    assert_eq!(result["seq"], 3);
    assert_eq!(result["outcome"], "not_allowed");
}

#[tokio::test]
async fn a_message_the_pc_does_not_understand_is_ignored() {
    let link = start_link(view(1, Context::Flight)).await;
    let mut client = connect_and_greet(&link).await;

    client
        .send(Message::Text(r#"{"type":"press","seq":1}"#.into()))
        .await
        .unwrap();
    link.tx.send(view(2, Context::Landed).into()).unwrap();

    // Still connected: the next view arrives.
    let next_view = loop {
        let msg = next(&mut client).await;
        if msg["type"] == "view" {
            break msg;
        }
    };
    assert_eq!(next_view["page"], "landed");
}

/// The next choice the session gets.
async fn next_choice(link: &mut Link) -> Choice {
    timeout(Duration::from_secs(5), link.choices.recv())
        .await
        .expect("a choice within 5 s")
        .unwrap()
}

#[tokio::test]
async fn pin_and_follow_auto_reach_the_session_with_the_device() {
    let mut link = start_link(view(1, Context::Landed)).await;
    let mut client = connect_and_greet(&link).await;
    let device = link.state.devices()[0].id;

    for (message, page) in [
        (r#"{"type":"pin","page":"quantum"}"#, Some(Context::Quantum)),
        (r#"{"type":"follow_auto"}"#, None),
    ] {
        client.send(Message::Text(message.into())).await.unwrap();
        let choice = Choice::Page(PageChoice { device, page });
        assert_eq!(next_choice(&mut link).await, choice);
    }
}

#[tokio::test]
async fn the_volatile_timer_reaches_the_session() {
    let mut link = start_link(view(1, Context::Mining)).await;
    let mut client = connect_and_greet(&link).await;

    for run in [true, false] {
        let message = format!(r#"{{"type":"volatile_timer","run":{run}}}"#);
        client.send(Message::Text(message.into())).await.unwrap();
        assert_eq!(next_choice(&mut link).await, Choice::VolatileTimer(run));
    }
}

#[tokio::test]
async fn each_device_gets_only_its_own_view() {
    let mut link = start_link(view(1, Context::Flight)).await;
    let mut first = connect_and_greet(&link).await;
    let code = link.state.start_pairing();
    let (_, cookie) = post_pair(link.addr, code.as_str()).await;
    link.cookie = cookie.unwrap();
    let mut second = connect_and_greet(&link).await;
    let second_id = link.state.devices()[1].id;

    // The second device pins Quantum: the first one hears nothing.
    let mut views = Views::from(view(1, Context::Flight));
    views.devices.insert(second_id, view(2, Context::Quantum));
    link.tx.send(views.clone()).unwrap();
    assert_eq!(next(&mut second).await["page"], "quantum");
    assert_eq!(
        next_within(&mut first, Duration::from_millis(300)).await,
        None
    );

    // Auto moves on: only the first one follows.
    views.auto = view(2, Context::Landed);
    link.tx.send(views).unwrap();
    assert_eq!(next(&mut first).await["page"], "landed");
    assert_eq!(
        next_within(&mut second, Duration::from_millis(300)).await,
        None
    );

    // A device that comes back is on its own page at once.
    drop(second);
    let mut back = connect(&link).await;
    assert_eq!(next(&mut back).await["type"], "hello");
    assert_eq!(next(&mut back).await["page"], "quantum");
}

#[tokio::test]
async fn a_settings_ask_without_a_handler_is_refused_to_that_device() {
    let link = start_link(view(1, Context::Landed)).await;
    let mut client = connect_and_greet(&link).await;
    let msg = serde_json::json!({"type": "settings", "seq": 9, "ask": {"do": "read"}});
    client
        .send(Message::Text(msg.to_string().into()))
        .await
        .unwrap();
    let reply = loop {
        let msg = next(&mut client).await;
        if msg["type"] == "settings" {
            break msg;
        }
    };
    assert_eq!(reply["seq"], 9);
    assert_eq!(reply["ok"], false);
}

/// The next logbook answer within 5 s, skipping views and heartbeats.
async fn next_logbook(client: &mut Client) -> Value {
    loop {
        let msg = next(client).await;
        if msg["type"] == "logbook" {
            return msg;
        }
    }
}

#[tokio::test]
async fn a_logbook_ask_is_answered_only_to_the_device_that_asked() {
    use doreenos_core::logbook::{LogbookAsk, LogbookReply};
    use doreenos_link::input::LogbookRequest;
    let (_tx, rx) = watch::channel(view(1, Context::Landed).into());
    let (asks, mut asked) = tokio::sync::mpsc::channel::<LogbookRequest>(8);
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let text = match request.ask() {
                LogbookAsk::Session { started } => started.to_string(),
                other => format!("{other:?}"),
            };
            request.answer(LogbookReply::Failed { text });
        }
    });
    let state = LinkState::new(rx, Arc::new(MemoryStore::default()))
        .unwrap()
        .with_logbook(asks);
    let listener = bind("127.0.0.1:0".parse().unwrap()).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(serve(listener, state.clone()));
    let (_, cookie) = post_pair(addr, state.start_pairing().as_str()).await;
    let mut one = try_connect(addr, cookie.as_deref()).await.unwrap();
    let mut two = try_connect(addr, cookie.as_deref()).await.unwrap();

    for (client, seq) in [(&mut one, 5), (&mut two, 6)] {
        let ask = serde_json::json!({"what": "session", "started": seq * 100});
        let msg = serde_json::json!({"type": "logbook", "seq": seq, "ask": ask});
        client
            .send(Message::Text(msg.to_string().into()))
            .await
            .unwrap();
    }

    for (client, seq) in [(&mut one, 5), (&mut two, 6)] {
        let reply = next_logbook(client).await;
        assert_eq!(reply["seq"], seq);
        assert_eq!(reply["reply"]["text"], (seq * 100).to_string());
    }
}

#[tokio::test]
async fn a_logbook_ask_without_a_logbook_is_refused() {
    let link = start_link(view(1, Context::Landed)).await;
    let mut client = connect_and_greet(&link).await;
    let msg = serde_json::json!({"type": "logbook", "seq": 5, "ask": {"what": "sessions"}});
    client
        .send(Message::Text(msg.to_string().into()))
        .await
        .unwrap();
    let reply = next_logbook(&mut client).await;
    assert_eq!(reply["reply"]["what"], "failed");
}
