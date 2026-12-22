//! HTTPS tests: a real TLS server on a random local port, and a client that trusts only
//! the DoreenOS CA, like a tablet after the one-time install.

use std::net::SocketAddr;
use std::sync::Arc;

use doreenos_core::context::Context;
use doreenos_core::protocol::{View, Views};
use doreenos_core::resolver::Connection;
use doreenos_link::server::{LinkState, bind, serve_tls};
use doreenos_link::store::MemoryStore;
use doreenos_link::tls::LocalCa;
use futures_util::StreamExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::pki_types::pem::PemObject;
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName};
use tokio_rustls::rustls::{ClientConfig, RootCertStore};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::COOKIE;

/// A running HTTPS link with a fresh CA.
struct Link {
    addr: SocketAddr,
    state: LinkState,
    ca_pem: String,
    _tx: watch::Sender<Views>,
    _dir: tempfile::TempDir,
}

async fn start_https() -> Link {
    let dir = tempfile::tempdir().unwrap();
    let ca = LocalCa::load_or_create(&MemoryStore::default(), dir.path()).unwrap();
    let listener = bind("127.0.0.1:0".parse().unwrap()).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let cert = ca.server_cert(addr.ip()).unwrap();
    let (tx, rx) = watch::channel(Views::from(View {
        rev: 3,
        page: Context::Landed,
        pinned: false,
        game: Connection::Connected,
        ..View::default()
    }));
    let state = LinkState::new(rx, Arc::new(MemoryStore::default())).unwrap();
    tokio::spawn(serve_tls(listener, state.clone(), cert));
    Link {
        addr,
        state,
        ca_pem: ca.cert_pem().to_owned(),
        _tx: tx,
        _dir: dir,
    }
}

/// Opens a TLS connection that trusts only `ca_pem`, checking the certificate names `addr`'s IP.
async fn tls_connect(addr: SocketAddr, ca_pem: &str) -> std::io::Result<TlsStream<TcpStream>> {
    let mut roots = RootCertStore::empty();
    roots
        .add(CertificateDer::from_pem_slice(ca_pem.as_bytes()).unwrap())
        .unwrap();
    // The same crypto backend the server uses (aws-lc-rs, rustls' default).
    let provider = Arc::new(tokio_rustls::rustls::crypto::aws_lc_rs::default_provider());
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    // Like a browser opening a WebSocket: HTTP/1.1 only.
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    let connector = TlsConnector::from(Arc::new(config));
    let tcp = TcpStream::connect(addr).await?;
    connector
        .connect(ServerName::IpAddress(addr.ip().into()), tcp)
        .await
}

/// Sends one HTTP/1.1 request over TLS and returns the whole response as text.
async fn request(link: &Link, head: &str, body: &str) -> String {
    let mut stream = tls_connect(link.addr, &link.ca_pem).await.unwrap();
    let text = format!(
        "{head}\r\nHost: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        link.addr,
        body.len()
    );
    stream.write_all(text.as_bytes()).await.unwrap();
    let mut response = String::new();
    // A server may close TLS without a goodbye message; what was read is still complete.
    let _ = stream.read_to_string(&mut response).await;
    response
}

#[tokio::test]
async fn health_works_over_https() {
    let link = start_https().await;

    let response = request(&link, "GET /health HTTP/1.1", "").await;

    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.ends_with("ok"), "{response}");
}

#[tokio::test]
async fn a_client_that_does_not_trust_our_ca_is_refused() {
    let link = start_https().await;
    let stranger =
        LocalCa::load_or_create(&MemoryStore::default(), tempfile::tempdir().unwrap().path())
            .unwrap();

    let result = tls_connect(link.addr, stranger.cert_pem()).await;

    assert!(result.is_err(), "the handshake must fail");
}

#[tokio::test]
async fn pairing_over_https_sets_a_secure_cookie_and_opens_the_websocket() {
    let link = start_https().await;
    let code = link.state.start_pairing();

    // Pair, as the tablet's pairing screen will.
    let body = format!(r#"{{"code":"{}","name":"tablet"}}"#, code.as_str());
    let response = request(
        &link,
        "POST /pair HTTP/1.1\r\nContent-Type: application/json",
        &body,
    )
    .await;
    assert!(response.starts_with("HTTP/1.1 204"), "{response}");
    let set_cookie = response
        .lines()
        .find_map(|line| line.strip_prefix("set-cookie: "))
        .expect("a cookie");
    assert!(set_cookie.contains("Secure"), "{set_cookie}");
    let cookie = set_cookie.split(';').next().unwrap();

    // Then open wss:// with that cookie and get a view.
    let stream = tls_connect(link.addr, &link.ca_pem).await.unwrap();
    let mut ws_request = format!("wss://{}/ws", link.addr)
        .into_client_request()
        .unwrap();
    ws_request
        .headers_mut()
        .insert(COOKIE, HeaderValue::from_str(cookie).unwrap());
    let (mut socket, _) = tokio_tungstenite::client_async(ws_request, stream)
        .await
        .unwrap();

    let mut texts = Vec::new();
    while texts.len() < 2 {
        if let Some(Ok(Message::Text(text))) = socket.next().await {
            texts.push(serde_json::from_str::<serde_json::Value>(&text).unwrap());
        }
    }
    assert_eq!(texts[0]["type"], "hello");
    assert_eq!(texts[1]["type"], "view");
    assert_eq!(texts[1]["page"], "landed");
}
