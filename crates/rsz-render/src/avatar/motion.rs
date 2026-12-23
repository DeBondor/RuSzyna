// SPDX-License-Identifier: MPL-2.0
//! How a person moves: poses worked out from the time and the phase of the steps, and how they are blended.

use std::f32::consts::{PI, TAU};

use glam::{Vec2, Vec3};

use super::skeleton::{Bone, Pose};

/// What a person does. Made to be filled from the animation of `rsz-walk`; angles are in radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    /// Where the hips face against the frame of the person, to the left.
    pub body_yaw: f32,
    /// Where the head looks from there, to the left.
    pub head_yaw: f32,
    /// And up.
    pub head_pitch: f32,
    /// Where in a pair of steps the legs are, 0 to 1.
    pub phase: f32,
    /// 0 standing, 1 walking.
    pub walk: f32,
    /// How much of the walking is running, 0 to 1.
    pub run: f32,
    /// Speed to the left, m/s: the legs go aside.
    pub left: f32,
    /// Metres up for a metre ahead, -1 to 1.
    pub slope: f32,
    /// How low the body bends, 0 to 1.
    pub bend: f32,
    /// How far the body leans, ahead and to the left.
    pub lean: Vec2,
    /// How much of the pose is that of somebody in the air, 0 to 1.
    pub air: f32,
    /// Sitting. The origin of the person is then the floor under the seat.
    pub sit: f32,
    /// Height of the seat over that floor, metres; 0 stands for 0.45.
    pub seat: f32,
    /// On a ladder.
    pub ladder: f32,
    /// Where between two rungs the hands are, 0 to 1.
    pub rung: f32,
    /// Pulling themselves up over an edge.
    pub climb: f32,
    /// Waving the right hand.
    pub wave: f32,
}

/// Rises from 0 at `from` to 1 in the middle and falls to 0 at `to`; round a circle of 1.
fn bump(phase: f32, from: f32, to: f32) -> f32 {
    let along = (phase - from).rem_euclid(1.0) / (to - from);
    if along < 1.0 {
        (along * PI).sin().powi(2)
    } else {
        0.0
    }
}

/// Standing: the chest rises with the breath, the weight goes slowly from a leg to the other.
pub fn idle(time: f32) -> Pose {
    let mut pose = Pose::default();
    let breath = (time * TAU / 4.2).sin();
    let sway = (time * TAU / 9.7).sin();
    pose.turn(Bone::Spine, 0.02 + 0.008 * breath, 0.0, 0.015 * sway)
        .turn(Bone::Chest, 0.02 - 0.015 * breath, 0.0, -0.01 * sway)
        .turn(Bone::Neck, -0.02, 0.0, 0.0)
        .turn(
            Bone::Head,
            -0.02 + 0.01 * breath,
            0.05 * (time * TAU / 13.0).sin(),
            0.0,
        )
        .turn(Bone::ArmLeft, 0.04, 0.0, 0.07 + 0.01 * breath)
        .turn(Bone::ArmRight, 0.04, 0.0, -0.07 - 0.01 * breath)
        .turn(Bone::ForearmLeft, -0.18, 0.0, 0.0)
        .turn(Bone::ForearmRight, -0.18, 0.0, 0.0)
        .turn(Bone::ThighLeft, 0.0, 0.08, 0.03)
        .turn(Bone::ThighRight, 0.0, -0.08, -0.03);
    pose.hips.x = 0.012 * sway;
    pose.ground();
    pose
}

/// The legs at a phase of the steps: `swing` is how far the thighs go, `lift` how far the knees bend on the way ahead.
fn legs(pose: &mut Pose, phase: f32, swing: f32, lift: f32, bent: f32) {
    let sides = [
        (Bone::ThighLeft, Bone::ShinLeft, Bone::FootLeft, 0.0),
        (Bone::ThighRight, Bone::ShinRight, Bone::FootRight, 0.5),
    ];
    for (thigh, shin, foot, offset) in sides {
        // 0: the heel comes down ahead; 0.5: the toes push off behind; then the leg swings ahead
        let phase = (phase + offset).rem_euclid(1.0);
        let ahead = swing * (phase * TAU).cos() + 0.25 * lift * bump(phase, 0.55, 1.05);
        let knee = bent + lift * bump(phase, 0.5, 1.0) + 0.16 * bump(phase, 0.0, 0.3);
        // the foot lies flat while it stands, then pushes off with the toes
        let flat = ahead - knee;
        let push = 0.55 * bump(phase, 0.38, 0.66);
        let toes_up = 0.22 * bump(phase, 0.85, 1.12);
        pose.turn(thigh, -ahead, 0.0, 0.0)
            .turn(shin, knee, 0.0, 0.0)
            .turn(foot, 0.75 * flat + push - toes_up, 0.0, 0.0);
    }
}

