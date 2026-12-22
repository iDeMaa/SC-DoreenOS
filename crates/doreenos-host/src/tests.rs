use super::*;
use std::time::Duration;

#[test]
fn seconds_since_1970_counts_whole_seconds() {
    let time = UNIX_EPOCH + Duration::from_millis(1_797_800_000_999);

    assert_eq!(seconds_since_1970(time), 1_797_800_000);
}

#[test]
fn the_start_of_1970_is_zero() {
    assert_eq!(seconds_since_1970(UNIX_EPOCH), 0);
}

#[test]
fn a_time_before_1970_becomes_zero() {
    let time = UNIX_EPOCH - Duration::from_secs(60);

    assert_eq!(seconds_since_1970(time), 0);
}

#[test]
fn qr_link_puts_the_code_after_the_hash() {
    assert_eq!(
        qr_link("https://192.168.1.20:7322", "042133"),
        "https://192.168.1.20:7322/#pair=042133"
    );
}

#[test]
fn qr_link_keeps_leading_zeros_and_fits_a_small_qr_code() {
    let link = qr_link("https://192.168.100.200:7322", "000001");

    assert!(link.ends_with("#pair=000001"), "{link}");
    // Short enough for a low-density QR code that any phone camera reads quickly.
    assert!(link.len() < 50, "{} characters: {link}", link.len());
}
