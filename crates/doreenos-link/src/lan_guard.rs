use axum::extract::{ConnectInfo, Request};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use std::net::{IpAddr, SocketAddr};
use tracing::warn;

/// True for addresses that can only come from this PC or your own home network:
/// loopback, private ranges (10/8, 172.16/12, 192.168/16), link-local, and their IPv6 versions.
pub(crate) fn is_lan(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            // An IPv4 address written as IPv6 (::ffff:192.168.1.20): check it as IPv4.
            Some(v4) => is_lan(IpAddr::V4(v4)),
            None => v6.is_loopback() || v6.is_unicast_link_local() || v6.is_unique_local(),
        },
    }
}

/// Middleware in front of every route: lets LAN clients through and answers 403 to anyone else.
pub(crate) async fn lan_only(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    if is_lan(addr.ip()) {
        next.run(request).await
    } else {
        warn!(%addr, "refused: not on the local network");
        StatusCode::FORBIDDEN.into_response()
    }
}

#[cfg(test)]
mod tests;