/// Walking, at a phase of a pair of steps.
pub fn walk(phase: f32) -> Pose {
    let mut pose = Pose::default();
    let turn = (phase * TAU).cos();
    legs(&mut pose, phase, 0.42, 0.95, 0.06);
    pose.turn(Bone::Hips, 0.02, 0.09 * -turn, 0.0)
        .turn(Bone::Spine, 0.03, 0.07 * turn, 0.0)
        .turn(Bone::Chest, 0.01, 0.10 * turn, 0.0)
        .turn(Bone::Head, -0.05, -0.08 * turn, 0.0)
        .turn(Bone::ArmLeft, 0.05 + 0.42 * turn, 0.0, 0.08)
        .turn(Bone::ArmRight, 0.05 - 0.42 * turn, 0.0, -0.08)
        .turn(Bone::ForearmLeft, -0.35 + 0.18 * turn, 0.0, 0.0)
        .turn(Bone::ForearmRight, -0.35 - 0.18 * turn, 0.0, 0.0);
    pose.hips.x = 0.015 * (phase * TAU).sin();
    pose.ground();
    pose
}

/// Running. Between the steps no foot is on the ground.
pub fn run(phase: f32) -> Pose {
    let mut pose = Pose::default();
    let turn = (phase * TAU).cos();
    legs(&mut pose, phase, 0.75, 1.75, 0.25);
    pose.turn(Bone::Hips, 0.10, 0.12 * -turn, 0.0)
        .turn(Bone::Spine, 0.10, 0.09 * turn, 0.0)
        .turn(Bone::Chest, 0.03, 0.14 * turn, 0.0)
        .turn(Bone::Head, -0.18, -0.12 * turn, 0.0)
        .turn(Bone::ArmLeft, 0.10 + 0.75 * turn, 0.0, 0.14)
        .turn(Bone::ArmRight, 0.10 - 0.75 * turn, 0.0, -0.14)
        .turn(Bone::ForearmLeft, -1.45 + 0.25 * turn, 0.0, 0.0)
        .turn(Bone::ForearmRight, -1.45 - 0.25 * turn, 0.0, 0.0);
    pose.ground();
    // off the ground around the moments halfway between the steps
    pose.hips.y += 0.07 * (0.5 - 0.5 * ((phase - 0.17) * 2.0 * TAU).cos()).powi(2);
    pose
}

/// Sitting on a seat of the given height, the hands on the knees.
pub fn sit(time: f32, seat: f32) -> Pose {
    let mut pose = Pose::default();
    let breath = (time * TAU / 4.6).sin();
    for (thigh, shin, side) in [
        (Bone::ThighLeft, Bone::ShinLeft, 1.0_f32),
        (Bone::ThighRight, Bone::ShinRight, -1.0),
    ] {
        pose.turn(thigh, -1.50, 0.10 * side, 0.0)
            .turn(shin, 1.48, 0.0, 0.0);
    }
    pose.turn(Bone::Spine, 0.05 + 0.008 * breath, 0.0, 0.0)
        .turn(Bone::Chest, 0.05 - 0.012 * breath, 0.0, 0.0)
        .turn(Bone::Head, -0.08, 0.0, 0.0)
        .turn(Bone::ArmLeft, -0.50, 0.0, 0.10)
        .turn(Bone::ArmRight, -0.50, 0.0, -0.10)
        .turn(Bone::ForearmLeft, -0.75, 0.0, -0.12)
        .turn(Bone::ForearmRight, -0.75, 0.0, 0.12);
    let seat = if seat > 0.05 { seat.min(1.2) } else { 0.45 };
    // the thighs are about 9 cm thick over the seat
    pose.hips.y = seat + 0.10 - Bone::Hips.joint().y;
    pose
}

