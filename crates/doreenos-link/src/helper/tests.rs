use super::*;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use std::net::{IpAddr, Ipv4Addr};
use tower::ServiceExt;

const CA: &str = "-----BEGIN CERTIFICATE-----\nTEST\n-----END CERTIFICATE-----\n";

fn app() -> Router {
    helper_router(CA, "192.168.1.42:7322".parse().unwrap())
}

/// Sends a request from `from` and returns the response with its body as text.
async fn send(
    method: &str,
    path: &str,
    from: IpAddr,
) -> (StatusCode, axum::http::HeaderMap, String) {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .body(Body::empty())
        .unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::new(from, 50_000)));
    let response = app().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
}

fn tablet() -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20))
}

#[tokio::test]
async fn ca_crt_downloads_the_certificate() {
    let (status, headers, body) = send("GET", "/ca.crt", tablet()).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, CA);
    assert_eq!(headers[header::CONTENT_TYPE], "application/x-x509-ca-cert");
    assert!(
        headers[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .contains("doreenos-ca.crt")
    );
}

#[tokio::test]
async fn guide_links_the_certificate_and_the_app() {
    let (status, headers, body) = send("GET", "/", tablet()).await;

    assert_eq!(status, StatusCode::OK);
    assert!(
        headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    assert!(body.contains(r#"href="/ca.crt""#), "{body}");
    assert!(
        body.contains(r#"href="https://192.168.1.42:7322/""#),
        "{body}"
    );
    assert!(!body.contains("{HTTPS}"), "placeholder left in the page");
}

#[tokio::test]
async fn other_paths_redirect_to_https_keeping_path_and_query() {
    let (status, headers, _) = send("GET", "/view?x=1", tablet()).await;

    assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(
        headers[header::LOCATION],
        "https://192.168.1.42:7322/view?x=1"
    );
}

#[tokio::test]
async fn a_post_redirects_too() {
    let (status, headers, _) = send("POST", "/pair", tablet()).await;

    assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(headers[header::LOCATION], "https://192.168.1.42:7322/pair");
}

#[tokio::test]
async fn public_addresses_get_403() {
    let public = IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8));

    for path in ["/", "/ca.crt", "/view"] {
        let (status, _, _) = send("GET", path, public).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
    }
}
