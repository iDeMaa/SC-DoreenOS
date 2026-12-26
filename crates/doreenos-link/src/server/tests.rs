use super::*;
use crate::store::MemoryStore;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use doreenos_core::context::Context;
use doreenos_core::resolver::Connection;
use http_body_util::BodyExt;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;
use tower::ServiceExt; // adds `oneshot` to the router

fn flight_view(rev: u64) -> View {
    View {
        rev,
        page: Context::Flight,
        pinned: false,
        game: Connection::Connected,
        ..View::default()
    }
}

/// Sends one request straight into the router, with no socket, as if it came from `from`.
/// Returns status, content type and body.
async fn send_from(
    app: Router,
    mut request: Request<Body>,
    from: IpAddr,
) -> (StatusCode, Option<String>, String) {
    // A real server adds the client address; with oneshot we add it ourselves.
    request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::new(from, 50_000)));
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        content_type,
        String::from_utf8(bytes.to_vec()).unwrap(),
    )
}

/// A tablet on the home Wi-Fi.
fn tablet() -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20))
}

/// A GET request that carries the token of an already paired device.
fn paired_get(path: &str) -> Request<Body> {
    Request::get(path)
        .header(header::COOKIE, format!("{DEVICE_COOKIE}={TEST_TOKEN}"))
        .body(Body::empty())
        .unwrap()
}

/// Sends a paired GET request from `from`.
async fn get_from(app: Router, path: &str, from: IpAddr) -> (StatusCode, Option<String>, String) {
    send_from(app, paired_get(path), from).await
}

/// Same as `get_from`, from a tablet on the home Wi-Fi.
async fn get_path(app: Router, path: &str) -> (StatusCode, Option<String>, String) {
    get_from(app, path, tablet()).await
}

/// The token of the device that `paired_state` adds.
const TEST_TOKEN: &str = "test-token";

/// State with an empty in-memory store.
fn new_state(views: watch::Receiver<Views>) -> LinkState {
    LinkState::new(views, Arc::new(MemoryStore::default())).unwrap()
}

/// State with one device already paired, using `TEST_TOKEN`.
fn paired_state(views: watch::Receiver<Views>) -> LinkState {
    let state = new_state(views);
    state.devices.lock().unwrap().add(
        "test tablet",
        &DeviceToken::presented(TEST_TOKEN),
        SystemTime::now(),
    );
    state
}

#[tokio::test]
async fn health_says_ok() {
    let (_tx, rx) = watch::channel(Views::default());
    let (status, _, body) = get_path(router(paired_state(rx)), "/health").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "ok");
}

#[tokio::test]
async fn view_returns_the_current_view_as_json() {
    let (_tx, rx) = watch::channel(flight_view(3).into());
    let (status, content_type, body) = get_path(router(paired_state(rx)), "/view").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(content_type.as_deref(), Some("application/json"));
    assert_eq!(
        body,
        r#"{"rev":3,"page":"flight","pinned":false,"auto":"offline","game":"connected","annunciators":[],"panels":[],"header":[{"id":"atc","label":"Request landing","button":"ATC","text":"","on":null,"available":true,"severity":"normal","pressable":false,"arm":false,"momentary":true}]}"#
    );
}

