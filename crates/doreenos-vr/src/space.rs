//! Positions and directions in the room, in metres: x right, y up, z towards you.

use std::ops::{Add, Mul, Sub};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3::new(0.0, 0.0, 0.0);
    pub const UP: Vec3 = Vec3::new(0.0, 1.0, 0.0);

    pub const fn new(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3 { x, y, z }
    }

    pub fn dot(self, other: Vec3) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn cross(self, other: Vec3) -> Vec3 {
        Vec3::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    /// The same direction with length 1, or `None` for (almost) no length.
    pub fn direction(self) -> Option<Vec3> {
        let length = self.length();
        (length > 1e-4).then(|| self * (1.0 / length))
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    fn add(self, other: Vec3) -> Vec3 {
        Vec3::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }
}

impl Sub for Vec3 {
    type Output = Vec3;
    fn sub(self, other: Vec3) -> Vec3 {
        self + other * -1.0
    }
}

impl Mul<f32> for Vec3 {
    type Output = Vec3;
    fn mul(self, by: f32) -> Vec3 {
        Vec3::new(self.x * by, self.y * by, self.z * by)
    }
}

/// Where something is and which way it is turned: its own three directions in the room.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub right: Vec3,
    pub up: Vec3,
    /// Out of its front, towards someone looking at it.
    pub out: Vec3,
    pub at: Vec3,
}

impl Pose {
    /// From SteamVR's form: three rows, with the position in the last column.
    pub fn from_rows(m: [[f32; 4]; 3]) -> Pose {
        let column = |i: usize| Vec3::new(m[0][i], m[1][i], m[2][i]);
        Pose {
            right: column(0),
            up: column(1),
            out: column(2),
            at: column(3),
        }
    }

    /// Back to SteamVR's form.
    pub fn to_rows(self) -> [[f32; 4]; 3] {
        let row = |f: fn(Vec3) -> f32| [f(self.right), f(self.up), f(self.out), f(self.at)];
        [row(|v| v.x), row(|v| v.y), row(|v| v.z)]
    }

    /// A point given in this thing's own directions, in the room.
    pub fn to_room(self, point: Vec3) -> Vec3 {
        self.at + self.right * point.x + self.up * point.y + self.out * point.z
    }

    /// A point in the room, in this thing's own directions.
    pub fn to_own(self, point: Vec3) -> Vec3 {
        let from = point - self.at;
        Vec3::new(from.dot(self.right), from.dot(self.up), from.dot(self.out))
    }

    /// A direction given in this thing's own directions, in the room.
    fn turn(self, own: Vec3) -> Vec3 {
        self.right * own.x + self.up * own.y + self.out * own.z
    }

    /// Something seen from this thing, in the room.
    pub fn pose_to_room(self, own: Pose) -> Pose {
        Pose {
            right: self.turn(own.right),
            up: self.turn(own.up),
            out: self.turn(own.out),
            at: self.to_room(own.at),
        }
    }

    /// Something in the room, as seen from this thing.
    pub fn pose_to_own(self, room: Pose) -> Pose {
        let own = |v: Vec3| self.to_own(self.at + v);
        Pose {
            right: own(room.right),
            up: own(room.up),
            out: own(room.out),
            at: self.to_own(room.at),
        }
    }

    /// Part of the way to another pose: 0 stays here, 1 is there.
    pub fn towards(self, other: Pose, part: f32) -> Pose {
        let between = |a: Vec3, b: Vec3| a + (b - a) * part;
        let at = between(self.at, other.at);
        // Straightened, so its directions stay square and of length 1.
        let turned = || {
            let out = between(self.out, other.out).direction()?;
            let right = between(self.up, other.up).cross(out).direction()?;
            let up = out.cross(right);
            Some(Pose { right, up, out, at })
        };
        turned().unwrap_or(Pose { at, ..other })
    }

    /// The same place and heading, but held level: what a head looks like when it looks straight
    /// ahead. `None` while looking straight up or down.
    pub fn level(self) -> Option<Pose> {
        let out = Vec3::new(self.out.x, 0.0, self.out.z).direction()?;
        Some(Pose {
            right: Vec3::UP.cross(out),
            up: Vec3::UP,
            out,
            at: self.at,
        })
    }

    /// A place `ahead` metres in front of the head and `down` metres under it, turned to face it.
    /// Looking up or down doesn't change the place. `None` while looking straight up or down.
    pub fn in_front_of(head: Pose, ahead: f32, down: f32) -> Option<Pose> {
        let at = head.level()?.to_room(Vec3::new(0.0, -down, -ahead));
        let out = (head.at - at).direction()?;
        let right = Vec3::UP.cross(out).direction()?;
        Some(Pose {
            right,
            up: out.cross(right),
            out,
            at,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A head 1.2 m up that looks along -z, as SteamVR's does at rest.
    const HEAD: Pose = Pose {
        right: Vec3::new(1.0, 0.0, 0.0),
        up: Vec3::UP,
        out: Vec3::new(0.0, 0.0, 1.0),
        at: Vec3::new(0.0, 1.2, 0.0),
    };

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn the_panel_is_in_front_and_faces_the_head() {
        let panel = Pose::in_front_of(HEAD, 0.45, 0.2).unwrap();
        assert!(near(panel.at, Vec3::new(0.0, 1.0, -0.45)));
        assert!(near(panel.right, HEAD.right));
        // The head is straight out of the panel's front.
        let head = panel.to_own(HEAD.at);
        assert!(head.x.abs() < 1e-4 && head.y.abs() < 1e-4 && head.z > 0.0);
    }

    #[test]
    fn looking_down_does_not_move_it() {
        let (sin, cos) = 0.6_f32.sin_cos();
        let down = Pose {
            up: Vec3::new(0.0, cos, -sin),
            out: Vec3::new(0.0, sin, cos),
            ..HEAD
        };
        let (a, b) = (
            Pose::in_front_of(HEAD, 0.45, 0.2).unwrap(),
            Pose::in_front_of(down, 0.45, 0.2).unwrap(),
        );
        assert!(near(a.at, b.at));
    }

    #[test]
    fn there_and_back_again() {
        let panel = Pose::in_front_of(HEAD, 0.45, 0.2).unwrap();
        let point = Vec3::new(0.1, -0.05, 0.02);
        assert!(near(panel.to_own(panel.to_room(point)), point));
        assert_eq!(Pose::from_rows(panel.to_rows()), panel);
        let back = panel.pose_to_room(panel.pose_to_own(HEAD));
        assert!(near(back.at, HEAD.at) && near(back.up, HEAD.up) && near(back.out, HEAD.out));
    }
}
