//! The comparison with and without the panel: it hides and shows the panel by itself, 45 seconds
//! each, and adds up what that did to the game's frames. Only fair while the ship stands still.

use crate::openvr::FrameCounts;
use std::time::{Duration, Instant};

/// Shown, hidden, shown, and so on.
pub const PARTS: usize = 4;
const EACH: Duration = Duration::from_secs(45);
/// The start of each part doesn't count: the change itself isn't what we measure.
const SETTLE: Duration = Duration::from_secs(5);

/// What has been used up since some start.
#[derive(Debug, Clone, Copy, Default)]
pub struct Used {
    pub frames: Option<FrameCounts>,
    /// Processor time of the panel and its browser.
    pub work: Duration,
    /// Their memory right now, in bytes.
    pub memory: u64,
}

/// What a part, or several, added up to.
#[derive(Debug, Clone, Copy, Default)]
struct Sum {
    time: f64,
    from_game: u32,
    shown: u32,
    dropped: u32,
    work: f64,
    memory: u64,
}

impl Sum {
    fn between(from: Used, to: Used, time: Duration) -> Option<Sum> {
        let (a, b) = (from.frames?, to.frames?);
        // Another game starts counting from zero.
        (a.game == b.game).then(|| Sum {
            time: time.as_secs_f64(),
            from_game: b.from_game.wrapping_sub(a.from_game),
            shown: b.shown.wrapping_sub(a.shown),
            dropped: b.dropped.wrapping_sub(a.dropped),
            work: to.work.saturating_sub(from.work).as_secs_f64(),
            memory: to.memory,
        })
    }

    fn add(&mut self, other: Sum) {
        self.time += other.time;
        self.from_game += other.from_game;
        self.shown += other.shown;
        self.dropped += other.dropped;
        self.work += other.work;
        self.memory = self.memory.max(other.memory);
    }

    fn rate(&self) -> f64 {
        f64::from(self.from_game) / self.time.max(0.001)
    }

    /// Dropped frames in every hundred.
    fn dropped(&self) -> f64 {
        f64::from(self.dropped) / f64::from(self.shown.max(1)) * 100.0
    }

    fn words(&self) -> String {
        format!(
            "{:.1} frames a second, {:.2} % dropped, {:.1} % of one processor core, {} MB",
            self.rate(),
            self.dropped(),
            self.work / self.time.max(0.001) * 100.0,
            self.memory / 1_000_000
        )
    }
}

/// A comparison that runs.
#[derive(Debug)]
pub struct Check {
    part: usize,
    since: Instant,
    /// What was used when this part began to count.
    from: Option<(Instant, Used)>,
    /// With the panel, and without.
    sums: [Sum; 2],
}

/// What to do next.
#[derive(Debug, PartialEq)]
pub enum Step {
    Wait,
    /// A line for the log.
    Say(String),
    /// The end, with the result.
    Done(String),
}

impl Check {
    pub fn new(now: Instant) -> Check {
        Check {
            part: 0,
            since: now,
            from: None,
            sums: Default::default(),
        }
    }

    /// Whether the panel is to be on show now.
    pub fn shows(&self) -> bool {
        self.part.is_multiple_of(2)
    }

    /// Which part runs, from 1.
    pub fn part(&self) -> usize {
        self.part + 1
    }

    /// Call often. `used` is asked for only when needed.
    pub fn step(&mut self, now: Instant, used: impl FnOnce() -> Used) -> Step {
        let passed = now - self.since;
        let Some((start, from)) = self.from else {
            if passed >= SETTLE {
                self.from = Some((now, used()));
            }
            return Step::Wait;
        };
        if passed < EACH {
            return Step::Wait;
        }
        let sum = Sum::between(from, used(), now - start);
        let which = usize::from(!self.shows());
        let panel = ["shown", "hidden"][which];
        let Some(sum) = sum else {
            return Step::Done("check stopped: SteamVR counts no frames of a game".to_owned());
        };
        self.sums[which].add(sum);
        let line = format!(
            "check {}/{PARTS}, panel {panel}: {}",
            self.part(),
            sum.words()
        );
        self.part += 1;
        self.since = now;
        self.from = None;
        if self.part < PARTS {
            return Step::Say(line);
        }
        let [with, without] = self.sums;
        let slower = without.rate() - with.rate();
        let dropped = with.dropped() - without.dropped();
        let verdict = if slower <= 1.0 && dropped < 1.0 {
            "PASSED"
        } else {
            "FAILED"
        };
        Step::Done(format!(
            "{line}\nCHECK {verdict}\n  shown:  {}\n  hidden: {}\n  the panel costs {slower:.1} \
             frames a second and {dropped:.2} points of dropped frames",
            with.words(),
            without.words()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a whole check with this many frames a second while shown and hidden.
    fn run(shown: u32, hidden: u32, dropped_while_shown: u32) -> (usize, String) {
        let start = Instant::now();
        let mut check = Check::new(start);
        let mut frames = FrameCounts {
            game: 7,
            shown: 0,
            dropped: u32::MAX, // the counters may run over
            repeated: 0,
            from_game: 0,
        };
        let (mut work, mut lines) = (Duration::ZERO, 0);
        for second in 1..=1000 {
            frames.shown += 90;
            if check.shows() {
                frames.from_game += shown;
                frames.dropped = frames.dropped.wrapping_add(dropped_while_shown);
                work += Duration::from_millis(20);
            } else {
                frames.from_game += hidden;
            }
            let used = Used {
                frames: Some(frames),
                work,
                memory: 200_000_000,
            };
            match check.step(start + Duration::from_secs(second), || used) {
                Step::Wait => {}
                Step::Say(_) => lines += 1,
                Step::Done(words) => return (lines, words),
            }
        }
        panic!("it never ended");
    }

    #[test]
    fn it_compares_shown_with_hidden() {
        let (lines, words) = run(30, 30, 0);
        assert_eq!(lines, PARTS - 1);
        assert!(words.contains("PASSED"), "{words}");
        assert!(words.contains("shown:  30.0 frames a second, 0.00 % dropped, 2.0 %"));
        assert!(words.contains("hidden: 30.0 frames a second, 0.00 % dropped, 0.0 %"));
        assert!(run(28, 30, 0).1.contains("FAILED"));
        assert!(run(30, 30, 2).1.contains("FAILED"), "2 of 90 dropped");
    }

    #[test]
    fn without_a_game_it_says_so() {
        let start = Instant::now();
        let mut check = Check::new(start);
        assert_eq!(check.step(start + SETTLE, Used::default), Step::Wait);
        let end = check.step(start + EACH, Used::default);
        assert!(matches!(end, Step::Done(words) if words.contains("stopped")));
    }
}
