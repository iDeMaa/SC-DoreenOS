use super::*;
use crate::derive::Deriver;
use crate::frames::{AnnunciatorState, FrameBuilder};
use crate::scenarios;
use crate::snapshot::Snapshot;

/// Plays frames at 20 per second, as the session does.
struct Player {
    start: Instant,
    frames: u32,
    resolver: ModeResolver,
    deriver: Deriver,
    tracker: TakeoverTracker,
    connection: Connection,
    downed: bool,
}

impl Player {
    fn new() -> Player {
        Player {
            start: Instant::now(),
            frames: 0,
            resolver: ModeResolver::default(),
            deriver: Deriver::default(),
            tracker: TakeoverTracker::default(),
            connection: Connection::Connected,
            downed: false,
        }
    }

    fn feed(&mut self, frame: &Frame) -> Takeover {
        let ms = self.frames * 50;
        self.frames += 1;
        let (now, wall) = (
            self.start + Duration::from_millis(ms.into()),
            1_000_000 + i64::from(ms),
        );
        let snapshot = Snapshot::from_frame(frame);
        let input = ResolverInput {
            connection: self.connection,
            downed: self.downed,
            snapshot: &snapshot,
        };
        self.resolver.update(&input, now);
        self.deriver.update(Some(frame), &snapshot, now, wall);
        self.tracker.update(
            &input,
            Some(frame),
            &self.resolver,
            &self.deriver.values(),
            now,
            wall,
        )
    }

    /// Holds one frame for `seconds` and returns the last answer.
    fn hold(&mut self, seconds: f32, frame: FrameBuilder) -> Takeover {
        let frame = frame.build();
        let mut last = Takeover::default();
        for _ in 0..(seconds * 20.0) as u32 {
            last = self.feed(&frame);
        }
        last
    }
}

fn fly(h2: f32) -> FrameBuilder {
    FrameBuilder::in_ship("Cutlass Black", "Drake Interplanetary")
        .flying(200.0, 3000.0)
        .fuel(h2 / 100.0, 0.8)
        .health(1.0, 1.0)
}

fn walk(oxygen: f32) -> FrameBuilder {
    FrameBuilder::eva().vitals(100.0, oxygen, 70.0, 70.0, 36.6, 80.0)
}

fn missile(h2: f32) -> FrameBuilder {
    fly(h2).lamp("misl", AnnunciatorState::MajorOn)
}

fn ids(takeover: &Takeover) -> Vec<&str> {
    takeover.critical.iter().map(|c| c.id.as_str()).collect()
}

#[test]
fn the_scenario_shows_each_warning_once_at_its_moment() {
    let mut player = Player::new();
    let mut seen = Vec::new();
    let mut before = Takeover::default();
    let mut shown = Vec::new();
    for (i, frame) in (scenarios::find("takeovers").unwrap().frames)()
        .iter()
        .enumerate()
    {
        let now = player.feed(frame);
        let second = i / 20;
        if now.missile.is_some() && now.missile != before.missile {
            seen.push((second, "missile".to_owned()));
        }
        // What a device has not shown yet, on one screen.
        let new: Vec<_> = now
            .critical
            .iter()
            .filter(|c| !shown.contains(&(c.id.clone(), c.at)))
            .collect();
        if !new.is_empty() {
            let words: Vec<_> = new.iter().map(|c| format!("{} {}", c.id, c.text)).collect();
            seen.push((second, words.join(" + ")));
            shown.extend(new.iter().map(|c| (c.id.clone(), c.at)));
        }
        before = now;
    }
    let seen: Vec<_> = seen.iter().map(|(s, w)| (*s, w.as_str())).collect();
    assert_eq!(
        seen,
        [
            (25, "oxygen 40"),
            (36, "oxygen 25"),
            (46, "oxygen 10"),
            (76, "h2_fuel 10"),
            (96, "oxygen 40 + h2_fuel 10"),
            (110, "missile"),
            (122, "missile"),
            (172, "h2_fuel 5"),
            (190, "qt_fuel 9"),
            (206, "h2_fuel 10"),
        ]
    );
}

#[test]
fn notes_say_what_to_do_and_how_long_it_lasts() {
    let mut player = Player::new();
    let mut last = Takeover::default();
    for i in 0..30 * 20 {
        // 4.4 % a minute.
        #[allow(clippy::cast_precision_loss)]
        let now = walk(41.8 - 4.4 * i as f32 / 1200.0).build();
        last = player.feed(&now);
    }
    assert_eq!(last.critical[0].notes, ["TURN BACK", "~9 min left"]);

    let mut player = Player::new();
    for i in 0..30 * 20 {
        // 0.9 % a minute.
        #[allow(clippy::cast_precision_loss)]
        let now = fly(10.3 - 0.9 * i as f32 / 1200.0).build();
        last = player.feed(&now);
    }
    let notes = &last.critical[0].notes;
    assert!(notes[0].starts_with("EMPTY IN 1"), "{notes:?}");
    assert!(
        notes[1].starts_with("≈ 1") && notes[1].ends_with(" km"),
        "{notes:?}"
    );
}

