// SPDX-License-Identifier: MPL-2.0
//! What a person does, as a pose: the steps, the breath, a seat, a ladder, and how they go over into each other.

use std::f32::consts::TAU;

use glam::{Quat, Vec2, Vec3};

use super::gait::{self, Stance, Steps, trunk};
use super::pose::{Joint, Pose, share, turned};
use super::skeleton::{ARMS, Bone, Build, LEGS, SIDES};

/// What a person does. Made to be filled from the animation of `rsz-walk`; angles are in radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    /// Where the hips face against the frame of the person, to the left.
    pub body_yaw: f32,
    /// Where the head looks from there, to the left.
    pub head_yaw: f32,
    /// And up.
    pub head_pitch: f32,
    /// Where in a pair of steps the legs are, 0 to 1. It runs backwards for somebody who walks backwards.
    pub phase: f32,
    /// The way they go while the phase runs once from 0 to 1, metres to the left and ahead. Nothing for somebody who turns on the
    /// spot.
    pub way: Vec2,
    /// 0 standing, 1 walking.
    pub walk: f32,
    /// How much of the walking is running, 0 to 1.
    pub run: f32,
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

/// Two rungs of a ladder, metres: the way while [`Motion::rung`] runs once.
const RUNGS: f32 = 0.6;

fn angle(value: f32, most: f32) -> f32 {
    if value.is_finite() {
        value.clamp(-most, most)
    } else {
        0.0
    }
}

fn round(value: f32) -> f32 {
    if value.is_finite() {
        value.rem_euclid(1.0)
    } else {
        0.0
    }
}

/// Adds the breath to a pose: the chest rises, and the shoulders with it.
fn breathe(pose: &mut Pose, time: f32, seconds: f32) {
    let breath = (time * TAU / seconds).sin();
    pose.add(Bone::Spine, 0.006 * breath, 0.0, 0.0)
        .add(Bone::Chest, -0.014 * breath, 0.0, 0.0);
    for (side, [upper, ..]) in SIDES.into_iter().zip(ARMS) {
        pose.add(upper, 0.008 * breath, 0.0, 0.012 * side * breath);
    }
}

/// Standing: the chest rises with the breath, the weight goes slowly from a leg to the other over feet which stay where they are.
pub fn idle(build: &Build, time: f32) -> Stance {
    let mut stance = Stance::of(&build.stand, build);
    let sway = (time * TAU / 9.7).sin() + 0.4 * (time * TAU / 23.0 + 1.0).sin();
    breathe(&mut stance.body, time, 4.2);
    stance.body.hips.x += 0.009 * sway;
    stance.body.hips.y -= 0.003 * sway.abs();
    stance
        .body
        .add(Bone::Hips, 0.0, 0.012 * sway, 0.010 * sway)
        .add(Bone::Spine, 0.0, 0.0, -0.014 * sway);
    stance
}

/// Sitting on a seat of the given height, the feet on the floor as far as the legs reach.
pub fn sit(build: &Build, time: f32, seat: f32) -> Pose {
    let mut pose = build.sit;
    breathe(&mut pose, time, 4.6);
    let seat = if seat > 0.05 { seat.min(1.2) } else { 0.45 };
    pose.hips = Vec3::new(0.0, seat + build.over_seat - build.joint(Bone::Hips).y, 0.0);
    let places = pose.places(build);
    for (leg, [thigh, shin, foot, _]) in LEGS.into_iter().enumerate() {
        let turn = pose.whole_turn(foot);
        let [heel, ball, _] = build.sole(leg);
        let lowest = (turn * heel).y.min((turn * ball).y);
        let mut ankle: Vec3 = places[foot as usize].translation.into();
        ankle.y = -lowest;
        let hinge = pose.whole_turn(thigh) * Vec3::X;
        pose.reach(build, [thigh, shin, foot], ankle, hinge, Joint::Knee);
        pose.lay(foot, turn);
    }
    pose
}

