use super::*;
use crate::downed::{DownedTracker, Life};
use crate::resolver::{Connection, ModeResolver, ResolverInput};
use crate::snapshot::Snapshot;
use std::time::{Duration, Instant};

/// Plays frames through the resolver at 20 per second, as the session does, and returns the
/// page shown after the last one.
fn play(
    frames: &[TelemetryStreamResponse],
    resolver: &mut ModeResolver,
    start: Instant,
) -> Context {
    let mut deaths = DownedTracker::default();
    let mut shown = resolver.current();
    for (i, frame) in frames.iter().enumerate() {
        let now = start + Duration::from_millis(50 * i as u64);
        let snapshot = Snapshot::from_frame(frame);
        let died = frame.events.as_ref().is_some_and(|e| !e.events.is_empty());
        if died {
            deaths.on_event(Life::Died, &snapshot, now);
        }
        let input = ResolverInput {
            connection: Connection::Connected,
            downed: deaths.is_downed(&snapshot, now),
            snapshot: &snapshot,
        };
        shown = resolver.update(&input, now);
    }
    shown
}

#[test]
fn each_scenario_ends_on_its_page() {
    for scenario in ALL.iter().chain(CHECKS) {
        let frames = (scenario.frames)();
        assert!(!frames.is_empty(), "{} has no frames", scenario.name);
        let shown = play(&frames, &mut ModeResolver::default(), Instant::now());
        assert_eq!(shown, scenario.page, "scenario {}", scenario.name);
    }
}

#[test]
fn played_back_to_back_each_scenario_still_reaches_its_page() {
    let mut resolver = ModeResolver::default();
    let mut start = Instant::now();
    for scenario in ALL {
        let frames = (scenario.frames)();
        let shown = play(&frames, &mut resolver, start);
        assert_eq!(
            shown, scenario.page,
            "scenario {} after the one before",
            scenario.name
        );
        start += Duration::from_millis(50 * frames.len() as u64);
    }
}

#[test]
fn the_flight_passes_through_every_flying_page() {
    let mut resolver = ModeResolver::default();
    let start = Instant::now();
    let mut seen = Vec::new();
    for (i, frame) in (find("flight").unwrap().frames)().iter().enumerate() {
        let page = play(
            std::slice::from_ref(frame),
            &mut resolver,
            start + Duration::from_millis(50 * i as u64),
        );
        if seen.last() != Some(&page) {
            seen.push(page);
        }
    }
    for page in [
        Context::Landed,
        Context::Flight,
        Context::Quantum,
        Context::Approach,
    ] {
        assert!(seen.contains(&page), "{page:?} never showed: {seen:?}");
    }
    assert!(
        !seen.contains(&Context::Mining),
        "the mining blip switched pages: {seen:?}"
    );
}

#[test]
fn the_combat_rules_scenario_opens_combat_only_for_the_gunfire() {
    let mut resolver = ModeResolver::default();
    let start = Instant::now();
    let mut seen: Vec<(Context, usize)> = Vec::new();
    for (i, frame) in (find("combat_rules").unwrap().frames)().iter().enumerate() {
        let page = play(
            std::slice::from_ref(frame),
            &mut resolver,
            start + Duration::from_millis(50 * i as u64),
        );
        if seen.last().map(|(last, _)| *last) != Some(page) {
            seen.push((page, i / 20));
        }
    }
    assert_eq!(
        seen,
        [
            (Context::Flight, 0),
            (Context::Scanning, 33),
            (Context::Combat, 38),
            (Context::Flight, 83),
        ]
    );
}

#[test]
fn names_are_unique_and_findable() {
    for scenario in ALL.iter().chain(CHECKS) {
        assert_eq!(find(scenario.name).unwrap().name, scenario.name);
    }
    assert!(find("nope").is_none());
}
