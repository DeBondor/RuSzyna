// SPDX-License-Identifier: MPL-2.0
//! The bones of a person, and how long they are.
//!
//! The frame of a person has `x` to their left, `y` up and `z` ahead, with the origin on the floor between the feet. Every bone
//! hangs on another one; at rest all of them are unturned, the person standing straight with the arms down.

use glam::Vec3;

use super::pose::Pose;

/// The bones, each after the one it hangs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Bone {
    /// The middle of the body: all others hang on it.
    Hips,
    /// The waist.
    Spine,
    /// The ribs.
    Chest,
    /// The neck.
    Neck,
    /// The head.
    Head,
    /// The left upper arm.
    ArmLeft,
    /// The left forearm.
    ForearmLeft,
    /// The left hand.
    HandLeft,
    /// The right upper arm.
    ArmRight,
    /// The right forearm.
    ForearmRight,
    /// The right hand.
    HandRight,
    /// The left thigh.
    ThighLeft,
    /// The left shin.
    ShinLeft,
    /// The left foot.
    FootLeft,
    /// The right thigh.
    ThighRight,
    /// The right shin.
    ShinRight,
    /// The right foot.
    FootRight,
    /// The toes of the left foot: they stay on the floor while the heel is up.
    ToesLeft,
    /// The toes of the right foot.
    ToesRight,
}

/// How many bones there are.
pub const BONES: usize = 19;

/// All bones, in order.
pub const ALL: [Bone; BONES] = [
    Bone::Hips,
    Bone::Spine,
    Bone::Chest,
    Bone::Neck,
    Bone::Head,
    Bone::ArmLeft,
    Bone::ForearmLeft,
    Bone::HandLeft,
    Bone::ArmRight,
    Bone::ForearmRight,
    Bone::HandRight,
    Bone::ThighLeft,
    Bone::ShinLeft,
    Bone::FootLeft,
    Bone::ThighRight,
    Bone::ShinRight,
    Bone::FootRight,
    Bone::ToesLeft,
    Bone::ToesRight,
];

/// The bone each one hangs on, by number, and where its joint is at rest in the simple person made in code.
const JOINTS: [(usize, Vec3); BONES] = [
    (0, Vec3::new(0.0, 0.95, 0.0)),
    (0, Vec3::new(0.0, 1.07, 0.0)),
    (1, Vec3::new(0.0, 1.24, -0.01)),
    (2, Vec3::new(0.0, 1.48, -0.01)),
    (3, Vec3::new(0.0, 1.56, 0.0)),
    // a limb hangs straight down, as `Pose::reach` has it
    (2, Vec3::new(0.20, 1.42, -0.01)),
    (5, Vec3::new(0.20, 1.14, -0.01)),
    (6, Vec3::new(0.20, 0.89, -0.01)),
    (2, Vec3::new(-0.20, 1.42, -0.01)),
    (8, Vec3::new(-0.20, 1.14, -0.01)),
    (9, Vec3::new(-0.20, 0.89, -0.01)),
    (0, Vec3::new(0.10, 0.92, 0.0)),
    (11, Vec3::new(0.10, 0.50, 0.0)),
    (12, Vec3::new(0.10, 0.09, 0.0)),
    (0, Vec3::new(-0.10, 0.92, 0.0)),
    (14, Vec3::new(-0.10, 0.50, 0.0)),
    (15, Vec3::new(-0.10, 0.09, 0.0)),
    (13, Vec3::new(0.10, 0.02, 0.10)),
    (16, Vec3::new(-0.10, 0.02, 0.10)),
];

/// The bones of a leg from the hip down: left, then right.
pub const LEGS: [[Bone; 4]; 2] = [
    [Bone::ThighLeft, Bone::ShinLeft, Bone::FootLeft, Bone::ToesLeft],
    [
        Bone::ThighRight,
        Bone::ShinRight,
        Bone::FootRight,
        Bone::ToesRight,
    ],
];

/// The bones of an arm from the shoulder down: left, then right.
pub const ARMS: [[Bone; 3]; 2] = [
    [Bone::ArmLeft, Bone::ForearmLeft, Bone::HandLeft],
    [Bone::ArmRight, Bone::ForearmRight, Bone::HandRight],
];

/// The sign of `x` on the two sides: left, then right.
pub const SIDES: [f32; 2] = [1.0, -1.0];

impl Bone {
    /// The bone it hangs on; the hips on none.
    pub fn parent(self) -> Option<Self> {
        (self != Self::Hips).then(|| ALL[JOINTS[self as usize].0])
    }

    /// The same bone of the other side; one in the middle is its own.
    pub fn mirrored(self) -> Self {
        let other = |sides: &[&[Self]; 2]| {
            let [left, right] = sides;
            let find = |from: &[Self], to: &[Self]| Some(to[from.iter().position(|bone| *bone == self)?]);
            find(left, right).or_else(|| find(right, left))
        };
        other(&[&LEGS[0], &LEGS[1]])
            .or_else(|| other(&[&ARMS[0], &ARMS[1]]))
            .unwrap_or(self)
    }
}