/// In the air: the legs hang a little bent, one ahead of the other, the arms are away from the body.
fn falling(build: &Build, time: f32) -> Pose {
    let mut pose = Pose::default();
    let flail = 0.05 * (time * 5.0).sin();
    pose.turn(Bone::Hips, 0.06, 0.0, 0.0);
    trunk(&mut pose, turned(0.14, 0.0, 0.0));
    for (leg, [thigh, shin, foot, toes]) in LEGS.into_iter().enumerate() {
        let first = if leg == 0 { 1.0 } else { 0.0 };
        pose.turn(thigh, -0.22 - 0.28 * first, 0.05 * SIDES[leg], 0.05 * SIDES[leg])
            .turn(shin, 0.42 + 0.26 * first, 0.0, 0.0)
            .turn(foot, 0.38, 0.0, 0.0)
            .turn(toes, 0.10, 0.0, 0.0);
    }
    for (side, [upper, forearm, _]) in SIDES.into_iter().zip(ARMS) {
        pose.turn(upper, -0.18, -0.35 * side, (0.48 + flail) * side)
            .turn(forearm, -0.85, 0.0, 0.0);
    }
    pose.hips.y = 0.02 - 0.02 * build.leg(0);
    pose
}

/// On a ladder. A hand and the other foot hold while the body goes up past them, then they go on to the rung after the next.
fn climbing(build: &Build, rung: f32) -> Pose {
    const HOLDS: f32 = 0.62;
    let mut pose = Pose::default();
    let sway = (rung * TAU).sin();
    pose.hips = Vec3::new(0.02 * sway, -0.02, -0.16);
    pose.turn(Bone::Hips, 0.05, 0.05 * sway, 0.05 * sway);
    trunk(&mut pose, turned(0.10, -0.04 * sway, 0.0));
    // how far over the middle of its way a hand or a foot is, and how far it is away from the ladder
    let at = |time: f32| {
        let time = round(time);
        if time < HOLDS {
            (RUNGS * (0.5 * HOLDS - time), 0.0)
        } else {
            let share = (time - HOLDS) / (1.0 - HOLDS);
            let eased = share * share * (3.0 - 2.0 * share);
            (RUNGS * HOLDS * (eased - 0.5), (share * TAU * 0.5).sin() * 0.07)
        }
    };
    let height = build.joint(Bone::ArmLeft).y;
    for (arm, limb) in ARMS.into_iter().enumerate() {
        let (up, away) = at(rung + 0.5 * arm as f32);
        let side = SIDES[arm];
        let hand = Vec3::new(0.21 * side, height + 0.02 + up, 0.24 - away);
        pose.reach(build, limb, hand, Vec3::new(1.0, 0.75 * side, 0.0), Joint::Elbow);
        pose.lay(limb[2], turned(-2.1, 0.0, 0.0));
    }
    for (leg, [thigh, shin, foot, _]) in LEGS.into_iter().enumerate() {
        let (up, away) = at(rung + 0.5 + 0.5 * leg as f32);
        let side = SIDES[leg];
        let ankle = Vec3::new(0.11 * side, build.ankle(leg) + 0.24 + up, 0.08 - away);
        pose.reach(
            build,
            [thigh, shin, foot],
            ankle,
            Vec3::new(1.0, 0.0, -0.35 * side),
            Joint::Knee,
        );
        pose.lay(foot, turned(0.10 + 2.0 * away, 0.12 * side, 0.0));
    }
    pose
}

/// Pulling themselves up: both arms push down, a knee is over the edge.
fn over_the_edge(_: &Build) -> Pose {
    let mut pose = Pose::default();
    pose.turn(Bone::Hips, 0.45, 0.0, 0.0)
        .turn(Bone::Spine, 0.12, 0.0, 0.0)
        .turn(Bone::ThighLeft, -1.75, 0.0, 0.15)
        .turn(Bone::ShinLeft, 1.90, 0.0, 0.0)
        .turn(Bone::ThighRight, -0.30, 0.0, 0.0)
        .turn(Bone::ShinRight, 0.40, 0.0, 0.0)
        .turn(Bone::FootRight, 0.35, 0.0, 0.0);
    for (side, [upper, forearm, hand]) in SIDES.into_iter().zip(ARMS) {
        pose.turn(upper, -0.65, -0.2 * side, 0.30 * side)
            .turn(forearm, -0.45, 0.0, 0.0)
            .turn(hand, -0.9, 0.0, 0.0);
    }
    pose
}