/// In the air: the arms out, the legs a little bent.
fn falling(time: f32) -> Pose {
    let mut pose = Pose::default();
    let flail = (time * 7.0).sin();
    pose.turn(Bone::ThighLeft, -0.45, 0.0, 0.08)
        .turn(Bone::ShinLeft, 0.75, 0.0, 0.0)
        .turn(Bone::ThighRight, -0.10, 0.0, -0.08)
        .turn(Bone::ShinRight, 0.50, 0.0, 0.0)
        .turn(Bone::FootLeft, 0.35, 0.0, 0.0)
        .turn(Bone::FootRight, 0.35, 0.0, 0.0)
        .turn(Bone::ArmLeft, -0.35, 0.0, 0.85 + 0.12 * flail)
        .turn(Bone::ArmRight, -0.35, 0.0, -0.85 + 0.12 * flail)
        .turn(Bone::ForearmLeft, -0.6, 0.0, 0.0)
        .turn(Bone::ForearmRight, -0.6, 0.0, 0.0);
    pose
}

/// On a ladder: a hand and the other foot reach for the next rung, then the others do.
fn climbing(rung: f32) -> Pose {
    let mut pose = Pose::default();
    let turn = (rung * TAU).sin();
    let arm = |up: f32| (-2.15 - 0.45 * up, -0.55 + 0.45 * up);
    let leg = |up: f32| (-0.80 - 0.45 * up, 1.25 + 0.55 * up);
    for (upper, lower, side, up) in [
        (Bone::ArmLeft, Bone::ForearmLeft, 1.0_f32, turn),
        (Bone::ArmRight, Bone::ForearmRight, -1.0, -turn),
    ] {
        let (shoulder, elbow) = arm(up);
        pose.turn(upper, shoulder, 0.0, 0.08 * side)
            .turn(lower, elbow, 0.0, 0.0);
    }
    for (thigh, shin, foot, up) in [
        (Bone::ThighLeft, Bone::ShinLeft, Bone::FootLeft, -turn),
        (Bone::ThighRight, Bone::ShinRight, Bone::FootRight, turn),
    ] {
        let (hip, knee) = leg(up);
        pose.turn(thigh, hip, 0.0, 0.0)
            .turn(shin, knee, 0.0, 0.0)
            .turn(foot, -0.45, 0.0, 0.0);
    }
    pose.turn(Bone::Head, -0.25, 0.0, 0.0);
    pose.hips = Vec3::new(0.0, 0.02, -0.12);
    pose
}

/// Pulling themselves up: both arms push down, a knee is over the edge.
fn over_the_edge() -> Pose {
    let mut pose = Pose::default();
    pose.turn(Bone::Hips, 0.45, 0.0, 0.0)
        .turn(Bone::ArmLeft, -0.65, 0.0, 0.35)
        .turn(Bone::ArmRight, -0.65, 0.0, -0.35)
        .turn(Bone::ForearmLeft, -0.35, 0.0, 0.0)
        .turn(Bone::ForearmRight, -0.35, 0.0, 0.0)
        .turn(Bone::ThighLeft, -1.75, 0.0, 0.15)
        .turn(Bone::ShinLeft, 1.90, 0.0, 0.0)
        .turn(Bone::ThighRight, -0.30, 0.0, 0.0)
        .turn(Bone::ShinRight, 0.40, 0.0, 0.0)
        .turn(Bone::Head, -0.35, 0.0, 0.0);
    pose
}

/// Waving: only the right arm matters.
pub fn wave(time: f32) -> Pose {
    let mut pose = idle(time);
    let swing = (time * TAU * 1.4).sin();
    pose.turn(Bone::ArmRight, -0.25, 0.0, -2.35)
        .turn(Bone::ForearmRight, 0.0, 0.0, -0.35 + 0.42 * swing)
        .turn(Bone::HandRight, 0.0, 0.0, 0.18 * swing);
    pose
}

