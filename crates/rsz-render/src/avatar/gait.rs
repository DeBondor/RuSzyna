// SPDX-License-Identifier: MPL-2.0
//! Walking and running, worked out from the feet.
//!
//! A foot which stands on the floor stays where it is while the body goes over it, so it goes back under the body exactly as fast as
//! the person goes ahead: nothing slides at any speed. The heel comes down first, the foot lies flat, the heel lifts while the toes
//! stay down, and the leg swings ahead again. The knees follow from where the hip and the foot are, see [`Pose::reach`]; the
//! hips, the shoulders and the arms go with the steps as they do in people. The times of the steps, the angles of the feet and
//! how far the hips go up, down and aside are those measured in healthy walkers and runners.

use std::f32::consts::TAU;

use glam::{Quat, Vec2, Vec3};

use super::pose::{Joint, Pose, turned};
use super::skeleton::{ARMS, Bone, Build, LEGS, SIDES};

/// Where a foot is wanted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Foot {
    /// The ankle, in the frame of the person.
    pub ankle: Vec3,
    /// How the foot lies in that frame.
    pub turn: Quat,
    /// How far the toes are bent up against it, radians.
    pub toes: f32,
    /// How much the person stands on it, 0 to 1: the hips come down for a foot which stands, and not for one in the air.
    pub bears: f32,
}

/// The body above two feet which know where they want to be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stance {
    /// The hips, the trunk and the arms; the legs in it mean nothing yet.
    pub body: Pose,
    /// Left, then right.
    pub feet: [Foot; 2],
}

/// How somebody goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Steps {
    /// Where in a pair of steps they are: at 0 the left foot comes down ahead, at a half the right one.
    pub phase: f32,
    /// The way of a pair of steps, metres to the left and ahead.
    pub way: Vec2,
    /// Metres up for a metre ahead.
    pub slope: f32,
}

/// The way of a pair of steps the angles below belong to, metres.
const WALK_WAY: f32 = 1.45;
const RUN_WAY: f32 = 2.7;

impl Stance {
    /// The one a pose has already.
    pub fn of(pose: &Pose, build: &Build) -> Self {
        let places = pose.places(build);
        Self {
            body: *pose,
            feet: LEGS.map(|[_, _, foot, toes]| Foot {
                ankle: places[foot as usize].translation.into(),
                turn: pose.whole_turn(foot),
                toes: -pose.turns[toes as usize].to_euler(glam::EulerRot::XYZ).0,
                bears: 1.0,
            }),
        }
    }

    /// Between this one and another: 0 is this one.
    pub fn blend(&self, other: &Self, share: f32) -> Self {
        let share = super::pose::share(share);
        let [left, right] = [0, 1].map(|leg| {
            let (from, to) = (self.feet[leg], other.feet[leg]);
            Foot {
                ankle: from.ankle.lerp(to.ankle, share),
                turn: from.turn.lerp(to.turn, share).normalize(),
                toes: from.toes + (to.toes - from.toes) * share,
                bears: from.bears + (to.bears - from.bears) * share,
            }
        });
        Self {
            body: self.body.blend(&other.body, share),
            feet: [left, right],
        }
    }

    /// The pose with the legs bent so that the feet are where they want to be. Hips too high for that come down.
    pub fn settle(&self, build: &Build) -> Pose {
        let mut pose = self.body;
        let hips = pose.places(build)[Bone::Hips as usize];
        let mut over = 0.0_f32;
        for (leg, [thigh, ..]) in LEGS.into_iter().enumerate() {
            let joint: Vec3 = hips.transform_point3(build.offset(thigh));
            let ankle = self.feet[leg].ankle;
            let aside = (joint - ankle) * Vec3::new(1.0, 0.0, 1.0);
            let reach = build.leg(leg) * 0.998;
            let high = (reach * reach - aside.length_squared()).max(0.0).sqrt();
            over = over.max((joint.y - ankle.y - high) * self.feet[leg].bears);
        }
        pose.hips.y -= over;
        for (leg, [thigh, shin, foot, toes]) in LEGS.into_iter().enumerate() {
            let wanted = self.feet[leg];
            // the knee goes where the foot points, for the most part
            let hips = pose.turns[0] * Vec3::X;
            let hinge = hips.lerp(wanted.turn * Vec3::X, 0.6);
            pose.reach(build, [thigh, shin, foot], wanted.ankle, hinge, Joint::Knee);
            pose.lay(foot, wanted.turn);
            pose.turn(toes, -wanted.toes, 0.0, 0.0);
        }
        pose
    }
}

