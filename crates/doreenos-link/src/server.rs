use crate::input::{Choice, Press};
use crate::lan_guard::lan_only;
use crate::pairing::{
    Device, DeviceRegistry, DeviceToken, PANEL, PairError, Pairing, PairingCode, PairingStatus,
    RenameError, TokenHash,
};
use crate::presence::Presence;
use crate::store::{SecretStore, StoreError};
use crate::tls::ServerCert;
use axum::extract::{ConnectInfo, State, WebSocketUpgrade};
use axum::extract::{Extension, Request};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use axum::routing::post;
use axum::{Json, Router, middleware};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use axum_server::tls_rustls::RustlsConfig;
use doreenos_core::protocol::{View, Views};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Instant, SystemTime};
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use tokio::sync::mpsc;
use tokio::sync::watch;
use tower_http::services::ServeDir;
use tracing::warn;

/// The default port the device connects to (`https_port` in settings.toml can change it).
pub const LINK_PORT: u16 = 7322;

/// Where the built device page lives in the project folder.
pub const WEB_DIR: &str = "web/dist";

/// The folder the device page is served from. In the project, `web/dist`; installed, the `web`
/// folder next to the app. Found once, so DoreenOS works whatever folder it starts in (Windows
/// starts it at sign-in from somewhere else).
pub fn web_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let cwd = std::env::current_dir().unwrap_or_default();
        let exe = std::env::current_exe().unwrap_or_default();
        find_web_dir(&cwd, &exe)
    })
}

/// The first folder with an `index.html`: `web/dist` under `cwd`, then, from the app's own
/// folder upwards, `web/dist` (a build in the project) before `web` (the installed app).
fn find_web_dir(cwd: &Path, exe: &Path) -> PathBuf {
    let has_page = |dir: &Path| dir.join("index.html").is_file();
    let mut tries = vec![cwd.join(WEB_DIR)];
    for dir in exe.ancestors().skip(1) {
        tries.push(dir.join(WEB_DIR));
        tries.push(dir.join("web"));
    }
    tries
        .into_iter()
        .find(|dir| has_page(dir))
        .unwrap_or_else(|| PathBuf::from(WEB_DIR))
}

/// What every request handler can reach. axum gives each request its own clone.
#[derive(Clone)]
pub struct LinkState {
    /// The newest view of every device, from the game session. Cloning it is cheap: all clones read the same channel.
    pub views: watch::Receiver<Views>,
    /// The active pairing code and the wrong-code lockout.
    pairing: Arc<Mutex<Pairing>>,
    /// Every paired device.
    devices: Arc<Mutex<DeviceRegistry>>,
    /// The fingerprint of the VR panel's token, while there is a panel. Never saved.
    panel: Arc<Mutex<Option<TokenHash>>>,
    /// Tells open WebSockets which device was just forgotten.
    revoked: broadcast::Sender<u32>,
    /// Which devices are connected right now.
    presence: Presence,
    /// Where the device list is saved after every change.
    store: Arc<dyn SecretStore>,
    /// This PC's name, shown on the device's pairing screen.
    pc_name: Arc<str>,
    /// Where presses and page choices from devices go.
    inputs: crate::ws::Inputs,
}

/// The cookie a paired device keeps its token in.
const DEVICE_COOKIE: &str = "dos_device";

impl LinkState {
    /// New state with no pairing code, and the devices paired earlier loaded from `store`.
    pub fn new(
        views: watch::Receiver<Views>,
        store: Arc<dyn SecretStore>,
    ) -> Result<Self, StoreError> {
        let devices = DeviceRegistry::load(store.as_ref())?;
        let (revoked, _) = broadcast::channel(16);
        Ok(LinkState {
            views,
            pairing: Arc::default(),
            devices: Arc::new(Mutex::new(devices)),
            panel: Arc::default(),
            revoked,
            presence: Presence::default(),
            store,
            pc_name: this_pc_name().into(),
            inputs: crate::ws::Inputs::default(),
        })
    }

    /// Sends button presses from paired devices to `gate`. Without it, every press is refused.
    pub fn with_presses(mut self, gate: mpsc::Sender<Press>) -> Self {
        self.inputs.presses = Some(gate);
        self
    }

    /// Sends what a player chooses on a device (its page, the volatile timer) to the session.
    /// Without it, choices are ignored.
    pub fn with_choices(mut self, choices: mpsc::Sender<Choice>) -> Self {
        self.inputs.choices = Some(choices);
        self
    }

    /// Sends Settings asks from paired devices to `settings`. Without it, each is refused.
    pub fn with_settings(mut self, settings: mpsc::Sender<crate::input::SettingsRequest>) -> Self {
        self.inputs.settings = Some(settings);
        self
    }

    /// Sends Logbook asks from paired devices to `logbook`. Without it, each is refused.
    pub fn with_logbook(mut self, logbook: mpsc::Sender<crate::input::LogbookRequest>) -> Self {
        self.inputs.logbook = Some(logbook);
        self
    }

    /// This PC's name, as the device's pairing screen shows it.
    pub fn pc_name(&self) -> &str {
        &self.pc_name
    }

