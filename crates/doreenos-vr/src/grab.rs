//! Moving and resizing the panel: pinch its edge with one hand to move it, with both to resize it.

use crate::panel::HOLD;
use crate::space::{Pose, Vec3};

/// Thumb and index fingertips closer than this are a pinch, until they are further apart than
/// `OPEN`. In metres, like everything here.
const CLOSED: f32 = 0.022;
const OPEN: f32 = 0.040;
/// The edge can be pinched on the whole drawn band ([`crate::panel::HOLD`]) and this far outside it,
/// and this far in front of or behind the panel.
const OUTSIDE: f32 = 0.015;
const DEPTH: f32 = 0.03;
/// How wide the panel can be.
pub const NARROWEST_CM: u32 = 15;
pub const WIDEST_CM: u32 = 90;
const NARROWEST: f32 = NARROWEST_CM as f32 / 100.0;
const WIDEST: f32 = WIDEST_CM as f32 / 100.0;
/// How much of the way to the hand the panel goes at each look: takes out the shaking.
const FOLLOW: f32 = 0.35;

/// Where the panel is and how wide.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Board {
    pub pose: Pose,
    pub width: f32,
    /// The height for a width of 1.
    pub tall: f32,
}

impl Board {
    /// Whether a pinch here would hold the edge.
    fn edge_at(&self, point: Vec3) -> bool {
        let own = self.pose.to_own(point);
        let height = self.width * self.tall;
        let beyond = f32::max(own.x.abs() - self.width / 2.0, own.y.abs() - height / 2.0);
        own.z.abs() < DEPTH && (-HOLD * self.width..OUTSIDE).contains(&beyond)
    }
}

/// A hand as far as pinching goes: how it is turned, with `at` between the two fingertips.
#[derive(Debug, Clone, Copy)]
pub struct Pinch {
    pub frame: Pose,
    /// How far the thumb and index fingertips are apart.
    pub gap: f32,
}

#[derive(Debug, Clone, Copy, Default)]
struct Fingers {
    /// `None` until the hand is seen with the fingers clearly apart or together.
    closed: Option<bool>,
    /// At the edge, or holding it.
    near: bool,
    holds: bool,
}

/// What the holding hands started from.
#[derive(Debug, Clone, Copy)]
enum Start {
    /// The panel as this hand sees it.
    One(usize, Pose),
    /// The panel, and where both hands were.
    Two(Board, [Vec3; 2]),
}

#[derive(Debug, Default)]
pub struct Grab {
    fingers: [Fingers; 2],
    start: Option<Start>,
}

impl Grab {
    pub fn holding(&self) -> bool {
        self.start.is_some()
    }

    /// Whether both hands hold it, so that it changes its size.
    pub fn resizing(&self) -> bool {
        matches!(self.start, Some(Start::Two(..)))
    }

    /// Whether this hand is at the edge or holds it.
    pub fn is_near(&self, hand: usize) -> bool {
        self.fingers[hand].near
    }

    pub fn is_held_by(&self, hand: usize) -> bool {
        self.fingers[hand].holds
    }