/// The right arm waves; the rest stays as it is.
fn waving(pose: &mut Pose, time: f32, amount: f32) {
    let swing = (time * TAU * 1.4).sin();
    let mut arm = *pose;
    // the upper arm out to the side and turned about itself, so that the elbow bends upwards
    let chest = pose.whole_turn(Bone::Chest);
    let out = turned(0.0, 0.35, -1.50) * Quat::from_rotation_y(-1.40);
    arm.lay(Bone::ArmRight, chest * out)
        .turn(Bone::ForearmRight, -1.35 + 0.30 * swing, 0.0, 0.0)
        .turn(Bone::HandRight, 0.12 * swing, 0.0, 0.0);
    *pose = pose.blend_some(&arm, amount, |bone| ARMS[1].contains(&bone));
}

impl Motion {
    fn steps(&self) -> Steps {
        let way = if self.way.is_finite() {
            self.way.clamp_length_max(4.0)
        } else {
            Vec2::ZERO
        };
        Steps {
            phase: round(self.phase),
            way,
            slope: angle(self.slope, 1.0),
        }
    }

    /// The pose of somebody of a build at a time, seconds.
    pub fn pose(&self, build: &Build, time: f32) -> Pose {
        let time = if time.is_finite() { time } else { 0.0 };
        let mut stance = idle(build, time);
        let moving = share(self.walk);
        if moving > 0.0 {
            let steps = self.steps();
            let runs = share(self.run);
            let mut moves = gait::walk(build, &steps);
            if runs > 0.0 {
                moves = moves.blend(&gait::run(build, &steps), runs);
            }
            stance = stance.blend(&moves, moving);
        }
        let lean = if self.lean.is_finite() {
            self.lean.clamp(Vec2::splat(-0.6), Vec2::splat(0.6))
        } else {
            Vec2::ZERO
        };
        let bend = share(self.bend);
        let body = &mut stance.body;
        body.hips.y -= 0.40 * bend;
        body.hips.z -= 0.10 * bend;
        body.add(Bone::Hips, 0.30 * bend + 0.35 * lean.x, 0.0, -0.35 * lean.y)
            .add(Bone::Spine, 0.30 * bend + 0.5 * lean.x, 0.0, -0.5 * lean.y)
            .add(Bone::Chest, 0.12 * bend, 0.0, 0.0);
        for (side, [upper, forearm, _]) in SIDES.into_iter().zip(ARMS) {
            body.add(upper, -0.45 * bend, 0.0, 0.06 * side * bend)
                .add(forearm, -0.45 * bend, 0.0, 0.0);
        }
        let mut pose = stance.settle(build);

        if share(self.air) > 0.0 {
            pose = pose.blend(&falling(build, time), share(self.air));
        }
        if share(self.climb) > 0.0 {
            pose = pose.blend(&over_the_edge(build), share(self.climb));
        }
        if share(self.ladder) > 0.0 {
            pose = pose.blend(&climbing(build, round(self.rung)), share(self.ladder));
        }
        if share(self.sit) > 0.0 {
            pose = pose.blend(&sit(build, time, self.seat), share(self.sit));
        }
        if share(self.wave) > 0.0 {
            waving(&mut pose, time, share(self.wave));
        }

        // the eyes stay where the person looks, whatever the body below does; the neck goes half of the way
        let look = turned(-angle(self.head_pitch, 1.2), 0.0, 0.0);
        let look = Quat::from_rotation_y(angle(self.head_yaw, 1.5)) * look;
        let chest = pose.whole_turn(Bone::Chest);
        pose.lay(Bone::Neck, chest.lerp(look, 0.4).normalize());
        pose.lay(Bone::Head, chest.lerp(look, 0.92).normalize());

        let turn = Quat::from_rotation_y(angle(self.body_yaw, TAU));
        pose.turns[0] = (turn * pose.turns[0]).normalize();
        pose.hips = turn * pose.hips;
        pose
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(motion: Motion, time: f32) -> impl Fn(Bone) -> Vec3 {
        let build = Build::default();
        let places = motion.pose(&build, time).places(&build);
        move |bone| places[bone as usize].translation.into()
    }

    #[test]
    fn who_stands_stays_on_the_feet() {
        let first = at(Motion::default(), 0.0);
        for index in 0..40 {
            let now = at(Motion::default(), index as f32 * 0.7);
            for bone in [Bone::FootLeft, Bone::FootRight] {
                assert!(now(bone).distance(first(bone)) < 2e-3, "{}", now(bone));
            }
            assert!(now(Bone::Head).distance(first(Bone::Head)) < 0.05);
        }
        // and still is alive
        let (one, other) = (at(Motion::default(), 1.0), at(Motion::default(), 3.0));
        assert!(one(Bone::HandLeft).distance(other(Bone::HandLeft)) > 1e-3);
    }

    #[test]
    fn who_sits_has_the_knees_ahead_and_the_feet_on_the_floor() {
        let build = Build::default();
        for seat in [0.0, 0.38, 0.55] {
            let motion = Motion {
                sit: 1.0,
                seat,
                ..Motion::default()
            };
            let at = at(motion, 1.0);
            let high = if seat == 0.0 { 0.45 } else { seat };
            let (hips, knee) = (at(Bone::Hips), at(Bone::ShinLeft));
            assert!((hips.y - high - build.over_seat).abs() < 1e-3, "{hips}");
            assert!(knee.z > 0.3, "{knee}");
            let sole = motion.pose(&build, 1.0).sole_height(&build);
            assert!(sole.abs() < 0.03, "{sole} on a seat of {seat}");
        }
    }

    #[test]
    fn who_ducks_is_lower_and_stands_where_they_stood() {
        let ducked = at(
            Motion {
                bend: 1.0,
                ..Motion::default()
            },
            0.0,
        );
        let stood = at(Motion::default(), 0.0);
        assert!(ducked(Bone::Head).y < stood(Bone::Head).y - 0.4);
        assert!(ducked(Bone::FootLeft).distance(stood(Bone::FootLeft)) < 2e-3);
    }

    #[test]
    fn a_hand_on_a_ladder_holds_it() {
        // the left hand holds for the first part of a round, while the body goes up past it
        let hand = |rung: f32| {
            let motion = Motion {
                ladder: 1.0,
                rung,
                ..Motion::default()
            };
            at(motion, 0.0)(Bone::HandLeft) + Vec3::Y * RUNGS * rung
        };
        for index in 1..12 {
            let moved = hand(index as f32 * 0.05).distance(hand(0.0));
            assert!(moved < 0.02, "{moved}");
        }
        assert!(hand(0.95).y > hand(0.0).y + 0.2);
    }

    #[test]
    fn a_wave_lifts_only_the_right_hand() {
        let at = at(
            Motion {
                wave: 1.0,
                walk: 1.0,
                way: Vec2::new(0.0, 1.4),
                phase: 0.3,
                ..Motion::default()
            },
            0.4,
        );
        assert!(at(Bone::HandRight).y > 1.6, "{}", at(Bone::HandRight));
        assert!(at(Bone::HandLeft).y < 1.2);
        assert!(at(Bone::HandRight).x < 0.0, "x goes to the left");
    }

    #[test]
    fn the_head_looks_where_it_is_told_whatever_the_body_does() {
        let build = Build::default();
        for motion in [
            Motion::default(),
            Motion {
                walk: 1.0,
                run: 1.0,
                way: Vec2::new(0.0, 2.7),
                phase: 0.2,
                ..Motion::default()
            },
            Motion {
                sit: 1.0,
                ..Motion::default()
            },
        ] {
            let ahead = |yaw: f32, pitch: f32| {
                let pose = Motion {
                    head_yaw: yaw,
                    head_pitch: pitch,
                    ..motion
                }
                .pose(&build, 0.0);
                pose.whole_turn(Bone::Head) * Vec3::Z
            };
            assert!(
                (ahead(0.8, 0.0).x - 0.8_f32.sin()).abs() < 0.12,
                "{}",
                ahead(0.8, 0.0)
            );
            assert!(ahead(0.0, 0.0).x.abs() < 0.03);
            assert!(ahead(0.0, 0.6).y > 0.4);
        }
    }

    #[test]
    fn nonsense_gives_a_person_all_the_same() {
        let nonsense = f32::NAN;
        let build = Build::default();
        let pose = Motion {
            body_yaw: nonsense,
            head_yaw: nonsense,
            phase: nonsense,
            way: Vec2::splat(nonsense),
            walk: 1.0,
            bend: f32::INFINITY,
            lean: Vec2::splat(nonsense),
            ladder: nonsense,
            seat: nonsense,
            sit: 1.0,
            ..Motion::default()
        }
        .pose(&build, nonsense);
        assert!(pose.places(&build).iter().all(|place| place.is_finite()));
    }
}
