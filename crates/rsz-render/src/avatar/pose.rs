// SPDX-License-Identifier: MPL-2.0
//! How a person holds themselves: the turns of the bones, and limbs which reach for a place.

use std::f32::consts::PI;

use glam::{Affine3A, Mat3, Quat, Vec3};

use super::skeleton::{ALL, BONES, Bone, Build, LEGS};

/// A knee or an elbow is never quite straight, or it would jump as it begins to bend.
const STRAIGHT: f32 = 0.998;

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

/// A turn about `x` first (a hanging limb goes back), then about `z`, then about `y`.
pub fn turned(x: f32, y: f32, z: f32) -> Quat {
    Quat::from_rotation_y(y) * Quat::from_rotation_z(z) * Quat::from_rotation_x(x)
}

/// A share of 0 to 1; what is no number is 0.
pub(super) fn share(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The angle between two sides of a triangle, opposite the third.
fn angle(one: f32, two: f32, opposite: f32) -> f32 {
    ((one * one + two * two - opposite * opposite) / (2.0 * one * two).max(1e-6))
        .clamp(-1.0, 1.0)
        .acos()
}

/// Which way the joint in the middle of a limb goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joint {
    /// Ahead of the way from one end to the other.
    Knee,
    /// Behind it.
    Elbow,
}

impl Pose {
    /// Turns a bone, about its own axes: see [`turned`].
    pub fn turn(&mut self, bone: Bone, x: f32, y: f32, z: f32) -> &mut Self {
        self.turns[bone as usize] = turned(x, y, z);
        self
    }

    /// Turns a bone further than it is, about the axes of the one it hangs on.
    pub fn add(&mut self, bone: Bone, x: f32, y: f32, z: f32) -> &mut Self {
        self.turns[bone as usize] = (turned(x, y, z) * self.turns[bone as usize]).normalize();
        self
    }

