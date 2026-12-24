use super::*;

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

/// An adapter with a router, such as Ethernet or Wi-Fi.
fn lan(text: &str) -> Address {
    Address {
        ip: ip(text),
        gateway: true,
        tunnel: false,
        metric: 25,
    }
}

/// A virtual adapter: Hyper-V, WSL, VirtualBox.
fn virtual_adapter(text: &str) -> Address {
    Address {
        gateway: false,
        ..lan(text)
    }
}

fn vpn(text: &str) -> Address {
    Address {
        tunnel: true,
        metric: 1,
        ..lan(text)
    }
}

fn sure(text: &str) -> Pick {
    Pick {
        ip: ip(text),
        sure: true,
    }
}

fn unsure(text: &str) -> Pick {
    Pick {
        ip: ip(text),
        sure: false,
    }
}

// ---- Picking ----

#[test]
fn a_first_start_takes_the_home_network() {
    let found = [
        lan("127.0.0.1"),
        virtual_adapter("172.29.64.1"),
        lan("192.168.0.212"),
    ];

    assert_eq!(pick(None, &found), sure("192.168.0.212"));
}

#[test]
fn the_saved_address_stays_while_the_pc_has_it() {
    let found = [lan("192.168.1.42"), virtual_adapter("172.29.64.1")];

    // Also one that would never be picked: someone chose it on purpose.
    assert_eq!(pick(Some(ip("172.29.64.1")), &found), sure("172.29.64.1"));
    assert_eq!(pick(Some(ip("127.0.0.1")), &[]), sure("127.0.0.1"));
}

#[test]
fn a_saved_address_the_pc_lost_is_replaced() {
    let found = [virtual_adapter("172.29.64.1"), lan("192.168.0.212")];

    assert_eq!(
        pick(Some(ip("192.168.0.214")), &found),
        sure("192.168.0.212")
    );
}

#[test]
fn an_adapter_with_a_router_beats_virtual_ones_in_a_better_range() {
    let found = [virtual_adapter("192.168.56.1"), lan("10.0.0.7")];

    assert_eq!(pick(None, &found), sure("10.0.0.7"));
}

#[test]
fn a_vpn_never_beats_the_home_network() {
    let found = [vpn("10.5.0.2"), lan("172.16.0.5")];

    assert_eq!(pick(None, &found), sure("172.16.0.5"));
}

#[test]
fn the_range_decides_before_what_windows_prefers() {
    let slow = Address {
        metric: 50,
        ..lan("192.168.1.42")
    };

    assert_eq!(pick(None, &[lan("10.0.0.7"), slow]).ip, slow.ip);
    assert_eq!(
        pick(None, &[slow, lan("192.168.1.43")]).ip,
        ip("192.168.1.43")
    );
}

#[test]
fn before_the_network_is_up_nothing_is_sure() {
    assert_eq!(pick(None, &[]), unsure("127.0.0.1"));
    let early = [virtual_adapter("172.29.64.1"), vpn("10.5.0.2")];
    assert_eq!(pick(None, &early), unsure("172.29.64.1"));
    assert_eq!(pick(None, &[vpn("10.5.0.2")]), unsure("10.5.0.2"));
}

#[test]
fn public_link_local_and_ipv6_addresses_are_skipped() {
    let found = ["8.8.8.8", "169.254.3.4", "fe80::1", "fd00::1"].map(lan);

    assert_eq!(pick(None, &found), unsure("127.0.0.1"));
}

// ---- While DoreenOS runs ----

#[test]
fn it_moves_when_the_router_gave_a_new_address() {
    let old = ip("192.168.0.214");

    assert_eq!(
        moved(old, Some(old), &[lan("192.168.0.212")]),
        Some(ip("192.168.0.212"))
    );
}

#[test]
fn it_moves_to_the_saved_address_once_the_network_is_up() {
    let saved = Some(ip("192.168.0.214"));
    let found = [virtual_adapter("172.29.64.1"), lan("192.168.0.214")];

    assert_eq!(moved(ip("127.0.0.1"), saved, &found), saved);
    assert_eq!(moved(ip("172.29.64.1"), saved, &found), saved);
}

#[test]
fn it_stays_while_the_network_is_away_or_unchanged() {
    let used = ip("192.168.0.212");
    let early = [virtual_adapter("172.29.64.1"), vpn("10.5.0.2")];

    assert_eq!(moved(used, Some(used), &[]), None);
    assert_eq!(moved(used, Some(used), &early), None);
    assert_eq!(moved(used, Some(used), &[lan("192.168.0.212")]), None);
}

// ---- This PC ----

#[test]
fn this_pc_has_its_loopback_address() {
    let found = addresses();

    assert!(
        found.iter().any(|address| address.ip == ip("127.0.0.1")),
        "{found:?}"
    );
}

#[test]
fn the_picked_address_can_be_listened_on() {
    let pick = pick(None, &addresses());

    std::net::TcpListener::bind((pick.ip, 0)).unwrap();
}
