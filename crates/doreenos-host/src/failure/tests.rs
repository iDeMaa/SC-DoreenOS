use super::*;
use anyhow::Context;

#[tokio::test]
async fn a_busy_port_is_named_in_plain_words() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = taken.local_addr().unwrap();
    let error = doreenos_link::server::bind(addr).await.unwrap_err();

    let text = why(&error.into());

    let port = format!("port {}.", addr.port());
    assert!(
        text.contains("Another program") && text.contains(&port),
        "{text}"
    );
}

#[test]
fn anything_else_is_told_with_its_cause() {
    let cause: anyhow::Result<()> = Err(anyhow::anyhow!("line 3 is wrong"));
    let error = cause.context("settings.toml has a mistake").unwrap_err();

    assert_eq!(why(&error), "settings.toml has a mistake: line 3 is wrong");
}
