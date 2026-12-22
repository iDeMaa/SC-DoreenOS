use super::*;
use crate::frames::{ActorOperatorMode, AnnunciatorState, FrameBuilder};

/// Plays frames 50 ms apart, like the game sends them.
struct Player {
    tracker: FightTracker,
    now: Instant,
}

impl Player {
    /// A pilot who has been flying in SCM with the guns mode on for 10 s.
    fn flying() -> Player {
        let mut player = Player {
            tracker: FightTracker::default(),
            now: Instant::now(),
        };
        assert!(!player.play(10.0, |_| ship(1.0)));
        player
    }

    /// Plays `seconds` of frames; `make` gets the progress from 0 to 1. Returns whether a
    /// fight was on in any of them.
    fn play(&mut self, seconds: f32, make: impl Fn(f32) -> FrameBuilder) -> bool {
        let count = (seconds * 20.0).round() as usize;
        let mut fought = false;
        for i in 0..count {
            fought |= self.frame(make(i as f32 / count as f32));
        }
        fought
    }

    fn frame(&mut self, frame: FrameBuilder) -> bool {
        self.feed(frame, Connection::Connected, false)
    }

    fn feed(&mut self, frame: FrameBuilder, connection: Connection, downed: bool) -> bool {
        self.now += Duration::from_millis(50);
        let snapshot = Snapshot::from_frame(&frame.build());
        let input = ResolverInput {
            connection,
            downed,
            snapshot: &snapshot,
        };
        self.tracker.update(&input, self.now)
    }
}

/// The ship in SCM and guns mode, away from the ground, with this shield level.
fn ship(shields: f32) -> FrameBuilder {
    FrameBuilder::in_ship("Cutlass Black", "Drake Interplanetary")
        .flying(180.0, 1500.0)
        .operator_mode(ActorOperatorMode::Combat)
        .health(1.0, shields)
}

#[test]
fn one_shot_starts_a_fight_that_lasts_45_s() {
    let mut player = Player::flying();
    assert!(player.frame(ship(1.0).firing()));
    assert_eq!(player.tracker.signs(), [FightSign::Guns]);

    player.play(44.9, |_| ship(1.0));
    assert!(player.frame(ship(1.0)), "over before 45 s"); // 44.95 s
    assert!(!player.play(5.0, |_| ship(1.0)), "on after 45 s");
    assert!(player.tracker.signs().is_empty());
}

#[test]
fn another_shot_starts_the_45_s_again() {
    let mut player = Player::flying();
    player.frame(ship(1.0).firing());
    player.play(40.0, |_| ship(1.0));
    player.frame(ship(1.0).firing());
    player.play(40.0, |_| ship(1.0));
    assert!(player.frame(ship(1.0)));
}

#[test]
fn a_mining_laser_is_not_gunfire() {
    let mut player = Player::flying();
    assert!(!player.play(2.0, |_| {
        ship(1.0).operator_mode(ActorOperatorMode::Mining).firing()
    }));
}

#[test]
fn a_hit_or_a_missile_warning_starts_a_fight_in_scm_and_nav() {
    for (lamp, sign) in [("hit", FightSign::Hit), ("misl", FightSign::MissileWarning)] {
        for nav in [false, true] {
            let mut player = Player::flying();
            player.play(10.0, |_| ship(0.0).nav_mode(nav, true));
            let lit = ship(0.0)
                .nav_mode(nav, true)
                .lamp(lamp, AnnunciatorState::MajorFlashing);
            assert!(player.frame(lit), "{lamp}, nav {nav}");
            assert!(player.tracker.signs().contains(&sign));
        }
    }
}

#[test]
fn a_hit_lamp_that_never_goes_out_does_not_keep_the_fight_going() {
    let mut player = Player::flying();
    let lit = |_| ship(1.0).lamp("hit", AnnunciatorState::MinorOn);
    assert!(player.play(1.0, lit));
    player.play(46.0, lit);
    assert!(!player.frame(lit(0.0)));
}

#[test]
fn shields_falling_quickly_start_a_fight() {
    let mut player = Player::flying();
    assert!(player.play(2.0, |t| ship(1.0 - 0.3 * t)));
    assert_eq!(player.tracker.signs(), [FightSign::ShieldDrop]);
}

