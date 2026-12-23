// SPDX-License-Identifier: MPL-2.0
//! The bones of a person.
//!
//! The frame of a person has `x` to their left, `y` up and `z` ahead, with the origin on the floor between the feet. Every bone
//! hangs on another one; at rest all of them are unturned, the person standing straight with the arms down.

use glam::{Affine3A, Quat, Vec3};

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
}

/// How many bones there are.
pub const BONES: usize = 17;

/// The bone each one hangs on, by number, and where its joint is at rest.
const JOINTS: [(usize, Vec3); BONES] = [
    (0, Vec3::new(0.0, 0.95, 0.0)),
    (0, Vec3::new(0.0, 1.07, 0.0)),
    (1, Vec3::new(0.0, 1.24, -0.01)),
    (2, Vec3::new(0.0, 1.48, -0.01)),
    (3, Vec3::new(0.0, 1.56, 0.0)),
    (2, Vec3::new(0.185, 1.42, -0.01)),
    (5, Vec3::new(0.215, 1.14, -0.01)),
    (6, Vec3::new(0.225, 0.89, 0.01)),
    (2, Vec3::new(-0.185, 1.42, -0.01)),
    (8, Vec3::new(-0.215, 1.14, -0.01)),
    (9, Vec3::new(-0.225, 0.89, 0.01)),
    (0, Vec3::new(0.095, 0.92, 0.0)),
    (11, Vec3::new(0.10, 0.50, 0.01)),
    (12, Vec3::new(0.105, 0.09, -0.01)),
    (0, Vec3::new(-0.095, 0.92, 0.0)),
    (14, Vec3::new(-0.10, 0.50, 0.01)),
    (15, Vec3::new(-0.105, 0.09, -0.01)),
];

/// Where the soles touch the floor, from the joint of the foot: the heel and the toes.
const SOLE: [Vec3; 2] = [Vec3::new(0.0, -0.09, -0.06), Vec3::new(0.0, -0.09, 0.17)];

impl Bone {
    /// Where its joint is when the person stands straight.
    pub fn joint(self) -> Vec3 {
        JOINTS[self as usize].1
    }
}

/// How a person holds themselves: the turn of each bone against the one it hangs on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// By [`Bone`].
    pub turns: [Quat; BONES],
    /// Where the hips are moved to from their place at rest, metres.
    pub hips: Vec3,
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            turns: [Quat::IDENTITY; BONES],
            hips: Vec3::ZERO,
        }
    }
}

impl Pose {
    /// Turns a bone, about its own axes: `x` first (a hanging limb goes back), then `z`, then `y`.
    pub fn turn(&mut self, bone: Bone, x: f32, y: f32, z: f32) -> &mut Self {
        self.turns[bone as usize] =
            Quat::from_rotation_y(y) * Quat::from_rotation_z(z) * Quat::from_rotation_x(x);
        self
    }

    /// Turns a bone further than it is.
    pub fn add(&mut self, bone: Bone, x: f32, y: f32, z: f32) -> &mut Self {
        let turn = Quat::from_rotation_y(y) * Quat::from_rotation_z(z) * Quat::from_rotation_x(x);
        self.turns[bone as usize] = (turn * self.turns[bone as usize]).normalize();
        self
    }

