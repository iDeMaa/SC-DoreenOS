use super::*;
use crate::frames::FrameBuilder;

fn in_ship(name: &str) -> Snapshot {
    Snapshot::from_frame(&FrameBuilder::in_ship(name, "Drake").build())
}

#[test]
fn a_revive_event_ends_downed() {
    let t0 = Instant::now();
    let mut tracker = DownedTracker::default();
    tracker.on_event(Life::Died, &in_ship("Buccaneer"), t0);
    assert!(tracker.is_downed(&in_ship("Buccaneer"), t0));
    tracker.on_event(Life::Revived, &in_ship("Buccaneer"), t0);
    assert!(!tracker.is_downed(&in_ship("Buccaneer"), t0));
}

#[test]
fn a_respawn_without_an_event_ends_downed_after_settling() {
    let t0 = Instant::now();
    let mut tracker = DownedTracker::default();
    tracker.on_event(Life::Died, &in_ship("Buccaneer"), t0);

    // Same place: still downed, however long it takes.
    assert!(tracker.is_downed(&in_ship("Buccaneer"), t0 + Duration::from_secs(60)));
    // A change while dying doesn't count.
    let on_foot = Snapshot::from_frame(&FrameBuilder::on_foot().build());
    assert!(tracker.is_downed(&on_foot, t0 + Duration::from_secs(1)));
    // Somewhere new after the settle time: alive again.
    assert!(!tracker.is_downed(&in_ship("Arrow"), t0 + SETTLE));
    assert!(!tracker.is_downed(&in_ship("Buccaneer"), t0 + SETTLE * 2));
}

#[test]
fn never_downed_without_a_death() {
    let mut tracker = DownedTracker::default();
    assert!(!tracker.is_downed(&in_ship("Arrow"), Instant::now()));
}
