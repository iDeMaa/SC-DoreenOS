//! Counts the headset's frames every few seconds, to see whether the panel costs the game any.

use crate::openvr::{FrameCounts, OpenVr};
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(10);

/// What happened since the last line in the log.
pub struct Frames {
    since: Instant,
    before: Option<FrameCounts>,
    redraws: u32,
    /// The longest and the summed time of the panel's own work.
    longest: Duration,
    worked: Duration,
}

impl Frames {
    pub fn new() -> Frames {
        Frames {
            since: Instant::now(),
            before: None,
            redraws: 0,
            longest: Duration::ZERO,
            worked: Duration::ZERO,
        }
    }

    pub fn redrawn(&mut self) {
        self.redraws += 1;
    }

    /// Takes in how long the panel just worked. Gives a line for the log every 10 seconds.
    pub fn step(&mut self, worked: Duration, steam: &OpenVr) -> Option<String> {
        self.longest = self.longest.max(worked);
        self.worked += worked;
        let passed = self.since.elapsed();
        if passed < EVERY {
            return None;
        }
        let now = steam.frame_counts();
        let game = line(self.before, now, passed);
        let busy = self.worked.as_secs_f32() / passed.as_secs_f32() * 100.0;
        let (redraws, longest) = (self.redraws, self.longest.as_millis());
        *self = Frames {
            before: now,
            ..Frames::new()
        };
        Some(format!(
            "frames: {game}; panel: {busy:.0} % busy, longest {longest} ms, {redraws} redraws"
        ))
    }
}

fn line(before: Option<FrameCounts>, now: Option<FrameCounts>, passed: Duration) -> String {
    match (before, now) {
        // Another game starts counting from zero.
        (Some(before), Some(now)) if before.game == now.game => {
            let per_second =
                now.from_game.wrapping_sub(before.from_game) as f32 / passed.as_secs_f32();
            let dropped = now.dropped.wrapping_sub(before.dropped);
            let repeated = now.repeated.wrapping_sub(before.repeated);
            let shown = now.shown.wrapping_sub(before.shown);
            format!(
                "{per_second:.0} a second from the game, {shown} shown, {repeated} repeated, {dropped} dropped"
            )
        }
        _ => "not counted yet".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_new_frames_of_the_same_game_count() {
        let before = FrameCounts {
            game: 7,
            shown: 1000,
            dropped: 5,
            repeated: 500,
            from_game: 400,
        };
        let now = FrameCounts {
            shown: 1900,
            dropped: 8,
            repeated: 1100,
            from_game: 700,
            ..before
        };
        assert_eq!(
            line(Some(before), Some(now), EVERY),
            "30 a second from the game, 900 shown, 600 repeated, 3 dropped"
        );
        let other = FrameCounts { game: 8, ..now };
        assert_eq!(line(Some(before), Some(other), EVERY), "not counted yet");
        assert_eq!(line(None, Some(now), EVERY), "not counted yet");
    }
}