    /// The pose between this one and another: 0 is this one, 1 the other.
    pub fn blend(&self, other: &Self, share: f32) -> Self {
        let share = self::share(share);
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
    pub fn places(&self, build: &Build) -> [Affine3A; BONES] {
        let mut places = [Affine3A::IDENTITY; BONES];
        for bone in ALL {
            let turn = self.turns[bone as usize];
            places[bone as usize] = match bone.parent() {
                None => Affine3A::from_rotation_translation(turn, build.joint(bone) + self.hips),
                Some(parent) => {
                    places[parent as usize] * Affine3A::from_rotation_translation(turn, build.offset(bone))
                }
            };
        }
        places
    }

    /// How a bone is turned in the frame of the person.
    pub fn whole_turn(&self, bone: Bone) -> Quat {
        let mut turn = self.turns[bone as usize];
        let mut above = bone.parent();
        while let Some(bone) = above {
            turn = self.turns[bone as usize] * turn;
            above = bone.parent();
        }
        turn.normalize()
    }

    /// Turns a bone so that it lies in the frame of the person as told, however the others below it are turned.
    pub fn lay(&mut self, bone: Bone, turn: Quat) -> &mut Self {
        let above = bone
            .parent()
            .map_or(Quat::IDENTITY, |parent| self.whole_turn(parent));
        self.turns[bone as usize] = (above.inverse() * turn).normalize();
        self
    }

    /// What moves the skin of somebody made standing straight from its place at rest: one transform for each bone.
    pub fn skinning(&self, build: &Build) -> [Affine3A; BONES] {
        let mut places = self.places(build);
        for (place, joint) in places.iter_mut().zip(build.joints) {
            *place *= Affine3A::from_translation(-joint);
        }
        places
    }

    /// Height of the lower sole over the floor.
    pub fn sole_height(&self, build: &Build) -> f32 {
        let places = self.places(build);
        let mut lowest = f32::INFINITY;
        for (leg, [_, _, foot, toes]) in LEGS.into_iter().enumerate() {
            let [heel, ball, tips] = build.sole(leg);
            for (bone, point) in [(foot, heel), (foot, ball), (toes, tips)] {
                lowest = lowest.min(places[bone as usize].transform_point3(point).y);
            }
        }
        lowest
    }

    /// Moves the hips so that the lower foot is on the floor.
    pub fn ground(&mut self, build: &Build) -> &mut Self {
        self.hips.y -= self.sole_height(build);
        self
    }

    /// Turns the first two bones of a limb so that the joint of the third comes to a place in the frame of the person. `hinge` is
    /// about where the axis of the joint in the middle points, to the left for a leg: the limb bends across it. A place too far away
    /// is reached for with the limb almost straight.
    pub fn reach(&mut self, build: &Build, limb: [Bone; 3], place: Vec3, hinge: Vec3, joint: Joint) {
        let [upper, lower, end] = limb;
        let base = upper
            .parent()
            .map_or(Affine3A::IDENTITY, |bone| self.places(build)[bone as usize]);
        let (one, two) = (build.offset(lower).length(), build.offset(end).length());
        let way = place - base.transform_point3(build.offset(upper));
        let far = way
            .length()
            .clamp((one - two).abs() + 1e-3, (one + two) * STRAIGHT);
        let down = way.try_normalize().unwrap_or(Vec3::NEG_Y);
        let axis = (hinge - down * hinge.dot(down))
            .try_normalize()
            .unwrap_or_else(|| down.any_orthonormal_vector());
        // how far the upper one is away from the straight way to the place, and how far the joint in the middle bends
        let (aside, bend) = (angle(one, far, two), PI - angle(one, two, far));
        let sign = match joint {
            Joint::Knee => -1.0,
            Joint::Elbow => 1.0,
        };
        let down = Quat::from_axis_angle(axis, sign * aside) * down;
        let lies = Quat::from_mat3(&Mat3::from_cols(axis, -down, axis.cross(-down)));
        self.lay(upper, lies);
        self.turn(lower, -sign * bend, 0.0, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_rest_nothing_moves() {
        let build = Build::default();
        for transform in Pose::default().skinning(&build) {
            assert!(transform.abs_diff_eq(Affine3A::IDENTITY, 1e-6));
        }
        assert!(Pose::default().sole_height(&build).abs() < 1e-6);
    }

    #[test]
    fn a_bent_knee_takes_the_foot_with_it() {
        let build = Build::default();
        let mut pose = Pose::default();
        pose.turn(Bone::ShinLeft, 90_f32.to_radians(), 0.0, 0.0);
        let places = pose.places(&build);
        let foot = places[Bone::FootLeft as usize].translation;
        assert!(foot.z < -0.3, "the shin goes back: {foot}");
        assert!((foot.y - 0.50).abs() < 0.05, "{foot}");
        let other = places[Bone::FootRight as usize].translation;
        assert!((other.y - 0.09).abs() < 1e-5);
        let turn = pose.whole_turn(Bone::ToesLeft);
        assert!(turn.angle_between(Quat::from_rotation_x(90_f32.to_radians())) < 1e-3);
        pose.lay(Bone::FootLeft, Quat::IDENTITY);
        assert!(pose.whole_turn(Bone::FootLeft).angle_between(Quat::IDENTITY) < 1e-3);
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
        let build = Build::default();
        let mut squat = Pose::default();
        for [thigh, shin, foot, _] in LEGS {
            squat
                .turn(thigh, -1.0, 0.0, 0.0)
                .turn(shin, 1.8, 0.0, 0.0)
                .turn(foot, -0.8, 0.0, 0.0);
        }
        squat.ground(&build);
        assert!(squat.sole_height(&build).abs() < 1e-5);
        assert!(squat.hips.y < -0.1);
    }

    #[test]
    fn a_limb_reaches_where_it_is_told() {
        let build = Build::default();
        let mut pose = Pose::default();
        pose.turn(Bone::Hips, 0.1, 0.4, -0.05)
            .turn(Bone::Chest, 0.1, 0.0, 0.0);
        let limbs = [
            ([Bone::ThighLeft, Bone::ShinLeft, Bone::FootLeft], Joint::Knee),
            (
                [Bone::ArmRight, Bone::ForearmRight, Bone::HandRight],
                Joint::Elbow,
            ),
        ];
        let places = [
            [
                Vec3::new(0.12, 0.35, 0.25),
                Vec3::new(0.05, 0.20, -0.2),
                Vec3::new(0.3, 0.6, 0.3),
            ],
            [
                Vec3::new(-0.2, 1.1, 0.3),
                Vec3::new(-0.3, 1.7, 0.2),
                Vec3::new(-0.1, 1.0, 0.2),
            ],
        ];
        for ((limb, joint), wanted) in limbs.into_iter().zip(places) {
            for place in wanted {
                pose.reach(&build, limb, place, Vec3::X, joint);
                let [from, middle, there]: [Vec3; 3] =
                    limb.map(|bone| pose.places(&build)[bone as usize].translation.into());
                assert!(there.distance(place) < 1e-3, "{there} for {place}");
                // the knee is ahead of the straight way, the elbow behind it: down for an arm which is stretched ahead
                let out = (middle - from) - (middle - from).project_onto(place - from);
                let turned = (place - from).cross(Vec3::X).dot(out);
                assert!(
                    if joint == Joint::Knee {
                        turned > 0.0
                    } else {
                        turned < 0.0
                    },
                    "{out}"
                );
            }
        }
        // too far: almost straight in that direction
        let [limb, _] = limbs;
        pose.reach(&build, limb.0, Vec3::new(0.0, -5.0, 0.0), Vec3::X, limb.1);
        let places = pose.places(&build);
        let (hip, ankle) = (
            places[Bone::ThighLeft as usize].translation,
            places[Bone::FootLeft as usize].translation,
        );
        assert!((hip.distance(ankle) - build.leg(0)).abs() < 0.01);
    }
}