#[tokio::test]
async fn view_follows_the_channel() {
    let (tx, rx) = watch::channel(Views::default());
    let app = router(paired_state(rx));

    let (_, _, before) = get_path(app.clone(), "/view").await;
    tx.send(flight_view(1).into()).unwrap();
    let (_, _, after) = get_path(app, "/view").await;

    assert!(before.contains(r#""page":"offline""#), "{before}");
    assert!(after.contains(r#""page":"flight""#), "{after}");
}

#[tokio::test]
async fn unknown_path_is_404() {
    let (_tx, rx) = watch::channel(Views::default());
    let (status, _, _) = get_path(router(paired_state(rx)), "/nope").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn bind_reports_a_port_already_in_use() {
    // Take a free port first, then ask bind for the same one.
    let taken = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = taken.local_addr().unwrap();

    let err = bind(addr).await.expect_err("bind should fail");

    match err {
        LinkError::Bind {
            addr: failed,
            source,
        } => {
            assert_eq!(failed, addr);
            assert_eq!(source.kind(), std::io::ErrorKind::AddrInUse);
        }
        other => panic!("expected a Bind error, got {other:?}"),
    }
}

#[tokio::test]
async fn bind_error_message_names_the_address() {
    let taken = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = taken.local_addr().unwrap();

    let message = bind(addr).await.unwrap_err().to_string();

    assert_eq!(message, format!("could not open {addr}"));
}

#[tokio::test]
async fn public_address_gets_403_on_every_route() {
    let (_tx, rx) = watch::channel(Views::default());
    let app = router(paired_state(rx));
    let public = IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8));

    for path in ["/health", "/view", "/ws", "/nope"] {
        let (status, _, _) = get_from(app.clone(), path, public).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
    }
}

#[tokio::test]
async fn this_pc_is_allowed() {
    let (_tx, rx) = watch::channel(Views::default());
    let app = router(paired_state(rx));

    let (status, _, body) = get_from(app, "/health", IpAddr::V4(Ipv4Addr::LOCALHOST)).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "ok");
}

// ---- Pairing over HTTP ----

/// `POST /pair` with a JSON body, from the tablet.
fn pair_request(code: &str) -> Request<Body> {
    Request::post("/pair")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(format!(
            r#"{{"code":"{code}","name":"tablet"}}"#
        )))
        .unwrap()
}

/// Sends `POST /pair` and returns status, the `Set-Cookie` header and the body.
async fn pair_with(app: Router, code: &str) -> (StatusCode, Option<String>, String) {
    let mut request = pair_request(code);
    request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::new(tablet(), 50_000)));
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, cookie, String::from_utf8(bytes.to_vec()).unwrap())
}

/// A code that is never the real one: real codes are 6 digits.
const WRONG: &str = "wrong";