#[test]
fn a_level_warns_again_only_after_the_value_has_risen_five_points() {
    let mut player = Player::new();
    let first = player.hold(2.0, fly(9.9)).critical[0].at;
    assert!(player.hold(2.0, fly(14.0)).critical.is_empty());
    assert_eq!(player.hold(2.0, fly(9.9)).critical[0].at, first);
    assert!(player.hold(2.0, fly(15.5)).critical.is_empty());
    assert_ne!(player.hold(2.0, fly(9.9)).critical[0].at, first);
}

#[test]
fn a_lower_level_warns_on_its_own() {
    let mut player = Player::new();
    let ten = player.hold(2.0, fly(9.0)).critical[0].at;
    let five = player.hold(2.0, fly(4.9)).critical[0].at;
    assert_ne!(ten, five);
    // Already past both levels: one warning, not two.
    let mut player = Player::new();
    let both = player.hold(2.0, fly(3.0)).critical[0].at;
    assert_eq!(player.hold(5.0, fly(3.0)).critical[0].at, both);
}

#[test]
fn one_odd_frame_is_no_warning() {
    let mut player = Player::new();
    player.hold(2.0, fly(60.0));
    assert!(player.hold(0.2, fly(0.0)).critical.is_empty());
    assert!(player.hold(2.0, fly(60.0)).critical.is_empty());
}

#[test]
fn a_tank_that_was_always_empty_is_no_tank() {
    let mut player = Player::new();
    assert!(player.hold(5.0, fly(0.0)).critical.is_empty());
}

#[test]
fn another_ship_starts_afresh() {
    let mut player = Player::new();
    let first = player.hold(2.0, fly(9.0)).critical[0].at;
    // Out and back in: the same tank, no new warning.
    player.hold(2.0, FrameBuilder::on_foot());
    assert_eq!(player.hold(2.0, fly(9.0)).critical[0].at, first);
    let other = FrameBuilder::in_ship("Gladius", "Aegis Dynamics")
        .flying(200.0, 3000.0)
        .fuel(0.09, 0.8);
    assert_ne!(player.hold(2.0, other).critical[0].at, first);
}

#[test]
fn a_fight_holds_the_full_screen_back_until_it_is_over() {
    let mut player = Player::new();
    player.hold(6.0, fly(60.0));
    player.hold(1.0, fly(9.0).firing());
    assert!(player.hold(43.0, fly(9.0)).critical.is_empty());
    assert_eq!(ids(&player.hold(3.0, fly(9.0))), ["h2_fuel"]);
}

#[test]
fn a_fight_holds_it_back_also_while_another_page_is_pinned() {
    let mut player = Player::new();
    player.hold(6.0, fly(60.0));
    player.resolver.pin(Context::Flight);
    assert!(player.hold(1.0, fly(9.0).firing()).critical.is_empty());

    // And no full screen over a Combat page the player pinned.
    let mut player = Player::new();
    player.hold(1.0, fly(60.0));
    player.resolver.pin(Context::Combat);
    assert!(player.hold(2.0, fly(9.0)).critical.is_empty());
}

#[test]
fn landed_holds_back_fuel_but_not_oxygen() {
    let mut player = Player::new();
    player.hold(2.0, fly(60.0).landed());
    let low = fly(9.0)
        .landed()
        .vitals(100.0, 30.0, 70.0, 70.0, 36.6, 80.0);
    assert_eq!(ids(&player.hold(3.0, low)), ["oxygen"]);
}

#[test]
fn the_missile_frame_lasts_as_long_as_the_lamp() {
    let mut player = Player::new();
    player.hold(6.0, fly(60.0));
    let first = player.hold(3.0, missile(9.0));
    assert!(first.missile.is_some() && first.critical.is_empty());
    // A flicker is the same missile; a second lamp later is another one.
    assert_eq!(player.hold(0.5, fly(9.0)).missile, first.missile);
    assert_eq!(player.hold(1.0, missile(9.0)).missile, first.missile);
    assert_eq!(player.hold(2.0, fly(9.0)).missile, None);
    let second = player.hold(1.0, missile(9.0)).missile;
    assert!(second.is_some() && second != first.missile);
}

#[test]
fn the_missile_lamp_is_ignored_while_the_lamps_settle() {
    let mut player = Player::new();
    assert_eq!(player.hold(4.5, missile(60.0)).missile, None);
    assert!(player.hold(1.0, missile(60.0)).missile.is_some());
}

#[test]
fn a_missile_shows_on_the_ground_too() {
    let mut player = Player::new();
    player.hold(6.0, fly(60.0).landed());
    assert!(player.hold(1.0, missile(60.0).landed()).missile.is_some());
}

#[test]
fn downed_and_offline_show_no_takeover() {
    for lost in [false, true] {
        let mut player = Player::new();
        assert_eq!(ids(&player.hold(3.0, walk(30.0))), ["oxygen"]);
        player.downed = !lost;
        if lost {
            player.connection = Connection::NotConnected;
        }
        assert_eq!(player.hold(1.0, walk(30.0)), Takeover::default());
    }
}
