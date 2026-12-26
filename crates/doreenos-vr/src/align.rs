//! Moves the dots onto your real fingertips, by hand.
//!
//! SteamVR's fingertips can be a few centimetres off, differently for each hand. While adjusting,
//! every tap with one hand moves the other hand's dot one step, in that hand's own directions.

use crate::space::Vec3;

/// How far one tap moves the dot, in metres.
pub const STEP: f32 = 0.003;

/// The correction of each hand's fingertip in the hand's own directions, left first.
pub type Offsets = [Vec3; 2];

/// Which way to move a dot, as seen from the hand it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Thumb,
    LittleFinger,
    Forward,
    Back,
    Nail,
    Palm,
}

/// A hand's directions, in its own space.
#[derive(Debug, Clone, Copy)]
pub struct Directions {
    thumb: Vec3,
    forward: Vec3,
    nail: Vec3,
}

impl Directions {
    /// From where the wrist and two knuckles are. `None` if they are all in one place.
    pub fn new(right_hand: bool, wrist: Vec3, index: Vec3, little: Vec3) -> Option<Directions> {
        let forward = (index - wrist).direction()?;
        let sideways = index - little;
        let thumb = (sideways - forward * sideways.dot(forward)).direction()?;
        let nail = if right_hand {
            forward.cross(thumb)
        } else {
            thumb.cross(forward)
        };
        Some(Directions {
            thumb,
            forward,
            nail,
        })
    }

    /// One step that way.
    pub fn step(&self, way: Way) -> Vec3 {
        match way {
            Way::Thumb => self.thumb * STEP,
            Way::LittleFinger => self.thumb * -STEP,
            Way::Forward => self.forward * STEP,
            Way::Back => self.forward * -STEP,
            Way::Nail => self.nail * STEP,
            Way::Palm => self.nail * -STEP,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hand held out palm down, pointing along -z, with the thumb at this side (x).
    fn palm_down(right_hand: bool, thumb: f32) -> Directions {
        let wrist = Vec3::ZERO;
        let index = Vec3::new(0.0, 0.0, -0.1);
        let little = Vec3::new(-thumb * 0.06, 0.0, -0.08);
        Directions::new(right_hand, wrist, index, little).unwrap()
    }

    #[test]
    fn each_way_is_right_for_both_hands() {
        for (right_hand, thumb) in [(false, 1.0), (true, -1.0)] {
            let hand = palm_down(right_hand, thumb);
            for (way, expected) in [
                (Way::Thumb, Vec3::new(thumb, 0.0, 0.0)),
                (Way::LittleFinger, Vec3::new(-thumb, 0.0, 0.0)),
                (Way::Forward, Vec3::new(0.0, 0.0, -1.0)),
                (Way::Back, Vec3::new(0.0, 0.0, 1.0)),
                (Way::Nail, Vec3::UP),
                (Way::Palm, Vec3::UP * -1.0),
            ] {
                let wrong = (hand.step(way) - expected * STEP).length();
                assert!(wrong < 1e-6, "{way:?}, right hand: {right_hand}");
            }
        }
    }
}
