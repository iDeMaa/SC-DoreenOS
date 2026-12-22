use super::*;

#[test]
fn a_device_is_present_until_its_last_link_ends() {
    let presence = Presence::default();
    assert!(!presence.has(1));

    let first = presence.enter(1);
    let second = presence.enter(1);
    drop(first);
    assert!(presence.has(1), "the second link is still open");

    drop(second);
    assert!(!presence.has(1));
}

#[test]
fn devices_are_counted_apart() {
    let presence = Presence::default();
    let _one = presence.enter(1);
    let two = presence.enter(2);

    drop(two);

    assert!(presence.has(1));
    assert!(!presence.has(2));
}