/// A leg seen from the side, against the point under the hips: how far ahead and up the ankle is, how far the toes point down, and
/// how far they are bent up against the foot.
#[derive(Clone, Copy, Debug)]
struct Side {
    ahead: f32,
    up: f32,
    down: f32,
    toes: f32,
}

/// What walking and running have of their own: how people do it whose steps were measured. Angles are in degrees.
struct Kind {
    /// The share of a pair of steps a foot stands on the floor.
    stands: f32,
    /// How far ahead of the hips the middle of the way on the floor is, in ways of a pair of steps.
    middle: f32,
    /// How much of the speed of the floor a foot in the air has as it leaves and comes down, 0 to 1.
    follows: f32,
    /// How far the foot points down, from when it comes down to when it leaves the floor.
    stand: &'static [f32],
    /// Thigh ahead, knee bent and foot pointing down, from when the foot leaves the floor to when it comes down again.
    swing: [&'static [f32]; 3],
}

const WALK: Kind = Kind {
    stands: 0.61,
    middle: -0.055,
    follows: 1.0,
    stand: &[-20.0, -5.0, 0.0, 0.0, 0.0, 0.0, 1.5, 6.0, 14.0, 26.0, 43.0, 61.0],
    swing: [
        &[-2.0, 6.0, 13.0, 18.0, 21.0, 22.5, 22.0, 21.0, 20.0],
        &[36.0, 52.0, 62.0, 63.0, 55.0, 41.0, 23.0, 9.0, 4.0],
        &[61.0, 66.0, 60.0, 49.0, 35.0, 18.0, 1.0, -13.0, -20.0],
    ],
};

const RUN: Kind = Kind {
    stands: 0.28,
    middle: -0.035,
    follows: 0.35,
    stand: &[-8.0, 0.0, 0.0, 2.0, 12.0, 34.0, 62.0],
    swing: [
        &[-12.0, -8.0, 2.0, 16.0, 30.0, 41.0, 47.0, 48.0, 44.0, 38.0, 33.0],
        &[22.0, 44.0, 72.0, 95.0, 106.0, 102.0, 85.0, 60.0, 37.0, 21.0, 15.0],
        &[62.0, 74.0, 84.0, 86.0, 78.0, 61.0, 39.0, 14.0, -4.0, -10.0, -8.0],
    ],
};
/// The toes of a foot which rolls off bend this far; then the foot goes up from their tips.
const TOES_BEND: f32 = 0.55;

/// Goes from 0 to 1 between two values, without a jolt at the ends.
fn ease(from: f32, to: f32, value: f32) -> f32 {
    let share = ((value - from) / (to - from)).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// From one value to another with the slopes told at the ends, at a share of the way.
fn between(from: f32, to: f32, leaves: f32, comes: f32, share: f32) -> f32 {
    let (two, three) = (share * share, share * share * share);
    from * (2.0 * three - 3.0 * two + 1.0)
        + leaves * (three - 2.0 * two + share)
        + to * (3.0 * two - 2.0 * three)
        + comes * (three - two)
}

/// A smooth curve through values at equal distances, at a share of its length.
fn along(values: &[f32], share: f32) -> f32 {
    let last = values.len() - 1;
    let place = share.clamp(0.0, 1.0) * last as f32;
    let piece = (place as usize).min(last - 1);
    let slope = |index: usize| match index {
        0 => values[1] - values[0],
        index if index == last => values[last] - values[last - 1],
        index => 0.5 * (values[index + 1] - values[index - 1]),
    };
    between(
        values[piece],
        values[piece + 1],
        slope(piece),
        slope(piece + 1),
        place - piece as f32,
    )
}

/// The ankle of a foot on the floor which is turned over its heel or its toes, from the place it has while it lies flat at `flat`.
fn rolls(sole: &[Vec3; 3], flat: f32, down: f32) -> Side {
    let [heel, ball, tips] = *sole;
    let toes = down.clamp(0.0, TOES_BEND);
    let ankle = if down < 0.0 {
        Vec3::Z * heel.z - Quat::from_rotation_x(down) * heel
    } else {
        // the toes lie on the floor until they are bent as far as they go
        let joint = Vec3::Z * (ball.z + tips.z) - Quat::from_rotation_x(down - toes) * tips;
        joint - Quat::from_rotation_x(down) * (ball - Vec3::Y * tips.y)
    };
    Side {
        ahead: flat + ankle.z,
        up: ankle.y,
        down,
        toes,
    }
}

/// The legs of somebody at a gait, from the side.
struct Legs<'a> {
    kind: &'a Kind,
    build: &'a Build,
    /// The way of a pair of steps, metres, and how long that is against an ordinary one.
    long: f32,
    full: f32,
    /// How high the joints of the hips are at a time of the left foot.
    hips: &'a dyn Fn(f32) -> f32,
}

impl Legs<'_> {
    /// A foot on the floor, or as if the floor went on.
    fn standing(&self, leg: usize, time: f32) -> Side {
        let kind = self.kind;
        let down = along(kind.stand, time / kind.stands).to_radians() * self.full.min(1.1);
        let flat = kind.middle * self.long + self.long * (0.5 * kind.stands - time);
        rolls(&self.build.sole(leg), flat, down)
    }

