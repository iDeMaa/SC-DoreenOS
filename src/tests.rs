use super::*;
use doreenos_link::server::LinkError;
use std::io::Write;
use std::sync::Mutex;

/// Collects everything tracing writes, so a test can read the log.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Runs `body` with a subscriber that writes into the returned buffer.
async fn log_of<F: Future<Output = ()>>(body: F) -> String {
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    body.await;
    String::from_utf8(captured.0.lock().unwrap().clone()).unwrap()
}

#[tokio::test]
async fn a_failing_server_logs_its_whole_error_chain() {
    let log = log_of(log_if_it_fails("link server", async {
        Err::<(), _>(LinkError::Tls(std::io::Error::other("bad key")))
    }))
    .await;

    assert!(log.contains("ERROR"), "{log}");
    assert!(
        log.contains("link server stopped: could not load the server certificate: bad key"),
        "{log}"
    );
}

#[tokio::test]
async fn a_server_that_ends_cleanly_logs_nothing() {
    let log = log_of(log_if_it_fails("setup helper", async {
        Ok::<(), std::io::Error>(())
    }))
    .await;

    assert_eq!(log, "");
}

#[tokio::test]
async fn the_logbook_answers_one_ask_after_another() {
    use doreenos_core::logbook::{LogbookAsk, LogbookReply};
    let dir = tempfile::tempdir().unwrap();
    let (asks, asks_rx) = mpsc::channel(4);
    let store = doreenos_session::JournalStore::in_dir(dir.path(), 0);
    tokio::spawn(answer_logbook(asks_rx, store));
    for _ in 0..2 {
        let (ask, answer) = LogbookRequest::for_test(1, LogbookAsk::Sessions { before: None });
        asks.send(ask).await.unwrap();
        let reply = answer.await.unwrap();
        assert!(matches!(reply, LogbookReply::Sessions { total: 0, .. }));
    }
}