    /// Takes in both hands and moves the panel with them.
    pub fn step(&mut self, hands: [Option<Pinch>; 2], board: &mut Board) {
        for (fingers, hand) in self.fingers.iter_mut().zip(hands) {
            let Some(hand) = hand else {
                *fingers = Fingers::default(); // lost: the panel stays where it is
                continue;
            };
            let before = fingers.closed;
            if hand.gap < CLOSED {
                fingers.closed = Some(true);
            } else if hand.gap > OPEN {
                fingers.closed = Some(false);
            }
            let edge = board.edge_at(hand.frame.at);
            // Only closing the fingers at the edge takes hold, not arriving with them closed.
            let just_closed = before == Some(false) && fingers.closed == Some(true);
            fingers.holds =
                fingers.closed == Some(true) && (fingers.holds || (just_closed && edge));
            fingers.near = edge || fingers.holds;
        }

        let held = |i: usize| hands[i].filter(|_| self.fingers[i].holds);
        match (held(0), held(1)) {
            (Some(left), Some(right)) => {
                let now = [left.frame.at, right.frame.at];
                let Some(Start::Two(from, hands)) = self.start else {
                    self.start = Some(Start::Two(*board, now));
                    return;
                };
                let apart = |[a, b]: [Vec3; 2]| (a - b).length().max(0.01);
                let middle = |[a, b]: [Vec3; 2]| (a + b) * 0.5;
                let width = from.width * apart(now) / apart(hands);
                let width = width.clamp(NARROWEST, WIDEST);
                let at = middle(now) + (from.pose.at - middle(hands)) * (width / from.width);
                board.width += (width - board.width) * FOLLOW;
                board.pose = board.pose.towards(Pose { at, ..from.pose }, FOLLOW);
            }
            (None, None) => self.start = None,
            (left, right) => {
                let i = usize::from(left.is_none());
                let Some(hand) = left.or(right) else {
                    return;
                };
                match self.start {
                    Some(Start::One(side, seen)) if side == i => {
                        board.pose = board.pose.towards(hand.frame.pose_to_room(seen), FOLLOW);
                    }
                    _ => self.start = Some(Start::One(i, hand.frame.pose_to_own(board.pose))),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEVEL: Pose = Pose {
        right: Vec3::new(1.0, 0.0, 0.0),
        up: Vec3::UP,
        out: Vec3::new(0.0, 0.0, 1.0),
        at: Vec3::new(0.0, 1.0, -0.4),
    };
    const BOARD: Board = Board {
        pose: LEVEL,
        width: 0.30,
        tall: 2.0 / 3.0,
    };

    /// A hand this far from the middle of the panel, with the fingers this far apart.
    fn hand(x: f32, z: f32, gap: f32) -> Option<Pinch> {
        let at = LEVEL.at + Vec3::new(x, 0.0, z);
        let frame = Pose { at, ..LEVEL };
        Some(Pinch { frame, gap })
    }

    /// Holds these hands still long enough for the panel to arrive.
    fn rest(grab: &mut Grab, board: &mut Board, hands: [Option<Pinch>; 2]) {
        for _ in 0..60 {
            grab.step(hands, board);
        }
    }

    #[test]
    fn one_hand_moves_it_and_letting_go_leaves_it() {
        let (mut grab, mut board) = (Grab::default(), BOARD);
        grab.step([None, hand(0.16, 0.0, 0.06)], &mut board);
        assert!(grab.is_near(1) && !grab.is_near(0));
        assert!(!grab.holding());
        rest(&mut grab, &mut board, [None, hand(0.16, 0.0, 0.01)]);
        assert!(grab.holding());
        assert!((board.pose.at - LEVEL.at).length() < 1e-4);
        rest(&mut grab, &mut board, [None, hand(0.26, 0.2, 0.03)]);
        let moved = board.pose.at - LEVEL.at;
        assert!((moved - Vec3::new(0.1, 0.0, 0.2)).length() < 1e-3);
        assert_eq!(board.width, 0.30);
        rest(&mut grab, &mut board, [None, hand(0.50, 0.2, 0.06)]);
        assert!(!grab.holding());
        assert_eq!(board.pose.at - LEVEL.at, moved);
    }

    #[test]
    fn turning_the_hand_turns_it() {
        let (mut grab, mut board) = (Grab::default(), BOARD);
        grab.step([None, hand(0.16, 0.0, 0.06)], &mut board);
        grab.step([None, hand(0.16, 0.0, 0.01)], &mut board);
        let (sin, cos) = 0.5_f32.sin_cos();
        let mut turned = hand(0.16, 0.0, 0.01).unwrap();
        turned.frame.right = Vec3::new(cos, 0.0, -sin);
        turned.frame.out = Vec3::new(sin, 0.0, cos);
        rest(&mut grab, &mut board, [None, Some(turned)]);
        let pose = board.pose;
        assert!((pose.right - turned.frame.right).length() < 1e-3);
        assert!((pose.out.length() - 1.0).abs() < 1e-4 && pose.out.dot(pose.right).abs() < 1e-4);
    }

    #[test]
    fn both_hands_resize_it_within_limits() {
        let (mut grab, mut board) = (Grab::default(), BOARD);
        let hands = |x: f32, gap: f32| [hand(-x, 0.0, gap), hand(x, 0.0, gap)];
        grab.step(hands(0.16, 0.06), &mut board);
        grab.step(hands(0.16, 0.01), &mut board);
        rest(&mut grab, &mut board, hands(0.24, 0.01));
        assert!((board.width - 0.45).abs() < 1e-3);
        assert!((board.pose.at - LEVEL.at).length() < 1e-3);
        rest(&mut grab, &mut board, hands(2.0, 0.01));
        assert!((board.width - WIDEST).abs() < 1e-3);
        rest(&mut grab, &mut board, hands(0.01, 0.01));
        assert!((board.width - NARROWEST).abs() < 1e-3);
        // One hand lets go: the panel doesn't jump to the other.
        let (before, alone) = (board, [None, hand(0.01, 0.0, 0.01)]);
        rest(&mut grab, &mut board, alone);
        assert!((board.pose.at - before.pose.at).length() < 1e-3);
    }

    #[test]
    fn only_a_pinch_at_the_edge_takes_hold() {
        for (x, z) in [(0.0, 0.0), (0.12, 0.0), (0.18, 0.0), (0.16, 0.04)] {
            let (mut grab, mut board) = (Grab::default(), BOARD);
            grab.step([None, hand(x, z, 0.06)], &mut board);
            grab.step([None, hand(x, z, 0.01)], &mut board);
            assert!(!grab.holding(), "{x} {z}");
            // Nor does moving to the edge with the fingers closed.
            grab.step([None, hand(0.16, 0.0, 0.01)], &mut board);
            assert!(!grab.holding(), "{x} {z}");
        }
    }

    #[test]
    fn a_lost_hand_lets_go() {
        let (mut grab, mut board) = (Grab::default(), BOARD);
        grab.step([None, hand(0.16, 0.0, 0.06)], &mut board);
        grab.step([None, hand(0.16, 0.0, 0.01)], &mut board);
        grab.step([None, None], &mut board);
        assert!(!grab.holding());
        // Found again elsewhere, still pinching: the panel stays.
        rest(&mut grab, &mut board, [None, hand(0.5, 0.3, 0.01)]);
        assert_eq!(board, BOARD);
    }
}
