use crate::lan_guard::lan_only;
use crate::server::LinkError;
use axum::extract::State;
use axum::http::{Uri, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Router, middleware};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;

/// What the helper's handlers need: the CA to hand out and where the real app lives.
#[derive(Clone)]
struct HelperState {
    /// The CA certificate as PEM text.
    ca_pem: Arc<str>,
    /// The app's address, such as `https://192.168.1.42:7322`.
    https_base: Arc<str>,
}

/// The install guide. `{HTTPS}` is replaced with the app's address.
const GUIDE: &str = include_str!("helper/guide.html");

/// Builds the plain-HTTP helper routes:
/// - `/` is the install guide,
/// - `/ca.crt` downloads the CA certificate,
/// - anything else redirects to the same path on the HTTPS app at `link`.
///
/// Like the app, it only answers devices on your own network.
pub fn helper_router(ca_pem: &str, link: SocketAddr) -> Router {
    let state = HelperState {
        ca_pem: ca_pem.into(),
        https_base: format!("https://{link}").into(),
    };
    Router::new()
        .route("/", get(guide))
        .route("/ca.crt", get(ca_cert))
        .fallback(to_https)
        .layer(middleware::from_fn(lan_only))
        .with_state(state)
}

/// Serves the helper routes on `listener` until the task is stopped.
pub async fn serve_helper(
    listener: TcpListener,
    ca_pem: String,
    link: SocketAddr,
) -> Result<(), LinkError> {
    let app = helper_router(&ca_pem, link).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, app).await.map_err(LinkError::Serve)
}

/// The guide page, with links to the certificate and to the app.
async fn guide(State(state): State<HelperState>) -> Html<String> {
    Html(GUIDE.replace("{HTTPS}", &state.https_base))
}

/// The CA certificate as a download. Android's certificate installer reads this PEM file.
async fn ca_cert(State(state): State<HelperState>) -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/x-x509-ca-cert"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"doreenos-ca.crt\"",
            ),
        ],
        state.ca_pem.to_string(),
    )
        .into_response()
}

/// Sends any other path to the HTTPS app, keeping the path and query.
async fn to_https(State(state): State<HelperState>, uri: Uri) -> Redirect {
    let path = uri.path_and_query().map_or("/", |p| p.as_str());
    // 307 keeps the method, so a stray POST stays a POST.
    Redirect::temporary(&format!("{}{path}", state.https_base))
}

#[cfg(test)]
mod tests;