    /// Starts pairing: returns a new code to show on the PC. Any older code stops working.
    pub fn start_pairing(&self) -> PairingCode {
        // lock() only fails if another thread panicked while holding it, which is a bug.
        self.pairing.lock().unwrap().start(Instant::now())
    }

    /// Every paired device, oldest first. A copy, so the caller holds no lock.
    pub fn devices(&self) -> Vec<Device> {
        self.devices.lock().unwrap().devices().to_vec()
    }

    /// Whether a paired device has DoreenOS open right now.
    pub fn is_connected(&self, id: u32) -> bool {
        self.presence.has(id)
    }

    /// Renames a paired device and saves the list. A connected device stays connected.
    pub fn rename(&self, id: u32, name: &str) -> Result<(), RenameError> {
        let mut devices = self.devices.lock().unwrap();
        devices.rename(id, name)?;
        save_devices(&devices, self.store.as_ref());
        Ok(())
    }

    /// Forgets a device and disconnects it if it is connected. Returns `false` for an unknown id.
    pub fn forget(&self, id: u32) -> bool {
        let mut devices = self.devices.lock().unwrap();
        let forgotten = devices.forget(id);
        if forgotten {
            save_devices(&devices, self.store.as_ref());
            // No open sockets means no receivers; that's fine, so the error is ignored.
            let _ = self.revoked.send(id);
        }
        forgotten
    }

    /// Lets the VR panel in with `token`, as the device [`PANEL`], and no longer with an older one.
    /// `None` when there is no panel any more: a page that is still open ends.
    pub fn let_panel_in(&self, token: Option<&DeviceToken>) {
        let new = token.map(TokenHash::of);
        let before = std::mem::replace(&mut *self.panel.lock().unwrap(), new.clone());
        if before.is_some() && before != new {
            // No open sockets means no receivers; that's fine, so the error is ignored.
            let _ = self.revoked.send(PANEL);
        }
    }

    /// The device this token belongs to: a paired one, or the VR panel.
    fn owner(&self, token: &DeviceToken) -> Option<u32> {
        let paired = self.devices.lock().unwrap().find(token).map(|d| d.id);
        paired.or_else(|| {
            let panel = self.panel.lock().unwrap();
            let hash = TokenHash::of(token);
            panel.as_ref()?.is(&hash).then_some(PANEL)
        })
    }

    /// Whether a code can be typed right now, and for how long.
    pub fn pairing_status(&self) -> PairingStatus {
        self.pairing.lock().unwrap().status(Instant::now())
    }
}

/// This PC's name as Windows knows it, such as `DESKTOP-4F2K9`.
fn this_pc_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "this PC".to_owned())
}

/// Saves the device list, called while its lock is held so two saves can't overlap.
///
/// A failed save is logged, not returned: the device still works until DoreenOS restarts,
/// and a missing device is better than a pairing that fails for a storage reason.
fn save_devices(devices: &DeviceRegistry, store: &dyn SecretStore) {
    if let Err(error) = devices.save(store) {
        warn!(%error, "could not save the paired devices");
    }
}

/// What the device sends to `POST /pair`.
#[derive(serde::Deserialize)]
struct PairRequest {
    code: String,
    name: String,
}

/// Checks a typed code. On success the device is remembered and gets its token as a cookie;
/// otherwise the status and a `{"reason": ...}` body say why.
async fn pair(
    State(state): State<LinkState>,
    jar: CookieJar,
    Json(request): Json<PairRequest>,
) -> Response {
    // Checked before the code, so a full list neither spends the code nor counts a wrong try.
    if state.devices.lock().unwrap().is_full() {
        return (StatusCode::CONFLICT, Json(PairError::Full)).into_response();
    }
    let result = state
        .pairing
        .lock()
        .unwrap()
        .try_code(&request.code, Instant::now());
    match result {
        Ok(token) => {
            let mut devices = state.devices.lock().unwrap();
            devices.add(&request.name, &token, SystemTime::now());
            save_devices(&devices, state.store.as_ref());
            drop(devices); // unlock before building the response
            let cookie = Cookie::build((DEVICE_COOKIE, token.as_str().to_owned()))
                .http_only(true)
                .secure(true)
                .same_site(SameSite::Strict)
                .path("/")
                .permanent();
            (jar.add(cookie), StatusCode::NO_CONTENT).into_response()
        }
        Err(error) => {
            let status = match error {
                PairError::Wrong { .. } => StatusCode::UNAUTHORIZED,
                PairError::Locked { .. } => StatusCode::TOO_MANY_REQUESTS,
                PairError::Expired => StatusCode::GONE,
                PairError::NoCode | PairError::Full => StatusCode::CONFLICT,
            };
            (status, Json(error)).into_response()
        }
    }
}

/// What `GET /pair/status` answers, for example
/// `{"pc_name":"DESKTOP-4F2K9","state":"open","expires_in_secs":241}`.
#[derive(serde::Serialize)]
struct PairStatusResponse {
    pc_name: String,
    #[serde(flatten)]
    pairing: PairingStatus,
}

