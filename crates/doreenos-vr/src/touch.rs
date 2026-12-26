//! Turns a fingertip into touches: down when it goes through the panel from the front, up when it
//! is pulled back out. Points are in the panel's own directions, in metres from its middle, with
//! z the distance in front of it.

use crate::space::Vec3;

/// How far the finger has to be in front of the panel before it can touch (again).
const READY: f32 = 0.015;
/// Back this far in front of the panel is a lift. A shaky finger on the surface isn't.
const LIFT: f32 = 0.008;
/// The touch stays where it began until the finger has moved this far along the panel, and further
/// the deeper it is in, by this part of the depth: a finger never goes in quite straight, and the
/// page would take that for a scroll.
const STILL: f32 = 0.02;
const SLANT: f32 = 0.7;
/// Deeper than this is a hand passing through, not a touch.
const DEEP: f32 = 0.10;
/// A fingertip that moves further than this between two looks was lost and found, not moved.
const JUMP: f32 = 0.25;

/// A place on the panel: right and up from its middle, in metres.
pub type Spot = (f32, f32);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Touch {
    Down(Spot),
    Move(Spot),
    /// Pulled back: a tap, or the end of a hold or a swipe.
    Up,
    /// Not meant, or lost: nothing may happen because of it.
    Cancel,
}

/// Follows one fingertip.
#[derive(Debug, Default)]
pub struct Finger {
    last: Option<Vec3>,
    ready: bool,
    /// Where the touch began, and whether it moves along the panel by now.
    down: Option<(Spot, bool)>,
    /// The furthest the touch went along the panel and into it, for the log.
    pub furthest: (f32, f32),
}

impl Finger {
    /// Takes in where the fingertip is now, `None` while it's out of sight.
    pub fn step(&mut self, tip: Option<Vec3>) -> Option<Touch> {
        let before = std::mem::replace(&mut self.last, tip);
        let Some(now) = tip else {
            return self.stop();
        };
        let Some(before) = before.filter(|before| (now - *before).length() < JUMP) else {
            let stopped = self.stop();
            self.ready = now.z >= READY;
            return stopped;
        };
        if let Some((start, moving)) = &mut self.down {
            if now.z < -DEEP {
                return self.stop();
            }
            if now.z >= LIFT {
                self.down = None;
                self.ready = now.z >= READY;
                return Some(Touch::Up);
            }
            let (along, depth) = (
                (now.x - start.0).hypot(now.y - start.1),
                f32::max(-now.z, 0.0),
            );
            self.furthest = (self.furthest.0.max(along), self.furthest.1.max(depth));
            *moving |= along > STILL + SLANT * depth;
            return moving.then_some(Touch::Move((now.x, now.y)));
        }
        if now.z >= READY {
            self.ready = true;
        }
        if !(before.z > 0.0 && now.z <= 0.0) || !std::mem::take(&mut self.ready) {
            return None;
        }
        // Where it went through the panel, not where it is by now.
        let hit = before + (now - before) * (before.z / (before.z - now.z));
        self.down = Some(((hit.x, hit.y), false));
        self.furthest = (0.0, 0.0);
        Some(Touch::Down((hit.x, hit.y)))
    }

    /// Whether it is touching now.
    pub fn is_down(&self) -> bool {
        self.down.is_some()
    }

    /// Ends the touch without a tap, and wants the finger back in front before the next one.
    pub fn stop(&mut self) -> Option<Touch> {
        self.ready = false;
        self.down.take().map(|_| Touch::Cancel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Touch::{Cancel, Down, Move, Up};

    /// What a finger at these (x, z) places does.
    fn touches(path: &[(f32, f32)]) -> Vec<Touch> {
        let mut finger = Finger::default();
        path.iter()
            .filter_map(|(x, z)| finger.step(Some(Vec3::new(*x, 0.0, *z))))
            .collect()
    }

    const DOWN: Touch = Down((0.0, 0.0));

    #[test]
    fn a_push_and_a_pull_is_one_tap() {
        let push = [(0.0, 0.05), (0.0, 0.01), (0.0, -0.01), (0.0, -0.03)];
        assert_eq!(touches(&push), [DOWN]);
        let tap = [(0.0, 0.05), (0.0, -0.03), (0.0, 0.0), (0.0, 0.01)];
        assert_eq!(touches(&tap), [DOWN, Up]);
        assert_eq!(touches(&[(0.0, 0.1), (0.0, -0.09)]), [DOWN], "a fast one");
    }

    #[test]
    fn a_shaky_finger_on_the_panel_touches_once() {
        let shaky = [
            (0.0, 0.05),
            (0.0, -0.002),
            (0.004, 0.004),
            (-0.008, -0.003),
            (0.01, 0.007),
            (0.0, -0.001),
            (0.0, 0.009),
            (0.0, -0.001),
            (0.0, 0.009),
        ];
        assert_eq!(touches(&shaky), [DOWN, Up]);
    }

    #[test]
    fn pulling_back_allows_the_next_touch() {
        let twice = [(0.0, 0.05), (0.0, -0.01), (0.0, 0.02), (0.0, -0.01)];
        assert_eq!(touches(&twice), [DOWN, Up, DOWN]);
    }

    #[test]
    fn going_along_the_panel_moves() {
        let swipe = [
            (0.0, 0.05),
            (0.0, -0.01),
            (0.01, -0.01),
            (0.03, -0.01),
            (0.01, -0.01),
            (0.01, 0.01),
        ];
        let moves = [DOWN, Move((0.03, 0.0)), Move((0.01, 0.0)), Up];
        assert_eq!(touches(&swipe), moves);
    }

    #[test]
    fn a_slanted_poke_is_still_a_tap() {
        let poke = [
            (0.0, 0.05),
            (0.0, -0.001),
            (0.02, -0.02),
            (0.05, -0.05),
            (0.03, -0.02),
            (0.0, 0.01),
        ];
        assert_eq!(touches(&poke), [DOWN, Up]);
    }

    #[test]
    fn from_behind_is_no_touch() {
        // The hand on the stick, behind the panel, and pulled back through it.
        let back = [(0.0, -0.05), (0.0, 0.01), (0.0, -0.01), (0.0, 0.01)];
        assert_eq!(touches(&back), []);
    }

    #[test]
    fn passing_through_is_no_tap() {
        let through = [(0.0, 0.05), (0.0, -0.05), (0.0, -0.15), (0.0, 0.05)];
        assert_eq!(touches(&through), [DOWN, Cancel]);
    }

    #[test]
    fn a_lost_finger_is_no_tap() {
        let at = |z| Some(Vec3::new(0.0, 0.0, z));
        let mut finger = Finger::default();
        assert_eq!(finger.step(at(0.05)), None);
        assert_eq!(finger.step(None), None);
        assert_eq!(finger.step(at(-0.01)), None, "found behind the panel");
        // A jump right across the room, without being lost in between.
        assert_eq!(finger.step(at(0.4)), None);
        assert_eq!(finger.step(at(-0.01)), None);
        // Lost or jumping while it touches.
        for next in [None, at(0.5)] {
            let mut finger = Finger::default();
            assert_eq!(finger.step(at(0.05)), None);
            assert_eq!(finger.step(at(-0.01)), Some(DOWN));
            assert_eq!(finger.step(next), Some(Cancel));
            assert_eq!(finger.step(None), None);
        }
    }
}
