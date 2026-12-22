//! DoreenOS in a terminal: starts everything, prints a pairing code and logs page changes.
//! The tray app (`doreenos-host`) is the everyday way to run it; this stays for development.

use std::time::Instant;

use doreenos::{Game, HostRequest, start};
use tracing::{debug, info};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Logs go to the terminal. Set RUST_LOG=debug for more detail, RUST_LOG=warn for less.
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let mut running = start(Game::from_args()).await?;

    // The code goes to the terminal only, never to the logs.
    let code = running.state.start_pairing();
    println!("Pairing code: {} (valid 5 min)", code.as_str());

    // Log each change of the automatic page until Ctrl+C, or until the session ends. Values change up to
    // 20 times a second, so those go to the debug level only.
    let started = Instant::now();
    let mut last = None;
    let mut requests = running
        .host_requests
        .take()
        .expect("a fresh start has its requests");
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            Some(request) = requests.recv() => match request {
                // A cleared log or new log days from a device's Settings page: start again.
                HostRequest::Restart => {
                    drop(running);
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    running = start(Game::from_args()).await?;
                    requests = running.host_requests.take().expect("a fresh start has its requests");
                    info!("restarted");
                }
            },
            changed = running.views.changed() => {
                if changed.is_err() {
                    break; // the session ended and dropped its sender
                }
                let view = running.views.borrow_and_update().auto.clone();
                let at = format_args!("{:.1} s", started.elapsed().as_secs_f32());
                if last != Some((view.page, view.pinned, view.game)) {
                    last = Some((view.page, view.pinned, view.game));
                    info!(%at, rev = view.rev, page = ?view.page, "page changed");
                } else {
                    debug!(%at, rev = view.rev, "values changed");
                }
            }
        }
    }

    // Dropping `running` stops every task.
    Ok(())
}