/// Tells the pairing screen which PC it is pairing with and whether a code can be typed now.
/// Needs no cookie: an unpaired tablet asks this first.
async fn pair_status(State(state): State<LinkState>) -> Json<PairStatusResponse> {
    let pairing = state.pairing_status();
    Json(PairStatusResponse {
        pc_name: state.pc_name.to_string(),
        pairing,
    })
}

/// Middleware for paired-only routes: lets a request through only if its cookie belongs to a
/// paired device, and hands the device id to the handler.
async fn require_device(
    State(state): State<LinkState>,
    jar: CookieJar,
    mut request: Request,
    next: Next,
) -> Response {
    let device = jar
        .get(DEVICE_COOKIE)
        .and_then(|cookie| state.owner(&DeviceToken::presented(cookie.value())));
    match device {
        Some(id) => {
            request.extensions_mut().insert(id);
            next.run(request).await
        }
        None => StatusCode::UNAUTHORIZED.into_response(),
    }
}

/// Why the link server could not start or stopped.
///
/// The message says what DoreenOS was doing; the operating system's reason is the `source`,
/// which `anyhow` prints underneath as "Caused by".
#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    /// The port could not be opened, usually because another program already uses it.
    #[error("could not open {addr}")]
    Bind {
        /// The address we tried to open.
        addr: SocketAddr,
        /// What the operating system said.
        source: std::io::Error,
    },
    /// The server loop failed after it had started.
    #[error("link server stopped")]
    Serve(#[source] std::io::Error),
    /// The server certificate or its key could not be loaded into TLS.
    #[error("could not load the server certificate")]
    Tls(#[source] std::io::Error),
}

/// Builds the route table: `/health`, `/pair`, the device page files from [`web_dir`], and the
/// paired-only `/view` and `/ws`. Every route is behind the LAN guard, so only devices on your own
/// network get in.
pub fn router(state: LinkState) -> Router {
    let paired_only = Router::new()
        .route("/view", get(current_view))
        .route("/ws", get(ws_upgrade))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_device,
        ));
    Router::new()
        .route("/health", get(health))
        .route("/pair", post(pair))
        .route("/pair/status", get(pair_status))
        .merge(paired_only)
        .fallback_service(ServeDir::new(web_dir()))
        .layer(middleware::map_response(check_for_updates))
        .layer(middleware::from_fn(lan_only))
        .with_state(state)
}

/// Tells the browser to ask the PC before it reuses a kept file (unchanged files cost one short
/// "304 Not Modified"). Without this, a device can keep showing the old `index.html` after an
/// update. That page asks for style and script files that no longer exist, so it opens unstyled.
async fn check_for_updates(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

/// Answers `ok` so you can check from any browser that the PC is reachable.
async fn health() -> &'static str {
    "ok"
}

/// Returns the device's current view as JSON, the same shape the WebSocket sends.
async fn current_view(
    Extension(device): Extension<u32>,
    State(state): State<LinkState>,
) -> Json<View> {
    Json(state.views.borrow().of(device).clone())
}

/// Switches the request to a WebSocket and hands it to its own task, which pushes views.
async fn ws_upgrade(
    ws: WebSocketUpgrade,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Extension(device): Extension<u32>,
    State(state): State<LinkState>,
) -> Response {
    let revoked = state.revoked.subscribe();
    ws.on_upgrade(async move |socket| {
        let _present = state.presence.enter(device);
        crate::ws::handle_socket(socket, addr, device, state.views, revoked, state.inputs).await;
    })
}

/// Opens `addr` for the link server.
///
/// Call this before spawning [`serve`], so a busy port shows up as an error right away.
pub async fn bind(addr: SocketAddr) -> Result<TcpListener, LinkError> {
    TcpListener::bind(addr)
        .await
        .map_err(|source| LinkError::Bind { addr, source })
}

/// Serves the routes over plain HTTP on `listener` until the task is stopped.
///
/// Only for tests and development: browsers drop the `Secure` device cookie on plain HTTP,
/// so a real device needs [`serve_tls`].
pub async fn serve(listener: TcpListener, state: LinkState) -> Result<(), LinkError> {
    let app = router(state).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, app).await.map_err(LinkError::Serve)
}

/// Serves the routes over HTTPS on `listener`, using `cert`, until the task is stopped.
///
/// Each connection still carries its client address, for the LAN guard and the logs.
pub async fn serve_tls(
    listener: TcpListener,
    state: LinkState,
    cert: ServerCert,
) -> Result<(), LinkError> {
    let config = RustlsConfig::from_pem(cert.cert_pem.into_bytes(), cert.key_pem.into_bytes())
        .await
        .map_err(LinkError::Tls)?;
    // axum-server wants the standard library's listener type, so convert the tokio one back.
    let listener = listener.into_std().map_err(LinkError::Serve)?;
    let app = router(state).into_make_service_with_connect_info::<SocketAddr>();
    axum_server::from_tcp_rustls(listener, config)
        .map_err(LinkError::Serve)?
        .serve(app)
        .await
        .map_err(LinkError::Serve)
}

#[cfg(test)]
mod tests;