#[test]
fn shields_falling_slowly_or_coming_back_do_not() {
    let mut player = Player::flying();
    assert!(!player.play(30.0, |t| ship(1.0 - 0.6 * t)));
    assert!(!player.play(3.0, |t| ship(0.4 + 0.6 * t)));
}

/// The rule: NAV and shields off must never open Combat, even when the level falls
/// up to 0.4 s before the game reports the switch.
#[test]
fn switching_to_nav_or_turning_the_shields_off_is_not_a_fight() {
    type Switch = fn(FrameBuilder) -> FrameBuilder;
    let cases: [(&str, Switch); 4] = [
        ("nav", |b| b.nav_mode(true, false)),
        ("shields off", |b| b.power(true, false, true)),
        ("stealth", FrameBuilder::stealth),
        ("ship power off", FrameBuilder::power_off),
    ];
    for (name, switched) in cases {
        for early in [0.0, 0.2, 0.4] {
            let mut player = Player::flying();
            // The level falls to nothing over 1 s; the switch shows `early` seconds later.
            assert!(!player.play(early, |t| ship(1.0 - early * t)), "{name}");
            let rest = |t: f32| switched(ship((1.0 - early) * (1.0 - t)));
            assert!(!player.play(1.0 - early, rest), "{name}, {early} s early");
            assert!(!player.play(5.0, |_| switched(ship(0.0))), "{name}");
            // Back again: spooling, then the shields come up unevenly.
            assert!(!player.play(1.0, |_| ship(0.0).nav_mode(false, false)));
            assert!(!player.play(3.0, ship), "{name}, back up");
            assert!(!player.play(1.0, |t| ship(1.0 - 0.2 * t)), "{name}, dip");
            assert!(!player.play(5.0, |_| ship(0.8)), "{name}, settled");
        }
    }
}

#[test]
fn the_first_seconds_in_a_ship_do_not_count_but_gunfire_does() {
    let mut player = Player {
        tracker: FightTracker::default(),
        now: Instant::now(),
    };
    assert!(!player.play(4.0, |t| {
        ship(1.0 - t).lamp("hit", AnnunciatorState::MajorOn)
    }));
    assert!(player.frame(ship(0.0).firing()));
}

#[test]
fn missile_mode_counts_once_it_is_held() {
    let missile = |_| ship(1.0).operator_mode(ActorOperatorMode::Missile);
    let mut player = Player::flying();
    assert!(!player.play(0.25, missile));
    assert!(!player.play(1.0, |_| ship(1.0)));
    assert!(player.play(0.5, missile));
    assert_eq!(player.tracker.signs(), [FightSign::MissileMode]);
}

#[test]
fn landing_jumping_leaving_or_losing_the_game_ends_the_fight() {
    use sc_telemetry_proto::v1::QuantumTravelState;
    type Feed = fn(&mut Player) -> bool;
    let cases: [(&str, Feed); 6] = [
        ("landed", |p| p.frame(ship(1.0).landed().firing())),
        ("jump", |p| {
            p.frame(ship(1.0).quantum(QuantumTravelState::Traveling, 1.0, 1.0))
        }),
        ("on foot", |p| p.frame(FrameBuilder::on_foot())),
        ("downed", |p| p.feed(ship(1.0), Connection::Connected, true)),
        ("offline", |p| {
            p.feed(ship(1.0), Connection::NotConnected, false)
        }),
        ("another ship", |p| {
            p.frame(FrameBuilder::in_ship("Gladius", "Aegis Dynamics").flying(100.0, 900.0))
        }),
    ];
    for (name, end) in cases {
        let mut player = Player::flying();
        assert!(player.frame(ship(1.0).firing()));
        assert!(!end(&mut player), "{name}");
    }
}

#[test]
fn a_frame_without_the_ship_does_not_end_the_fight() {
    let mut player = Player::flying();
    player.frame(ship(1.0).firing());
    let mut frame = ship(1.0).build();
    frame.vehicle = None;
    let snapshot = Snapshot::from_frame(&frame);
    let input = ResolverInput {
        connection: Connection::Connected,
        downed: false,
        snapshot: &snapshot,
    };
    assert!(player.tracker.update(&input, player.now));
}