    /// A foot in the air as people carry it whose steps were measured.
    fn swinging(&self, leg: usize, time: f32) -> Side {
        let share = (time - self.kind.stands) / (1.0 - self.kind.stands);
        // whoever only turns on the spot lifts the feet as well
        let bent = 0.75 + 0.25 * self.full.min(1.0);
        let [thigh, knee, down] = self.kind.swing.map(|values| along(values, share).to_radians());
        let (thigh, knee) = (thigh * bent, knee * bent);
        let long = self.build.lengths(leg);
        let height = (self.hips)(time + 0.5 * leg as f32);
        Side {
            ahead: long[0] * thigh.sin() + long[1] * (thigh - knee).sin(),
            up: height - long[0] * thigh.cos() - long[1] * (thigh - knee).cos(),
            down: down * self.full.min(1.1),
            toes: 0.0,
        }
    }

    /// Where a foot is at a time of its own pair of steps, 0 being when it comes down.
    fn at(&self, leg: usize, time: f32) -> Side {
        let time = time.rem_euclid(1.0);
        let stands = self.kind.stands;
        if time < stands {
            return self.standing(leg, time);
        }
        let swings = 1.0 - stands;
        let share = (time - stands) / swings;
        let own = self.swinging(leg, time);
        // the way in the air begins and ends where the floor has the foot, and as fast
        let step = 0.004;
        let off = |time: f32, floor: f32| {
            let (floor, own) = (self.standing(leg, floor), self.swinging(leg, time));
            [floor.ahead - own.ahead, floor.up - own.up, floor.down - own.down]
        };
        let (from, before) = (off(stands, stands), off(stands - step, stands - step));
        let (to, after) = (off(1.0, 0.0), off(1.0 + step, step));
        let mend = |of: usize| {
            let rate = swings / step * self.kind.follows;
            let leaves = (from[of] - before[of]) * rate;
            let comes = (after[of] - to[of]) * rate;
            between(from[of], to[of], leaves, comes, share)
        };
        let toes = self.standing(leg, stands).toes;
        Side {
            ahead: own.ahead + mend(0),
            up: own.up + mend(1),
            down: own.down + mend(2),
            toes: toes * (1.0 - ease(0.0, 0.5, share))
                + 0.12 * self.full * ease(0.3, 0.8, share) * (1.0 - ease(0.85, 1.0, share)),
        }
    }

