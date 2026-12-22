use super::*;

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

#[test]
fn lan_and_local_addresses_are_allowed() {
    for text in [
        "127.0.0.1",
        "10.0.0.5",
        "172.16.0.1",
        "172.31.255.254",
        "192.168.1.20",
        "169.254.10.10",
        "::1",
        "fe80::1",
        "fd12:3456:789a::1",
        "::ffff:192.168.1.20",
    ] {
        assert!(is_lan(ip(text)), "{text} should be allowed");
    }
}

#[test]
fn public_addresses_are_refused() {
    for text in [
        "8.8.8.8",
        "1.1.1.1",
        "172.32.0.1",
        "100.64.0.1",
        "2001:4860:4860::8888",
        "::ffff:8.8.8.8",
    ] {
        assert!(!is_lan(ip(text)), "{text} should be refused");
    }
}