/// The measures of a person: where the joints are when they stand straight, with the arms and the legs hanging down, and how
/// they stand and sit when nothing else is asked of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Build {
    /// By [`Bone`], in the frame of the person.
    pub joints: [Vec3; BONES],
    /// How far behind the ankle the heel touches the floor, metres.
    pub heel: f32,
    /// How far ahead of the joint of the toes their tips are, metres.
    pub tips: f32,
    /// How they stand.
    pub stand: Pose,
    /// How they sit; the hips are put over the seat afterwards.
    pub sit: Pose,
    /// How high the hips are over the seat, metres.
    pub over_seat: f32,
}

impl Default for Build {
    /// The simple person made in code.
    fn default() -> Self {
        let (mut stand, mut sit) = (Pose::default(), Pose::default());
        for (side, [arm, forearm, _]) in SIDES.into_iter().zip(ARMS) {
            stand
                .turn(arm, 0.04, 0.0, 0.07 * side)
                .turn(forearm, -0.18, 0.0, 0.0);
            sit.turn(arm, -0.50, 0.0, 0.10 * side)
                .turn(forearm, -0.75, 0.0, -0.12 * side);
        }
        for (side, [thigh, shin, ..]) in SIDES.into_iter().zip(LEGS) {
            stand.turn(thigh, 0.0, 0.08 * side, 0.03 * side);
            sit.turn(thigh, -1.50, 0.10 * side, 0.0)
                .turn(shin, 1.48, 0.0, 0.0);
        }
        stand
            .turn(Bone::Spine, 0.02, 0.0, 0.0)
            .turn(Bone::Chest, 0.02, 0.0, 0.0)
            .turn(Bone::Neck, -0.04, 0.0, 0.0);
        sit.turn(Bone::Spine, 0.05, 0.0, 0.0)
            .turn(Bone::Chest, 0.05, 0.0, 0.0)
            .turn(Bone::Head, -0.08, 0.0, 0.0);
        let mut build = Self {
            joints: JOINTS.map(|(_, joint)| joint),
            heel: 0.06,
            tips: 0.07,
            stand,
            sit,
            over_seat: 0.10,
        };
        stand.ground(&build);
        build.stand = stand;
        build
    }
}

impl Build {
    /// Where the joint of a bone is when the person stands straight.
    pub fn joint(&self, bone: Bone) -> Vec3 {
        self.joints[bone as usize]
    }

    /// From the joint of the bone it hangs on to its own.
    pub fn offset(&self, bone: Bone) -> Vec3 {
        self.joint(bone) - bone.parent().map_or(Vec3::ZERO, |parent| self.joint(parent))
    }

    /// How long a thigh and a shin are.
    pub fn lengths(&self, leg: usize) -> [f32; 2] {
        let [_, shin, foot, _] = LEGS[leg];
        [shin, foot].map(|bone| self.offset(bone).length())
    }

    /// How long a leg is from the hip to the ankle.
    pub fn leg(&self, leg: usize) -> f32 {
        let [thigh, shin] = self.lengths(leg);
        thigh + shin
    }

    /// How high the ankle is over the sole.
    pub fn ankle(&self, leg: usize) -> f32 {
        self.joint(LEGS[leg][2]).y
    }

    /// Where a foot touches the floor: the heel and the ball from the ankle, in the frame of the foot, and the tips of the toes from
    /// their joint, in that of the toes.
    pub fn sole(&self, leg: usize) -> [Vec3; 3] {
        let [_, _, foot, toes] = LEGS[leg];
        let (ankle, ball) = (self.joint(foot), self.joint(toes));
        [
            Vec3::new(0.0, -ankle.y, -self.heel),
            Vec3::new(ball.x - ankle.x, -ankle.y, ball.z - ankle.z),
            Vec3::new(0.0, -ball.y, self.tips),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bone_hangs_on_an_earlier_one_and_has_its_like_on_the_other_side() {
        let build = Build::default();
        for (index, bone) in ALL.into_iter().enumerate() {
            assert_eq!(bone as usize, index);
            assert!(
                bone.parent()
                    .map_or(index == 0, |parent| (parent as usize) < index)
            );
            assert_eq!(bone.mirrored().mirrored(), bone);
            let (own, other) = (build.joint(bone), build.joint(bone.mirrored()));
            assert!((own * Vec3::new(-1.0, 1.0, 1.0)).abs_diff_eq(other, 1e-6));
        }
        assert_eq!(Bone::ToesLeft.mirrored(), Bone::ToesRight);
        assert_eq!(Bone::Head.mirrored(), Bone::Head);
    }

    #[test]
    fn a_foot_touches_the_floor_with_the_heel_the_ball_and_the_tips() {
        let build = Build::default();
        for (leg, [_, _, foot, toes]) in LEGS.into_iter().enumerate() {
            let [heel, ball, tips] = build.sole(leg);
            assert!((build.joint(foot) + heel).y.abs() < 1e-6);
            assert!((build.joint(foot) + ball).y.abs() < 1e-6);
            assert!((build.joint(toes) + tips).y.abs() < 1e-6);
            assert!(heel.z < 0.0 && ball.z > 0.0 && tips.z > 0.0);
        }
    }
}
