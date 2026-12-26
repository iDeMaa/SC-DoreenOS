//! Finds DoreenOS on this PC. The panel is one more device to it: it shows the page every device
//! gets, and its presses go through the same action gate.

use anyhow::Context as _;
use doreenos_link::network;
use doreenos_link::settings::{self, Settings};
use doreenos_link::tls::CA_FILE;
use std::net::SocketAddr;
use std::sync::{Arc, mpsc};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::crypto::aws_lc_rs;
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, pem::PemObject};
use tokio_rustls::rustls::{ClientConfig, RootCertStore};

/// The cookie every device shows its token in.
const COOKIE: &str = "dos_device";
/// How often to look whether DoreenOS is there, and how long it may take to answer.
const EVERY: Duration = Duration::from_secs(5);
const PATIENCE: Duration = Duration::from_secs(5);

/// A DoreenOS that proved who it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub addr: SocketAddr,
    /// The certificate it showed. The browser takes this one and no other.
    pub certificate: Vec<u8>,
    /// Whether it takes the panel's token.
    pub let_in: bool,
}

/// The browser's form of a certificate, as in [`Found`].
#[cfg(windows)]
pub fn certificate_from(pem: &str) -> Option<Vec<u8>> {
    let certificate = CertificateDer::from_pem_slice(pem.as_bytes()).ok()?;
    Some(certificate.to_vec())
}

/// Looks for DoreenOS in its own thread, for as long as someone listens. Tells about it when it
/// appears, and again when it was gone or changed: then the page has to be opened again.
pub fn watch(token: String) -> anyhow::Result<mpsc::Receiver<Result<Found, String>>> {
    let runtime = runtime()?;
    let (tell, news) = mpsc::channel();
    std::thread::spawn(move || {
        let mut told = None;
        loop {
            let found = runtime.block_on(async { Server::find()?.meet(&token).await });
            let found = found.map_err(|error| format!("{error:#}"));
            if told.as_ref() != Some(&found) {
                if tell.send(found.clone()).is_err() {
                    return; // the panel is gone
                }
                told = Some(found);
            }
            std::thread::sleep(EVERY);
        }
    });
    Ok(news)
}

/// Where DoreenOS listens, and the certificate that proves it is DoreenOS.
#[derive(Debug, Clone)]
struct Server {
    addr: SocketAddr,
    ca_pem: String,
}

impl Server {
    /// Reads both from DoreenOS's settings folder. Looks each time, because the router may give
    /// this PC another address.
    fn find() -> anyhow::Result<Server> {
        let dir = settings::default_dir().context("APPDATA is not set")?;
        let mut settings = Settings::load_or_create(&dir)?;
        let ip = settings.use_current_address(&network::addresses()).ip;
        let ca_pem = std::fs::read_to_string(dir.join(CA_FILE))
            .context("start DoreenOS once first: it has no certificate yet")?;
        Ok(Server {
            addr: SocketAddr::new(ip, settings.https_port),
            ca_pem,
        })
    }

    async fn open(&self) -> anyhow::Result<TlsStream<TcpStream>> {
        let mut roots = RootCertStore::empty();
        // Only DoreenOS's own certificate counts, not the ones Windows trusts.
        roots.add(CertificateDer::from_pem_slice(self.ca_pem.as_bytes())?)?;
        let provider = Arc::new(aws_lc_rs::default_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let stream = TcpStream::connect(self.addr)
            .await
            .with_context(|| format!("DoreenOS doesn't answer at {}: is it running?", self.addr))?;
        stream.set_nodelay(true)?;
        let name = ServerName::from(self.addr.ip());
        Ok(TlsConnector::from(Arc::new(config))
            .connect(name, stream)
            .await?)
    }

    /// Makes sure DoreenOS is there and is DoreenOS, and asks whether this token counts.
    async fn meet(&self, token: &str) -> anyhow::Result<Found> {
        timeout(PATIENCE, self.ask(token)).await?
    }

    async fn ask(&self, token: &str) -> anyhow::Result<Found> {
        let mut stream = self.open().await?;
        let request = format!(
            "GET /view HTTP/1.1\r\nHost: {}\r\nCookie: {COOKIE}={token}\r\nConnection: close\r\n\r\n",
            self.addr
        );
        stream.write_all(request.as_bytes()).await?;
        // Only the first line counts: "HTTP/1.1 200 OK", or 401 for an unknown token.
        let mut start = [0; 12];
        stream.read_exact(&mut start).await?;
        let shown = stream.get_ref().1.peer_certificates();
        let own = shown.and_then(|all| all.first());
        Ok(Found {
            addr: self.addr,
            certificate: own.context("DoreenOS showed no certificate")?.to_vec(),
            let_in: start.ends_with(b" 200"),
        })
    }
}

fn runtime() -> anyhow::Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use doreenos::{Game, Running, start_in};
    use doreenos_link::pairing::DeviceToken;
    use doreenos_link::store::MemoryStore;

    /// DoreenOS with its fake game on one scene, on ports nobody uses.
    async fn doreenos(dir: &std::path::Path) -> (Running, Server) {
        let settings = Settings {
            link_ip: Some([127, 0, 0, 1].into()),
            https_port: 0,
            http_port: 0,
            ..Settings::default()
        };
        settings.save(dir).unwrap();
        let game = Game::Scenario("flight".to_owned());
        let running = start_in(game, dir, Arc::new(MemoryStore::default()))
            .await
            .unwrap();
        let addr = running.app_url.strip_prefix("https://").unwrap();
        let ca_pem = std::fs::read_to_string(dir.join(CA_FILE)).unwrap();
        let addr = addr.parse().unwrap();
        (running, Server { addr, ca_pem })
    }

    const TOKEN: &str = "nobody";

    #[tokio::test(flavor = "multi_thread")]
    async fn it_knows_whether_it_is_let_in() {
        let dir = tempfile::tempdir().unwrap();
        let (running, server) = doreenos(dir.path()).await;
        let token = DeviceToken::random();
        assert!(!server.meet(token.as_str()).await.unwrap().let_in);

        running.state.let_panel_in(Some(&token));
        assert!(server.meet(token.as_str()).await.unwrap().let_in);
        assert!(!server.meet(TOKEN).await.unwrap().let_in);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn only_the_real_doreenos_is_found() {
        let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (_running, server) = doreenos(dir.path()).await;
        let (_impostor, impostor) = doreenos(other.path()).await;
        let found = server.meet(TOKEN).await.unwrap();
        assert_eq!(found.addr, server.addr);
        assert_eq!(
            server.meet(TOKEN).await.unwrap(),
            found,
            "the same each time"
        );
        // Something else at the same address, with a certificate of its own.
        let fooled = Server {
            addr: impostor.addr,
            ca_pem: server.ca_pem,
        };
        assert!(fooled.meet(TOKEN).await.is_err());
        assert_ne!(
            impostor.meet(TOKEN).await.unwrap().certificate,
            found.certificate
        );
    }
}