    /// The pose between this one and another: 0 is this one, 1 the other.
    pub fn blend(&self, other: &Self, share: f32) -> Self {
        let share = if share.is_finite() {
            share.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut turns = self.turns;
        for (turn, other) in turns.iter_mut().zip(other.turns) {
            // the shorter way round; lerp goes there already
            *turn = turn.lerp(other, share).normalize();
        }
        Self {
            turns,
            hips: self.hips.lerp(other.hips, share),
        }
    }

    /// The same, for the bones `of` picks alone.
    pub fn blend_some(&self, other: &Self, share: f32, of: impl Fn(Bone) -> bool) -> Self {
        let blended = self.blend(other, share);
        let mut result = *self;
        for bone in ALL {
            if of(bone) {
                result.turns[bone as usize] = blended.turns[bone as usize];
            }
        }
        result
    }

    /// Places of the bones in the frame of the person.
    pub fn places(&self) -> [Affine3A; BONES] {
        let mut places = [Affine3A::IDENTITY; BONES];
        for (index, (parent, joint)) in JOINTS.into_iter().enumerate() {
            places[index] = if index == 0 {
                Affine3A::from_rotation_translation(self.turns[0], joint + self.hips)
            } else {
                let offset = joint - JOINTS[parent].1;
                places[parent] * Affine3A::from_rotation_translation(self.turns[index], offset)
            };
        }
        places
    }

    /// What moves the skin from its place at rest: one transform for each bone.
    pub fn skinning(&self) -> [Affine3A; BONES] {
        let mut places = self.places();
        for (place, (_, joint)) in places.iter_mut().zip(JOINTS) {
            *place *= Affine3A::from_translation(-joint);
        }
        places
    }

    /// Height of the lower sole over the floor.
    pub fn sole_height(&self) -> f32 {
        let places = self.places();
        [Bone::FootLeft, Bone::FootRight]
            .into_iter()
            .flat_map(|foot| SOLE.map(|point| places[foot as usize].transform_point3(point).y))
            .fold(f32::INFINITY, f32::min)
    }

    /// Moves the hips so that the lower foot is on the floor.
    pub fn ground(&mut self) -> &mut Self {
        self.hips.y -= self.sole_height();
        self
    }
}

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
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_rest_nothing_moves() {
        for transform in Pose::default().skinning() {
            assert!(transform.abs_diff_eq(Affine3A::IDENTITY, 1e-6));
        }
        assert!(Pose::default().sole_height().abs() < 1e-6);
        for (index, bone) in ALL.into_iter().enumerate() {
            assert_eq!(bone as usize, index);
            assert!(
                index == 0 || JOINTS[index].0 < index,
                "a bone comes after the one it hangs on"
            );
        }
    }

    #[test]
    fn a_bent_knee_takes_the_foot_with_it() {
        let mut pose = Pose::default();
        pose.turn(Bone::ShinLeft, 90_f32.to_radians(), 0.0, 0.0);
        let foot = pose.places()[Bone::FootLeft as usize].translation;
        assert!(foot.z < -0.3, "the shin goes back: {foot}");
        assert!((foot.y - 0.50).abs() < 0.05, "{foot}");
        let other = pose.places()[Bone::FootRight as usize].translation;
        assert!((other.y - 0.09).abs() < 1e-5);
    }

    #[test]
    fn blending_goes_from_one_to_the_other() {
        let mut bent = Pose::default();
        bent.turn(Bone::ArmLeft, 1.0, 0.0, 0.0);
        bent.hips.y = -0.2;
        let half = Pose::default().blend(&bent, 0.5);
        assert!((half.hips.y + 0.1).abs() < 1e-6);
        assert!((half.turns[Bone::ArmLeft as usize].to_axis_angle().1 - 0.5).abs() < 1e-3);
        assert_eq!(Pose::default().blend(&bent, f32::NAN), Pose::default());
        let some = Pose::default().blend_some(&bent, 1.0, |bone| bone == Bone::Head);
        assert_eq!(some, Pose::default());
    }

    #[test]
    fn the_feet_find_the_floor() {
        let mut squat = Pose::default();
        for (thigh, shin, foot) in [
            (Bone::ThighLeft, Bone::ShinLeft, Bone::FootLeft),
            (Bone::ThighRight, Bone::ShinRight, Bone::FootRight),
        ] {
            squat
                .turn(thigh, -1.0, 0.0, 0.0)
                .turn(shin, 1.8, 0.0, 0.0)
                .turn(foot, -0.8, 0.0, 0.0);
        }
        squat.ground();
        assert!(squat.sole_height().abs() < 1e-5);
        assert!(squat.hips.y < -0.1);
    }
}