    /// Both feet at a phase, `wide` from the middle.
    fn feet(&self, steps: &Steps, wide: f32) -> [Foot; 2] {
        let way = steps.way.try_normalize().unwrap_or(Vec2::Y);
        let slope = steps.slope;
        let stands = self.kind.stands;
        // the foot lies on a slope, but stays level on stairs
        let tilt = -slope.atan() * (1.0 - ease(0.25, 0.45, slope.abs()));
        [0, 1].map(|leg| {
            let side = SIDES[leg];
            let time = (steps.phase + 0.5 * leg as f32).rem_euclid(1.0);
            let at = self.at(leg, time);
            // on the way aside the foot doesn't roll over its heel
            let rolled = way.y.abs();
            let flat = if time < stands {
                self.kind.middle * self.long + self.long * (0.5 * stands - time)
            } else {
                at.ahead
            };
            let swing = ((time - stands) / (1.0 - stands)).max(0.0);
            let lifted = 0.22 * slope.abs().min(0.8) * (swing * TAU * 0.5).sin();
            let up = if time < stands {
                let level = -self.build.sole(leg)[1].y;
                level + (at.up - level) * rolled
            } else {
                at.up
            };
            Foot {
                ankle: Vec3::new(
                    side * wide + way.x * (flat + (at.ahead - flat) * rolled),
                    up + slope * (way.y * at.ahead) + lifted,
                    way.y * (flat + (at.ahead - flat) * rolled),
                ),
                turn: turned(at.down * rolled + tilt, 0.10 * side, 0.0),
                toes: at.toes * rolled,
                bears: 1.0 - ease(0.0, 0.10, swing) * (1.0 - ease(0.97, 1.0, swing)),
            }
        })
    }
}

/// How high the joints of the hips are over a foot when its knee is bent by an angle in degrees.
fn hips_over(build: &Build, foot: &Side, knee: f32) -> f32 {
    let [thigh, shin] = build.lengths(0);
    let long = thigh * thigh + shin * shin + 2.0 * thigh * shin * knee.to_radians().cos();
    foot.up + (long - foot.ahead * foot.ahead).max(0.0).sqrt()
}

/// Walking at a phase of a pair of steps.
pub fn walk(build: &Build, steps: &Steps) -> Stance {
    let long = steps.way.length();
    let full = (long / WALK_WAY).clamp(0.0, 1.15);
    let mut legs = Legs {
        kind: &WALK,
        build,
        long,
        full,
        hips: &|_| 0.0,
    };
    // lowest just after a foot came down, highest while the other one swings past it
    const LOW_AT: f32 = 0.05;
    let low = hips_over(build, &legs.standing(0, LOW_AT), 9.0);
    let high = hips_over(build, &legs.standing(0, LOW_AT + 0.25), 8.0);
    let height = |time: f32| 0.5 * (low + high) - 0.5 * (high - low) * (2.0 * (time - LOW_AT) * TAU).cos();
    legs.hips = &height;
    let feet = legs.feet(steps, 0.075);
    let time = steps.phase * TAU;
    let bob = (2.0 * (steps.phase - LOW_AT) * TAU).cos();
    let mut body = Pose {
        hips: Vec3::new(
            0.022 * (time - 0.06 * TAU).sin() * full.max(0.4),
            height(steps.phase) - build.joint(Bone::ThighLeft).y,
            0.0,
        ),
        ..Pose::default()
    };
    let ahead = steps.way.y.signum();
    let twist = time.cos() * full * ahead;
    body.turn(
        Bone::Hips,
        0.03 + 0.04 * steps.slope.max(0.0),
        -0.10 * twist,
        0.045 * (time - 0.04 * TAU).sin() * full,
    );
    trunk(
        &mut body,
        turned(
            0.055 + 0.20 * steps.slope.clamp(-0.4, 1.0) + 0.008 * bob,
            0.09 * twist,
            -0.012 * time.sin() * full,
        ),
    );
    for (arm, [upper, forearm, hand]) in ARMS.into_iter().enumerate() {
        let side = SIDES[arm];
        // the arm goes against the leg of its side, a little later
        let swing = (time - 0.03 * TAU).cos() * side * ahead * full;
        body.turn(upper, 0.03 + 0.31 * swing, -0.14 * side, 0.10 * side)
            .turn(forearm, -0.25 + 0.14 * swing, 0.0, 0.0)
            .turn(hand, 0.10 + 0.05 * swing, -0.35 * side, 0.0);
    }
    Stance { body, feet }
}