#[tokio::test]
async fn view_and_ws_need_a_paired_device() {
    let (_tx, rx) = watch::channel(Views::default());
    let app = router(new_state(rx));

    for path in ["/view", "/ws"] {
        let request = Request::get(path).body(Body::empty()).unwrap();
        let (status, _, _) = send_from(app.clone(), request, tablet()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
    }
}

#[tokio::test]
async fn an_unknown_token_is_refused() {
    let (_tx, rx) = watch::channel(Views::default());
    let app = router(paired_state(rx));
    let request = Request::get("/view")
        .header(header::COOKIE, format!("{DEVICE_COOKIE}=made-up"))
        .body(Body::empty())
        .unwrap();

    let (status, _, _) = send_from(app, request, tablet()).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn health_and_pair_work_without_a_cookie() {
    let (_tx, rx) = watch::channel(Views::default());
    let app = router(new_state(rx));

    let request = Request::get("/health").body(Body::empty()).unwrap();
    let (status, _, _) = send_from(app.clone(), request, tablet()).await;
    assert_eq!(status, StatusCode::OK);

    // No code started, but the route itself is reachable.
    let (status, _, _) = pair_with(app, "123456").await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn right_code_gives_a_cookie_that_opens_the_view() {
    let (_tx, rx) = watch::channel(flight_view(5).into());
    let state = new_state(rx);
    let code = state.start_pairing();
    let app = router(state.clone());

    let (status, set_cookie, _) = pair_with(app.clone(), code.as_str()).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let set_cookie = set_cookie.expect("a Set-Cookie header");

    // The browser sends back only `name=value`, the part before the first `;`.
    let pair = set_cookie.split(';').next().unwrap().to_owned();
    let request = Request::get("/view")
        .header(header::COOKIE, pair)
        .body(Body::empty())
        .unwrap();
    let (status, _, body) = send_from(app, request, tablet()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(r#""rev":5"#), "{body}");

    let devices = state.devices.lock().unwrap();
    assert_eq!(devices.devices().len(), 1);
    assert_eq!(devices.devices()[0].name, "tablet");
}

#[tokio::test]
async fn device_cookie_is_http_only_secure_strict_and_permanent() {
    let (_tx, rx) = watch::channel(Views::default());
    let state = new_state(rx);
    let code = state.start_pairing();

    let (_, set_cookie, _) = pair_with(router(state), code.as_str()).await;

    let set_cookie = set_cookie.unwrap();
    assert!(
        set_cookie.starts_with(&format!("{DEVICE_COOKIE}=")),
        "{set_cookie}"
    );
    assert!(set_cookie.contains("HttpOnly"), "{set_cookie}");
    assert!(set_cookie.contains("Secure"), "{set_cookie}");
    assert!(set_cookie.contains("SameSite=Strict"), "{set_cookie}");
    assert!(set_cookie.contains("Path=/"), "{set_cookie}");
    assert!(set_cookie.contains("Max-Age="), "{set_cookie}");
}

#[tokio::test]
async fn a_code_works_only_once() {
    let (_tx, rx) = watch::channel(Views::default());
    let state = new_state(rx);
    let code = state.start_pairing();
    let app = router(state);

    let (first, _, _) = pair_with(app.clone(), code.as_str()).await;
    let (second, cookie, body) = pair_with(app, code.as_str()).await;

    assert_eq!(first, StatusCode::NO_CONTENT);
    assert_eq!(second, StatusCode::CONFLICT);
    assert_eq!(cookie, None);
    assert_eq!(body, r#"{"reason":"no_code"}"#);
}

#[tokio::test]
async fn wrong_code_is_401_with_tries_left() {
    let (_tx, rx) = watch::channel(Views::default());
    let state = new_state(rx);
    state.start_pairing();

    let (status, cookie, body) = pair_with(router(state), WRONG).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(cookie, None);
    assert_eq!(body, r#"{"reason":"wrong","left":4}"#);
}

#[tokio::test]
async fn five_wrong_codes_lock_pairing_with_429() {
    let (_tx, rx) = watch::channel(Views::default());
    let state = new_state(rx);
    let code = state.start_pairing();
    let app = router(state);

    for _ in 0..4 {
        let (status, _, _) = pair_with(app.clone(), WRONG).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, _, body) = pair_with(app.clone(), WRONG).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body, r#"{"reason":"locked","for_secs":60}"#);

    // Even the right code is refused during the lockout.
    let (status, cookie, _) = pair_with(app, code.as_str()).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(cookie, None);
}

#[tokio::test]
async fn old_code_is_410() {
    let (_tx, rx) = watch::channel(Views::default());
    let state = new_state(rx);
    // Pretend the code was made 6 minutes ago.
    let six_minutes_ago = Instant::now()
        .checked_sub(Duration::from_secs(6 * 60))
        .expect("this machine has been up for 6 minutes");
    let code = state.pairing.lock().unwrap().start(six_minutes_ago);

    let (status, cookie, body) = pair_with(router(state), code.as_str()).await;

    assert_eq!(status, StatusCode::GONE);
    assert_eq!(cookie, None);
    assert_eq!(body, r#"{"reason":"expired"}"#);
}

#[tokio::test]
async fn no_code_is_409() {
    let (_tx, rx) = watch::channel(Views::default());

    let (status, _, body) = pair_with(router(new_state(rx)), "123456").await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body, r#"{"reason":"no_code"}"#);
}

#[tokio::test]
async fn a_new_code_replaces_the_old_one() {
    let (_tx, rx) = watch::channel(Views::default());
    let state = new_state(rx);
    let old = state.start_pairing();
    let new = state.start_pairing();
    let app = router(state);

    if old != new {
        let (status, _, _) = pair_with(app.clone(), old.as_str()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, _, _) = pair_with(app, new.as_str()).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn forgotten_device_loses_access() {
    let (_tx, rx) = watch::channel(Views::default());
    let state = paired_state(rx);
    let app = router(state.clone());
    let (before, _, _) = get_path(app.clone(), "/view").await;

    assert!(state.forget(1));
    let (after, _, _) = get_path(app, "/view").await;

    assert_eq!(before, StatusCode::OK);
    assert_eq!(after, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn forget_sends_the_id_to_open_sockets() {
    let (_tx, rx) = watch::channel(Views::default());
    let state = paired_state(rx);
    let mut revoked = state.revoked.subscribe();

    assert!(state.forget(1));
    assert!(!state.forget(1), "already gone");

    assert_eq!(revoked.recv().await.unwrap(), 1);
    assert!(
        revoked.try_recv().is_err(),
        "only one message for one forget"
    );
}

// ---- Saved devices ----

#[tokio::test]
async fn a_paired_device_is_still_paired_after_a_restart() {
    let store: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
    let (_tx, rx) = watch::channel(flight_view(2).into());
    let before = LinkState::new(rx.clone(), store.clone()).unwrap();
    let code = before.start_pairing();
    let (_, set_cookie, _) = pair_with(router(before), code.as_str()).await;
    let cookie = set_cookie.unwrap().split(';').next().unwrap().to_owned();

    // A new state from the same store is what the next start of DoreenOS sees.
    let after = LinkState::new(rx, store).unwrap();
    let request = Request::get("/view")
        .header(header::COOKIE, cookie)
        .body(Body::empty())
        .unwrap();
    let (status, _, _) = send_from(router(after), request, tablet()).await;

    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_forgotten_device_stays_forgotten_after_a_restart() {
    let store: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
    let (_tx, rx) = watch::channel(Views::default());
    let state = LinkState::new(rx.clone(), store.clone()).unwrap();
    let code = state.start_pairing();
    pair_with(router(state.clone()), code.as_str()).await;

    assert!(state.forget(1));
    let after = LinkState::new(rx, store).unwrap();

    assert!(after.devices.lock().unwrap().devices().is_empty());
}

#[tokio::test]
async fn a_wrong_code_saves_nothing() {
    let store: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
    let (_tx, rx) = watch::channel(Views::default());
    let state = LinkState::new(rx, store.clone()).unwrap();
    state.start_pairing();

    pair_with(router(state), WRONG).await;

    assert_eq!(store.get("devices").unwrap(), None);
}

#[tokio::test]
async fn devices_lists_every_paired_device_in_order_and_drops_forgotten_ones() {
    let (_tx, rx) = watch::channel(Views::default());
    let state = new_state(rx);
    let app = router(state.clone());
    let first = state.start_pairing();
    let (one, _, _) = pair_with(app.clone(), first.as_str()).await;
    let second = state.start_pairing();
    let (two, _, _) = pair_with(app, second.as_str()).await;
    assert_eq!((one, two), (StatusCode::NO_CONTENT, StatusCode::NO_CONTENT));

    let both: Vec<u32> = state.devices().iter().map(|d| d.id).collect();
    state.forget(1);
    let after: Vec<u32> = state.devices().iter().map(|d| d.id).collect();

    assert_eq!(both, vec![1, 2]);
    assert_eq!(after, vec![2]);
}

// ---- The VR panel ----

/// What `/view` answers to this token.
async fn view_with(state: &LinkState, token: &DeviceToken) -> StatusCode {
    let request = Request::get("/view")
        .header(
            header::COOKIE,
            format!("{DEVICE_COOKIE}={}", token.as_str()),
        )
        .body(Body::empty())
        .unwrap();
    send_from(router(state.clone()), request, tablet()).await.0
}

#[tokio::test]
async fn the_vr_panel_gets_in_with_its_newest_token_only() {
    let (_tx, rx) = watch::channel(Views::default());
    let state = new_state(rx);
    let (first, second) = (DeviceToken::random(), DeviceToken::random());
    assert_eq!(view_with(&state, &first).await, StatusCode::UNAUTHORIZED);

    state.let_panel_in(Some(&first));
    assert_eq!(view_with(&state, &first).await, StatusCode::OK);
    assert_eq!(view_with(&state, &second).await, StatusCode::UNAUTHORIZED);

    let mut revoked = state.revoked.subscribe();
    state.let_panel_in(Some(&second));
    assert_eq!(view_with(&state, &first).await, StatusCode::UNAUTHORIZED);
    assert_eq!(view_with(&state, &second).await, StatusCode::OK);
    assert_eq!(revoked.try_recv(), Ok(PANEL), "the old page ends");

    state.let_panel_in(None);
    assert_eq!(view_with(&state, &second).await, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_vr_panel_takes_no_place_and_is_never_saved() {
    let store: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
    let (_tx, rx) = watch::channel(Views::default());
    let state = LinkState::new(rx, store.clone()).unwrap();

    state.let_panel_in(Some(&DeviceToken::random()));

    assert!(state.devices().is_empty());
    assert_eq!(store.get("devices").unwrap(), None);
}

// ---- Pairing status ----

/// `GET /pair/status` with no cookie, from the tablet, parsed as JSON.
async fn pair_status_of(app: Router) -> (StatusCode, serde_json::Value) {
    let request = Request::get("/pair/status").body(Body::empty()).unwrap();
    let (status, content_type, body) = send_from(app, request, tablet()).await;
    assert_eq!(content_type.as_deref(), Some("application/json"));
    (status, serde_json::from_str(&body).unwrap())
}

#[tokio::test]
async fn pair_status_needs_no_cookie_and_names_this_pc() {
    let (_tx, rx) = watch::channel(Views::default());

    let (status, json) = pair_status_of(router(new_state(rx))).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["state"], "closed");
    let name = json["pc_name"].as_str().unwrap();
    assert!(!name.is_empty());
}

#[tokio::test]
async fn pair_status_shows_the_seconds_left_on_a_new_code() {
    let (_tx, rx) = watch::channel(Views::default());
    let state = new_state(rx);
    state.start_pairing();

    let (_, json) = pair_status_of(router(state)).await;

    assert_eq!(json["state"], "open");
    let left = json["expires_in_secs"].as_u64().unwrap();
    assert_eq!(left, 300);
}

#[tokio::test]
async fn pair_status_shows_the_lockout() {
    let (_tx, rx) = watch::channel(Views::default());
    let state = new_state(rx);
    state.start_pairing();
    for _ in 0..5 {
        pair_with(router(state.clone()), WRONG).await;
    }

    let (_, json) = pair_status_of(router(state)).await;

    assert_eq!(json["state"], "locked");
    assert_eq!(json["for_secs"], 60);
}

#[tokio::test]
async fn pair_status_is_closed_once_the_code_is_used() {
    let (_tx, rx) = watch::channel(Views::default());
    let state = new_state(rx);
    let code = state.start_pairing();
    pair_with(router(state.clone()), code.as_str()).await;

    let (_, json) = pair_status_of(router(state)).await;

    assert_eq!(json["state"], "closed");
}

#[tokio::test]
async fn pair_status_is_lan_only() {
    let (_tx, rx) = watch::channel(Views::default());
    let request = Request::get("/pair/status").body(Body::empty()).unwrap();
    let public = IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8));

    let (status, _, _) = send_from(router(new_state(rx)), request, public).await;

    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[test]
fn pairing_status_is_open_for_five_minutes_after_start_pairing() {
    let (_tx, rx) = watch::channel(Views::default());
    let state = new_state(rx);
    assert_eq!(state.pairing_status(), PairingStatus::Closed);

    state.start_pairing();

    assert_eq!(
        state.pairing_status(),
        PairingStatus::Open {
            expires_in_secs: 300
        }
    );
}

// ---- Renaming ----

#[test]
fn rename_is_saved_for_the_next_start() {
    let store: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
    let (_tx, rx) = watch::channel(Views::default());
    let before = LinkState::new(rx.clone(), store.clone()).unwrap();
    before.devices.lock().unwrap().add(
        "tablet",
        &DeviceToken::presented(TEST_TOKEN),
        SystemTime::now(),
    );

    before.rename(1, "Cockpit tablet").unwrap();

    // A new state from the same store is what the next start of DoreenOS sees.
    let after = LinkState::new(rx, store).unwrap();
    assert_eq!(after.devices()[0].name, "Cockpit tablet");
}

#[test]
fn rename_errors_reach_the_caller() {
    let (_tx, rx) = watch::channel(Views::default());
    let state = paired_state(rx);

    assert_eq!(state.rename(1, " "), Err(RenameError::EmptyName));
    assert_eq!(state.rename(7, "x"), Err(RenameError::UnknownDevice));
    assert_eq!(state.devices()[0].name, "test tablet");
}

#[tokio::test]
async fn a_renamed_device_keeps_its_access() {
    let (_tx, rx) = watch::channel(Views::default());
    let state = paired_state(rx);

    state.rename(1, "Cockpit tablet").unwrap();

    let (status, _, _) = get_path(router(state), "/view").await;
    assert_eq!(status, StatusCode::OK);
}

#[test]
fn rename_error_messages_read_well_on_the_pc() {
    assert_eq!(
        RenameError::UnknownDevice.to_string(),
        "that device is no longer paired"
    );
    assert_eq!(
        RenameError::EmptyName.to_string(),
        "the name can't be empty"
    );
}

#[tokio::test]
async fn full_device_list_is_409_and_does_not_spend_the_code() {
    let (_tx, rx) = watch::channel(Views::default());
    let state = new_state(rx);
    for _ in 0..crate::pairing::MAX_DEVICES {
        state.devices.lock().unwrap().add(
            "tablet",
            &DeviceToken::presented("some-other-token"),
            SystemTime::now(),
        );
    }
    let code = state.start_pairing();

    let (status, cookie, body) = pair_with(router(state.clone()), code.as_str()).await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(cookie, None);
    assert_eq!(body, r#"{"reason":"full"}"#);

    // Forget one on the PC, and the same code still pairs.
    let first = state.devices()[0].id;
    assert!(state.forget(first));
    let (status, cookie, _) = pair_with(router(state), code.as_str()).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(cookie.is_some());
}

#[tokio::test]
async fn browsers_check_every_file_before_reusing_it() {
    let (_tx, views) = watch::channel(flight_view(1).into());
    let app = router(new_state(views));

    // A missing file too: a kept 404 would leave the page unstyled after the next build.
    for path in ["/", "/health", "/assets/gone.css"] {
        let mut request = Request::get(path).body(Body::empty()).unwrap();
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(tablet(), 50_000)));
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "no-cache",
            "{path}"
        );
    }
}

#[test]
fn the_device_page_is_found_wherever_doreenos_starts() {
    let root = tempfile::tempdir().unwrap();
    let page = |dir: &std::path::Path| {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("index.html"), "").unwrap();
    };
    let elsewhere = root.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();

    // Installed: the `web` folder next to the app.
    let install = root.path().join("DoreenOS");
    page(&install.join("web"));
    let found = find_web_dir(&elsewhere, &install.join("doreenos-host.exe"));
    assert_eq!(found, install.join("web"));

    // A build in the project: `web/dist`, never the `web` source folder beside it.
    let project = root.path().join("project");
    page(&project.join("web"));
    page(&project.join("web/dist"));
    let exe = project.join("target/debug/doreenos-host.exe");
    assert_eq!(find_web_dir(&elsewhere, &exe), project.join("web/dist"));
}