impl Motion {
    /// The pose at a time, seconds.
    pub fn pose(&self, time: f32) -> Pose {
        let share = |value: f32| {
            if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let angle = |value: f32, most: f32| {
            if value.is_finite() {
                value.clamp(-most, most)
            } else {
                0.0
            }
        };
        let phase = if self.phase.is_finite() {
            self.phase.rem_euclid(1.0)
        } else {
            0.0
        };
        let time = if time.is_finite() { time } else { 0.0 };

        let mut pose = idle(time);
        let moving = share(self.walk);
        if moving > 0.0 {
            pose = pose.blend(&walk(phase).blend(&run(phase), share(self.run)), moving);
            // sidesteps and slopes: the thighs go aside, the body leans into the hill
            let aside = angle(self.left, 2.0) * 0.12 * moving * (phase * TAU).cos();
            pose.add(Bone::ThighLeft, 0.0, 0.0, aside)
                .add(Bone::ThighRight, 0.0, 0.0, -aside);
            let slope = angle(self.slope, 1.0) * moving;
            pose.add(Bone::Spine, 0.22 * slope, 0.0, 0.0)
                .add(Bone::ThighLeft, -0.30 * slope.max(0.0), 0.0, 0.0)
                .add(Bone::ThighRight, -0.30 * slope.max(0.0), 0.0, 0.0)
                .add(Bone::ShinLeft, 0.35 * slope.abs(), 0.0, 0.0)
                .add(Bone::ShinRight, 0.35 * slope.abs(), 0.0, 0.0);
            if share(self.run) < 0.5 {
                pose.ground();
            }
        }
        let bend = share(self.bend);
        if bend > 0.0 {
            for (thigh, shin, foot) in [
                (Bone::ThighLeft, Bone::ShinLeft, Bone::FootLeft),
                (Bone::ThighRight, Bone::ShinRight, Bone::FootRight),
            ] {
                pose.add(thigh, -0.95 * bend, 0.0, 0.0)
                    .add(shin, 1.6 * bend, 0.0, 0.0)
                    .add(foot, -0.65 * bend, 0.0, 0.0);
            }
            pose.add(Bone::Spine, 0.45 * bend, 0.0, 0.0)
                .add(Bone::Head, -0.35 * bend, 0.0, 0.0)
                .ground();
        }
        for (amount, other) in [
            (self.air, falling as fn(f32) -> Pose),
            (self.climb, |_| over_the_edge()),
        ] {
            if share(amount) > 0.0 {
                pose = pose.blend(&other(time), share(amount));
            }
        }
        if share(self.ladder) > 0.0 {
            let rung = if self.rung.is_finite() {
                self.rung.rem_euclid(1.0)
            } else {
                0.0
            };
            pose = pose.blend(&climbing(rung), share(self.ladder));
        }
        if share(self.sit) > 0.0 {
            pose = pose.blend(&sit(time, self.seat), share(self.sit));
        }
        if share(self.wave) > 0.0 {
            let arm = |bone| matches!(bone, Bone::ArmRight | Bone::ForearmRight | Bone::HandRight);
            pose = pose.blend_some(&wave(time), share(self.wave), arm);
        }

        // what the person looks at goes over everything: the neck takes a part of it
        let (yaw, pitch) = (angle(self.head_yaw, 1.5), angle(self.head_pitch, 1.2));
        pose.add(Bone::Neck, -0.4 * pitch, 0.4 * yaw, 0.0)
            .add(Bone::Head, -0.6 * pitch, 0.6 * yaw, 0.0);
        let lean = self.lean.clamp(Vec2::splat(-0.6), Vec2::splat(0.6));
        if lean.is_finite() {
            pose.add(Bone::Hips, 0.35 * lean.x, 0.0, -0.35 * lean.y).add(
                Bone::Spine,
                0.5 * lean.x,
                0.0,
                -0.5 * lean.y,
            );
        }
        if self.body_yaw.is_finite() {
            pose.add(Bone::Hips, 0.0, self.body_yaw, 0.0);
            pose.hips = glam::Quat::from_rotation_y(self.body_yaw) * pose.hips;
        }
        pose
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(pose: &Pose, bone: Bone) -> Vec3 {
        pose.places()[bone as usize].translation.into()
    }

    #[test]
    fn the_steps_go_ahead_with_a_foot_on_the_ground() {
        let mut most = 0.0_f32;
        for step in 0..32 {
            let pose = walk(step as f32 / 32.0);
            assert!(pose.sole_height().abs() < 1e-4);
            let (left, right) = (at(&pose, Bone::FootLeft), at(&pose, Bone::FootRight));
            most = most.max((left.z - right.z).abs());
            assert!(
                (0.80..1.0).contains(&at(&pose, Bone::Hips).y),
                "{}",
                at(&pose, Bone::Hips)
            );
        }
        assert!((0.55..0.95).contains(&most), "a step is about 70 cm: {most}");
        // the heel comes down ahead at the beginning, and the arms go against the legs
        let start = walk(0.0);
        assert!(at(&start, Bone::FootLeft).z > at(&start, Bone::FootRight).z);
        assert!(at(&start, Bone::HandLeft).z < at(&start, Bone::HandRight).z);
        // half a pair of steps later the sides are changed
        let half = walk(0.5);
        assert!((at(&start, Bone::FootLeft).z - at(&half, Bone::FootRight).z).abs() < 0.02);
    }

    #[test]
    fn the_foot_on_the_ground_goes_back() {
        for step in 2..14 {
            let (now, next) = (walk(step as f32 / 32.0), walk((step + 1) as f32 / 32.0));
            assert!(
                at(&next, Bone::FootLeft).z < at(&now, Bone::FootLeft).z,
                "at {step}"
            );
        }
    }

    #[test]
    fn runners_leave_the_ground() {
        let highest = (0..64)
            .map(|step| run(step as f32 / 64.0).sole_height())
            .fold(0.0, f32::max);
        assert!((0.03..0.12).contains(&highest), "{highest}");
    }

    #[test]
    fn who_sits_has_the_knees_ahead_and_the_feet_down() {
        let pose = Motion {
            sit: 1.0,
            ..Motion::default()
        }
        .pose(1.0);
        let (hips, knee, foot) = (
            at(&pose, Bone::Hips),
            at(&pose, Bone::ShinLeft),
            at(&pose, Bone::FootLeft),
        );
        assert!((hips.y - 0.55).abs() < 0.02, "{hips}");
        assert!(knee.z > 0.35 && (knee.y - hips.y).abs() < 0.12, "{knee}");
        assert!(foot.y < 0.2 && foot.z > 0.25, "{foot}");
        let hand = at(&pose, Bone::HandLeft);
        assert!(
            hand.z > 0.2 && hand.y < 0.85,
            "the hands are on the knees: {hand}"
        );
    }

    #[test]
    fn a_wave_lifts_only_the_right_hand() {
        let pose = Motion {
            wave: 1.0,
            walk: 1.0,
            phase: 0.3,
            ..Motion::default()
        }
        .pose(0.4);
        assert!(at(&pose, Bone::HandRight).y > 1.6);
        assert!(at(&pose, Bone::HandLeft).y < 1.2);
        assert!(at(&pose, Bone::HandRight).x < 0.0, "x goes to the left");
    }

    #[test]
    fn looking_left_turns_the_head_left() {
        let pose = Motion {
            head_yaw: 0.8,
            ..Motion::default()
        }
        .pose(0.0);
        let ahead = pose.places()[Bone::Head as usize].transform_vector3(Vec3::Z);
        assert!((ahead.x - 0.8_f32.sin()).abs() < 0.1, "{ahead}");
        let up = Motion {
            head_pitch: 0.6,
            ..Motion::default()
        }
        .pose(0.0);
        assert!(up.places()[Bone::Head as usize].transform_vector3(Vec3::Z).y > 0.4);
    }

    #[test]
    fn nonsense_gives_a_person_all_the_same() {
        let nonsense = f32::NAN;
        let pose = Motion {
            body_yaw: nonsense,
            head_yaw: nonsense,
            phase: nonsense,
            walk: 1.0,
            bend: f32::INFINITY,
            lean: Vec2::splat(nonsense),
            ladder: nonsense,
            seat: nonsense,
            sit: 1.0,
            ..Motion::default()
        }
        .pose(nonsense);
        assert!(pose.places().iter().all(|place| place.is_finite()));
    }
}