/// Running at a phase of a pair of steps. Between the steps no foot is on the ground.
pub fn run(build: &Build, steps: &Steps) -> Stance {
    let long = steps.way.length();
    let full = (long / RUN_WAY).clamp(0.0, 1.2);
    let mut legs = Legs {
        kind: &RUN,
        build,
        long,
        full,
        hips: &|_| 0.0,
    };
    // lowest in the middle of a stand, highest in the flight after it
    const LOW_AT: f32 = 0.14;
    let low = hips_over(build, &legs.standing(0, LOW_AT), 15.0 + 32.0 * full.min(1.0));
    let rises = 0.055 * full.min(1.0);
    let height = |time: f32| low + 0.5 * rises - 0.5 * rises * (2.0 * (time - LOW_AT) * TAU).cos();
    legs.hips = &height;
    let feet = legs.feet(steps, 0.055);
    let time = steps.phase * TAU;
    let mut body = Pose {
        hips: Vec3::new(
            0.012 * (time - 0.17 * TAU).cos(),
            height(steps.phase) - build.joint(Bone::ThighLeft).y,
            0.0,
        ),
        ..Pose::default()
    };
    let ahead = steps.way.y.signum();
    let twist = (time - 0.02 * TAU).cos() * full * ahead;
    body.turn(
        Bone::Hips,
        0.10,
        -0.13 * twist,
        0.05 * (time - 0.17 * TAU).cos() * full,
    );
    trunk(
        &mut body,
        turned(
            0.15 * full + 0.20 * steps.slope.clamp(-0.4, 1.0),
            0.15 * twist,
            0.0,
        ),
    );
    for (arm, [upper, forearm, hand]) in ARMS.into_iter().enumerate() {
        let side = SIDES[arm];
        let swing = (time - 0.03 * TAU).cos() * side * ahead * full;
        body.turn(upper, 0.18 + 0.62 * swing, -0.30 * side, 0.16 * side)
            .turn(forearm, -1.50 + 0.28 * swing, 0.0, 0.0)
            .turn(hand, 0.10, -0.20 * side, 0.0);
    }
    Stance { body, feet }
}

