use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// The parts of a real GitHub answer that matter, between others that don't.
const ANSWER: &str = r###"{
  "html_url": "https://github.com/someone/else/releases/tag/v0.3.1",
  "tag_name": "v0.3.1",
  "draft": false,
  "published_at": "2027-01-04T18:30:00Z",
  "body": "## What's new\r\n\r\nA short intro.\r\n\r\n- **Logbook** loads faster\r\n* Fixed `quantum` time\r\n"
}"###;

fn release(version: &str) -> Release {
    Release {
        version: version.parse().unwrap(),
        date: "2027-01-04T18:30:00Z".to_owned(),
        news: Vec::new(),
    }
}

fn installed() -> Version {
    "0.3.0".parse().unwrap()
}

/// Answers one request with `status` and `body`. Gives the address and, later, the request.
async fn serve_once(
    status: &'static str,
    body: &'static str,
) -> (String, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/latest", listener.local_addr().unwrap());
    let request = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            request.push(socket.read_u8().await.unwrap());
        }
        let answer = format!(
            "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        socket.write_all(answer.as_bytes()).await.unwrap();
        String::from_utf8(request).unwrap()
    });
    (url, request)
}

// ---- What counts as an update ----

#[test]
fn a_newer_version_notifies_once() {
    let dir = tempfile::tempdir().unwrap();
    let updates = Updates::load(dir.path());

    assert!(updates.take_in(release("0.3.1"), &installed()));
    assert!(!updates.take_in(release("0.3.1"), &installed()));
    assert_eq!(updates.found(), Some(release("0.3.1")));
}

#[test]
fn a_restart_does_not_notify_again() {
    let dir = tempfile::tempdir().unwrap();
    Updates::load(dir.path()).take_in(release("0.3.1"), &installed());

    let updates = Updates::load(dir.path());

    assert!(!updates.take_in(release("0.3.1"), &installed()));
    // The tray panel still shows it.
    assert_eq!(updates.found(), Some(release("0.3.1")));
}

#[test]
fn the_next_version_notifies_again() {
    let dir = tempfile::tempdir().unwrap();
    let updates = Updates::load(dir.path());
    updates.take_in(release("0.3.1"), &installed());

    assert!(updates.take_in(release("0.3.10"), &installed()));
}

#[test]
fn the_same_or_an_older_version_shows_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let updates = Updates::load(dir.path());

    for version in ["0.3.0", "0.2.9"] {
        assert!(
            !updates.take_in(release(version), &installed()),
            "{version}"
        );
        assert_eq!(updates.found(), None, "{version}");
    }
}

#[test]
fn a_version_taken_back_is_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let updates = Updates::load(dir.path());
    updates.take_in(release("0.3.1"), &installed());

    updates.take_in(release("0.3.0"), &installed());

    assert_eq!(updates.found(), None);
}

// ---- The switch ----

#[test]
fn checking_is_on_until_you_turn_it_off() {
    let dir = tempfile::tempdir().unwrap();
    let updates = Updates::load(dir.path());
    assert!(updates.enabled());
    updates.take_in(release("0.3.1"), &installed());

    updates.set_enabled(false);

    assert_eq!(updates.found(), None);
    let again = Updates::load(dir.path());
    assert!(!again.enabled());
    // Turning it off keeps what was already notified.
    assert!(!again.take_in(release("0.3.1"), &installed()));
}

#[test]
fn a_broken_saved_file_gives_the_defaults() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE_NAME), "check = maybe").unwrap();

    assert!(Updates::load(dir.path()).enabled());
}

#[test]
fn devices_hear_about_a_newer_version_only_while_checking() {
    let dir = tempfile::tempdir().unwrap();
    let updates = Updates::load(dir.path());
    assert_eq!(updates.state(), UpdateCheck::On);

    updates.take_in(release("0.3.1"), &installed());
    let version = "0.3.1".to_owned();
    assert_eq!(updates.state(), UpdateCheck::Available { version });

    updates.set_enabled(false);
    assert_eq!(updates.state(), UpdateCheck::Off);
}

#[test]
fn the_last_check_is_known_once_there_was_one() {
    let dir = tempfile::tempdir().unwrap();
    let updates = Updates::load(dir.path());
    assert_eq!(updates.last_check(), None);

    updates.checked(false);
    assert!(!updates.last_check().unwrap().worked);

    updates.checked(true);
    assert!(updates.last_check().unwrap().worked);
}

// ---- The download ----

#[test]
fn it_asks_the_public_repository() {
    assert_eq!(
        newest_release_url(),
        "https://api.github.com/repos/iDeMaa/SC-DoreenOS/releases/latest"
    );
    assert_eq!(
        release_page(),
        "https://github.com/iDeMaa/SC-DoreenOS/releases/latest"
    );
}

#[tokio::test]
async fn a_release_is_read_and_the_request_says_nothing_about_this_pc() {
    let (url, request) = serve_once("200 OK", ANSWER).await;

    let release = fetch(&url).await.unwrap();

    assert_eq!(release.version, "0.3.1".parse().unwrap());
    assert_eq!(release.date, "2027-01-04T18:30:00Z");
    assert_eq!(release.news, ["Logbook loads faster", "Fixed quantum time"]);
    let request = request.await.unwrap().to_lowercase();
    let mut headers: Vec<&str> = request
        .lines()
        .skip(1)
        .filter(|line| !line.is_empty() && !line.starts_with("host:"))
        .collect();
    headers.sort_unstable();
    assert_eq!(headers, ["accept: */*", "user-agent: doreenos"]);
}

#[tokio::test]
async fn a_release_without_notes_has_no_news() {
    let answer = r#"{"tag_name": "0.3.1", "published_at": "2027-01-04T18:30:00Z", "body": null}"#;
    let (url, _request) = serve_once("200 OK", answer).await;

    assert!(fetch(&url).await.unwrap().news.is_empty());
}

#[tokio::test]
async fn no_release_or_a_strange_tag_is_an_error() {
    let (missing, _request) = serve_once("404 Not Found", ANSWER).await;
    assert!(fetch(&missing).await.is_err());

    let answer = r#"{"tag_name": "nightly", "published_at": "2027-01-04T18:30:00Z", "body": ""}"#;
    let (strange, _request) = serve_once("200 OK", answer).await;
    assert!(fetch(&strange).await.is_err());
}

#[tokio::test]
async fn being_offline_is_an_error_not_a_panic() {
    // A port that was just closed: nobody answers there.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    drop(listener);

    assert!(fetch(&url).await.is_err());
}