/// Bends the trunk so that the chest lies in the frame of the person as told; the waist takes a half of the way from the hips.
pub fn trunk(pose: &mut Pose, chest: Quat) {
    let hips = pose.turns[0];
    pose.lay(Bone::Spine, hips.lerp(chest, 0.5).normalize());
    pose.lay(Bone::Chest, chest);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUND: usize = 200;

    fn steps(phase: f32, long: f32) -> Steps {
        Steps {
            phase,
            way: Vec2::new(0.0, long),
            slope: 0.0,
        }
    }

    /// How far a knee is bent, radians.
    fn knee(pose: &Pose, leg: usize) -> f32 {
        pose.turns[LEGS[leg][1] as usize].to_axis_angle().1
    }

    #[test]
    fn a_foot_on_the_floor_stays_where_it_is() {
        let build = Build::default();
        for long in [0.9, 1.3, 1.6] {
            for index in 0..(ROUND * 3 / 5) {
                let phase = index as f32 / ROUND as f32;
                let sole = build.sole(0);
                // the heel at first, then the tips of the toes
                let (bone, pivot) = if phase < 0.12 {
                    (Bone::FootLeft, sole[0])
                } else {
                    (Bone::ToesLeft, sole[2])
                };
                let at = |phase: f32| {
                    let pose = walk(&build, &steps(phase, long)).settle(&build);
                    let foot = pose.places(&build)[bone as usize];
                    // the point it stands on, in the world: the person has gone ahead meanwhile
                    foot.transform_point3(pivot) + Vec3::Z * long * phase
                };
                let (now, next) = (at(phase), at(phase + 1.0 / ROUND as f32));
                let slid = now.distance(next);
                assert!(slid < 0.006, "{slid} m at {phase} of {long}");
                assert!(now.y.abs() < 0.006, "{now} at {phase} of {long}");
            }
        }
    }

    #[test]
    fn nothing_goes_through_the_floor_and_nothing_jumps() {
        let build = Build::default();
        type Way = fn(&Build, &Steps) -> Stance;
        for (gait, long) in [
            (walk as Way, 0.4),
            (walk as Way, 1.45),
            (run as Way, 2.0),
            (run as Way, 2.9),
        ] {
            let pose = |index: usize| gait(&build, &steps(index as f32 / ROUND as f32, long)).settle(&build);
            for index in 0..ROUND {
                let (now, next) = (pose(index), pose(index + 1));
                assert!(
                    now.sole_height(&build) > -0.02,
                    "{} at {index} of {long}",
                    now.sole_height(&build)
                );
                let (now, next) = (now.places(&build), next.places(&build));
                for (one, other) in now.iter().zip(next) {
                    let way = one.translation.distance(other.translation);
                    assert!(way < 0.055 * long.max(1.0), "{way} m at {index} of {long}");
                }
            }
        }
    }

    #[test]
    fn a_walker_bends_the_knees_as_people_do() {
        let build = Build::default();
        let bent = |phase: f32| knee(&walk(&build, &steps(phase, 1.45)).settle(&build), 0).to_degrees();
        assert!(bent(0.0) < 15.0, "straight as the heel comes down: {}", bent(0.0));
        assert!(
            (8.0..30.0).contains(&bent(0.12)),
            "gives a little: {}",
            bent(0.12)
        );
        assert!(
            bent(0.35) < 15.0,
            "straight while the other leg goes past: {}",
            bent(0.35)
        );
        let most = (62..95).map(|part| bent(part as f32 / 100.0)).fold(0.0, f32::max);
        assert!((50.0..75.0).contains(&most), "swings bent: {most}");
        // the hips go up and down by some centimetres
        let heights: Vec<f32> = (0..50)
            .map(|index| {
                walk(&build, &steps(index as f32 / 50.0, 1.45))
                    .settle(&build)
                    .hips
                    .y
            })
            .collect();
        let (low, high) = heights
            .iter()
            .fold((f32::MAX, f32::MIN), |(low, high), &y| (low.min(y), high.max(y)));
        assert!((0.02..0.065).contains(&(high - low)), "{low} to {high}");
    }

    #[test]
    fn a_runner_leaves_the_ground_and_kicks_the_heels_up() {
        let build = Build::default();
        let poses: Vec<Pose> = (0..100)
            .map(|index| run(&build, &steps(index as f32 / 100.0, 2.7)).settle(&build))
            .collect();
        let highest = poses
            .iter()
            .map(|pose| pose.sole_height(&build))
            .fold(0.0, f32::max);
        assert!((0.02..0.15).contains(&highest), "{highest}");
        let most = poses
            .iter()
            .map(|pose| knee(pose, 0).to_degrees())
            .fold(0.0, f32::max);
        assert!((85.0..135.0).contains(&most), "{most}");
    }

    #[test]
    fn the_arms_go_against_the_legs_and_the_sides_change_after_a_step() {
        let build = Build::default();
        for (gait, long) in [(walk as fn(&Build, &Steps) -> Stance, 1.45), (run, 2.7)] {
            let at = |phase: f32, bone: Bone| -> Vec3 {
                let pose = gait(&build, &steps(phase, long)).settle(&build);
                pose.places(&build)[bone as usize].translation.into()
            };
            assert!(at(0.0, Bone::FootLeft).z > at(0.0, Bone::FootRight).z);
            assert!(at(0.0, Bone::HandLeft).z < at(0.0, Bone::HandRight).z);
            let mirror = Vec3::new(-1.0, 1.0, 1.0);
            for bone in [Bone::FootLeft, Bone::HandLeft, Bone::ShinLeft] {
                let (one, other) = (at(0.3, bone), at(0.8, bone.mirrored()) * mirror);
                assert!(one.distance(other) < 1e-3, "{bone:?}: {one} {other}");
            }
        }
    }

    #[test]
    fn who_turns_on_the_spot_lifts_the_feet_and_stays() {
        let build = Build::default();
        let mut highest = 0.0_f32;
        for index in 0..50 {
            let stance = walk(&build, &steps(index as f32 / 50.0, 0.0));
            for foot in stance.feet {
                assert!(foot.ankle.z.abs() < 0.06, "{}", foot.ankle);
                highest = highest.max(foot.ankle.y - build.ankle(0));
            }
        }
        assert!((0.03..0.12).contains(&highest), "{highest}");
    }
}
