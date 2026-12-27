// SPDX-License-Identifier: MPL-2.0
//! What an avatar needs in order to walk rather than glide: how fast and which way the legs go, where in a pair of steps they are,
//! how the body turns after the eyes, and how much of it sits, falls or climbs.
//!
//! All of it comes from the [`WalkState`] alone, so the player's own body, the passengers of the host and people from
//! the network move the same way.

use crate::body::Body;
use crate::geom::{direction, flat, yaw_of};
use crate::person::wrap;
use crate::state::{Posture, WalkState};
use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{Frame, GRAVITY, math};
use std::f64::consts::PI;

/// Everything about an avatar in one picture. Angles are in radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Avatar {
    /// Where the hips and the chest face, as a yaw in the frame of the person.
    pub body_yaw: f64,
    /// Where the head looks from there, to the left and up.
    pub head_yaw: f64,
    /// Up is positive, radians.
    pub head_pitch: f64,
    /// Over the ground, m/s.
    pub speed: f64,
    /// The same from the body: ahead, and to the left.
    pub forward: f64,
    /// The speed towards the left of the body, m/s.
    pub left: f64,
    /// Where in a pair of steps the legs are, from 0 to 1. It follows the way, so that no foot slides, and runs
    /// backwards for somebody who walks backwards.
    pub phase: f64,
    /// How far the legs go: 0 standing, 1 walking.
    pub walk: f64,
    /// How much of the walking is running, from 0 to 1.
    pub run: f64,
    /// The person walks backwards, and the phase runs so.
    pub backwards: bool,
    /// How fast the body turns to the left, 1/s. Somebody who turns while standing makes small steps, which are in the phase.
    pub turning: f64,
    /// Metres up for a metre ahead: stairs and slopes, from -1 to 1.
    pub slope: f64,
    /// How low the body bends, from 0 to 1.
    pub bend: f64,
    /// How far the body leans ahead and to the left, against the brakes of the train and into a start or a turn.
    pub lean: DVec2,
    /// How much of the pose is that of somebody falling, sitting, on a ladder, and pulling themselves up. Each is from 0 to 1, and
    /// what is left of 1 is on the feet.
    pub air: f64,
    /// 0 on the feet, 1 sitting.
    pub sit: f64,
    /// 0 off a ladder, 1 on it.
    pub ladder: f64,
    /// 0 on the feet, 1 pulling oneself over an edge.
    pub climb: f64,
    /// Where between two rungs the hands are, from 0 to 1.
    pub rung: f64,
}

/// The body turns after the eyes when they look this far aside.
const TURN_AT: f64 = 0.9;
/// The head turns this far and no more.
const NECK: f64 = 1.4;
/// Two steps while turning on the spot take one round, in m of way.
const TURN_WAY: f64 = 0.25;
/// Two rungs, m.
const RUNGS: f64 = 0.6;

/// Follows one person and tells how their avatar looks.
#[derive(Clone, Copy, Debug, Default)]
pub struct Animator {
    last: Option<(Frame, DVec3, f64)>,
    now: Avatar,
    /// Smoothed, in the frame.
    velocity: DVec2,
    acceleration: DVec2,
    turns: bool,
}

/// How much of the way to something is made in a time, at a rate in 1/s.
fn share(rate: f64, dt: f64) -> f64 {
    1.0 - math::exp(-rate * dt)
}

/// The way of two steps at a speed, m.
fn stride(speed: f64) -> f64 {
    0.75 + 0.45 * speed
}

impl Avatar {
    /// The way they go while the phase runs once from 0 to 1, to the left and ahead of the body, metres. Nothing for somebody who
    /// turns on the spot.
    pub fn way(&self) -> DVec2 {
        let velocity = DVec2::new(self.left, self.forward);
        if velocity.length() < 0.02 {
            return DVec2::ZERO;
        }
        // the phase runs backwards for who walks backwards, so its way is the one ahead
        let sign = if self.backwards { -1.0 } else { 1.0 };
        velocity.normalize() * stride(self.speed) * sign
    }
}

impl Animator {
    /// Somebody who hasn't been seen yet; the first state is taken as it is.
    pub fn new() -> Self {
        Self::default()
    }

    /// The avatar after `dt` seconds. `pull` is what the train does to it, from [`crate::WalkWorld::pull`].
    pub fn update(&mut self, state: &WalkState, pull: DVec2, dt: f64, body: &Body) -> Avatar {
        if !state.is_finite() || !dt.is_finite() || dt <= 0.0 {
            return self.now;
        }
        let dt = dt.min(0.25);
        let a = &mut self.now;
        let (frame, place, yaw) = match self.last {
            Some(last) => last,
            None => {
                a.body_yaw = state.yaw;
                (state.frame, state.position, state.yaw)
            }
        };
        let went = state.position - place;
        // somebody who was put somewhere, or changed the frame, didn't walk there
        let walked = frame == state.frame && went.length() < 12.0 * dt + 0.3;
        if frame != state.frame {
            a.body_yaw = wrap(a.body_yaw + state.yaw - yaw);
            self.velocity = flat(state.velocity);
        }
        self.last = Some((state.frame, state.position, state.yaw));

        // the way itself, not what the network says of the speed: the feet have to fit to it
        let velocity = if walked {
            flat(went) / dt
        } else {
            flat(state.velocity)
        };
        let before = self.velocity;
        self.velocity += (velocity - self.velocity) * share(14.0, dt);
        let faster = (self.velocity - before) / dt;
        self.acceleration += (faster - self.acceleration) * share(6.0, dt);
        let on_feet = matches!(state.posture, Posture::Ground);
        a.speed = self.velocity.length();
        if a.speed < 0.02 {
            a.speed = 0.0;
        }

        // the body
        let moves = on_feet && a.speed > 0.25;
        let aim = if moves {
            self.turns = false;
            let aside = wrap(yaw_of(self.velocity) - state.yaw);
            // about sideways it stays as it was, or it would turn round again and again
            let border = if a.backwards { 1.6 } else { 1.95 };
            a.backwards = aside.abs() > border;
            let aside = if a.backwards { wrap(aside + PI) } else { aside };
            Some(state.yaw + aside.clamp(-TURN_AT, TURN_AT))
        } else if matches!(state.posture, Posture::Sitting(_) | Posture::Ladder(_)) {
            // held by the seat; it turned there on the way
            self.turns = false;
            None
        } else {
            let off = wrap(state.yaw - a.body_yaw).abs();
            self.turns = off > TURN_AT || (self.turns && off > 0.08) || !on_feet;
            self.turns.then_some(state.yaw)
        };
        let turned = aim.map_or(0.0, |aim| {
            let to = wrap(aim - a.body_yaw);
            let most = if moves { 7.0 } else { 4.0 } * dt;
            (to * share(12.0, dt)).clamp(-most, most)
        });
        // the head can't be turned round on the neck, however fast the mouse was
        let left = wrap(state.yaw - a.body_yaw - turned);
        let dragged = if aim.is_some() {
            left - left.clamp(-NECK, NECK)
        } else {
            0.0
        };
        a.body_yaw = wrap(a.body_yaw + turned + dragged);
        a.turning += ((turned + dragged) / dt - a.turning) * share(10.0, dt);
        a.head_yaw = wrap(state.yaw - a.body_yaw).clamp(-NECK, NECK);
        a.head_pitch = state.pitch;
        let ahead = direction(a.body_yaw);
        // `x` is to the left of `z`
        let left = DVec2::new(ahead.y, -ahead.x);
        a.forward = self.velocity.dot(ahead);
        a.left = self.velocity.dot(left);

        // the legs
        let way = if walked { flat(went).length() } else { a.speed * dt };
        if on_feet {
            let sign = if a.backwards { -1.0 } else { 1.0 };
            let spot = if moves {
                0.0
            } else {
                a.turning.abs() * dt * TURN_WAY
            };
            a.phase = (a.phase + (sign * way + spot) / stride(a.speed)).rem_euclid(1.0);
        }
        let steps = (a.speed / 0.7).max(a.turning.abs() / 5.0).min(1.0);
        a.walk += (steps - a.walk) * share(12.0, dt);
        let run = ((a.speed - 2.0) / 1.5).clamp(0.0, 1.0);
        a.run += (run - a.run) * share(8.0, dt);
        let slope = if on_feet && walked && way > 0.2 * dt {
            (went.y / way).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        a.slope += (slope - a.slope) * share(6.0, dt);

        // the rest
        a.bend =
            ((body.height - state.height) / (body.height - body.crouch_height).max(1e-6)).clamp(0.0, 1.0);
        let push = (self.acceleration * 0.35 - pull) / GRAVITY;
        let push = DVec2::new(push.dot(ahead), push.dot(left)).clamp_length_max(0.25);
        let push = if on_feet { push } else { DVec2::ZERO };
        a.lean += (push - a.lean) * share(6.0, dt);
        if matches!(state.posture, Posture::Ladder(_)) && walked {
            a.rung = (a.rung + went.y / RUNGS).rem_euclid(1.0);
        }
        let is = |p: bool| f64::from(u8::from(p));
        for (weight, target) in [
            (&mut a.air, is(state.posture == Posture::Air)),
            (&mut a.sit, is(matches!(state.posture, Posture::Sitting(_)))),
            (&mut a.ladder, is(matches!(state.posture, Posture::Ladder(_)))),
            (&mut a.climb, is(state.posture == Posture::Moving)),
        ] {
            *weight += (target - *weight) * share(9.0, dt);
        }
        *a
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_core::VehicleId;

    const DT: f64 = 1.0 / 60.0;

    fn standing() -> WalkState {
        WalkState {
            frame: Frame::World,
            position: DVec3::ZERO,
            velocity: DVec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            height: 1.75,
            posture: Posture::Ground,
        }
    }

    /// Goes with a velocity for some seconds, and tells how much of the phase passed on the way.
    fn go(a: &mut Animator, s: &mut WalkState, velocity: DVec3, seconds: f64) -> (Avatar, f64) {
        let (mut out, mut steps) = (Avatar::default(), 0.0);
        s.velocity = velocity;
        for _ in 0..(seconds / DT).round() as usize {
            s.position += velocity * DT;
            let before = a.now.phase;
            out = a.update(s, DVec2::ZERO, DT, &Body::default());
            steps += (out.phase - before + 0.5).rem_euclid(1.0) - 0.5;
        }
        (out, steps)
    }

    #[test]
    fn the_feet_follow_the_way() {
        let (mut a, mut s) = (Animator::new(), standing());
        go(&mut a, &mut s, DVec3::Z * 1.6, 1.0);
        let (now, steps) = go(&mut a, &mut s, DVec3::Z * 1.6, 5.0);
        assert!((steps - 8.0 / stride(1.6)).abs() < 1e-6, "{steps}");
        assert!((now.forward - 1.6).abs() < 1e-6 && now.left.abs() < 1e-9);
        assert!(
            (now.way() - DVec2::Y * stride(1.6)).length() < 1e-6,
            "{}",
            now.way()
        );
        assert!(now.walk > 0.99 && now.run < 0.01);
        let (now, _) = go(&mut a, &mut s, DVec3::Z * 4.5, 2.0);
        assert!(now.run > 0.99);
        let (now, steps) = go(&mut a, &mut s, DVec3::ZERO, 2.0);
        assert!(now.walk < 0.01 && now.speed == 0.0 && steps.abs() < 0.2);
        assert_eq!(now.way(), DVec2::ZERO);
        // backwards the eyes and the body stay where they look
        let (now, steps) = go(&mut a, &mut s, DVec3::Z * -1.6, 2.0);
        assert!(
            now.way().y > 1.0,
            "the way of a phase which runs backwards: {}",
            now.way()
        );
        assert!(
            steps < -1.5 && now.body_yaw.abs() < 0.01 && now.forward < -1.5,
            "{steps} {now:?}"
        );
    }

    #[test]
    fn the_body_turns_after_the_eyes() {
        let (mut a, mut s) = (Animator::new(), standing());
        go(&mut a, &mut s, DVec3::ZERO, 0.5);
        s.yaw = 0.7;
        let (now, _) = go(&mut a, &mut s, DVec3::ZERO, 1.0);
        assert_eq!(now.body_yaw, 0.0, "a look aside turns only the head");
        assert!((now.head_yaw - 0.7).abs() < 1e-9);
        s.yaw = 2.5;
        let (now, steps) = go(&mut a, &mut s, DVec3::ZERO, 2.0);
        assert!((now.body_yaw - 2.5).abs() < 0.1, "{now:?}");
        assert!(steps > 0.3, "turning takes steps: {steps}");
        // straight to the side the chest goes along with the legs, as far as a neck allows
        s.yaw = 0.0;
        let (now, _) = go(&mut a, &mut s, DVec3::X * 1.6, 2.0);
        assert!(
            (now.body_yaw - TURN_AT).abs() < 0.02 && (now.head_yaw + TURN_AT).abs() < 0.02,
            "{now:?}"
        );
    }

    #[test]
    fn stairs_brakes_seats_and_jumps_show() {
        let (mut a, mut s) = (Animator::new(), standing());
        let (now, _) = go(&mut a, &mut s, DVec3::new(0.0, 0.6, 1.2), 2.0);
        assert!((now.slope - 0.5).abs() < 0.01);
        go(&mut a, &mut s, DVec3::ZERO, 2.0);
        // the train brakes: everything is pulled ahead, and one leans back
        for _ in 0..120 {
            a.update(&s, DVec2::Y * 1.0, DT, &Body::default());
        }
        assert!(a.now.lean.x < -0.08, "{:?}", a.now.lean);
        s.posture = Posture::Sitting(3);
        s.yaw = 1.2;
        let (now, _) = go(&mut a, &mut s, DVec3::ZERO, 1.0);
        assert!(now.sit > 0.99 && now.body_yaw == 0.0 && (now.head_yaw - 1.2).abs() < 1e-9);
        s.posture = Posture::Air;
        let (now, _) = go(&mut a, &mut s, DVec3::Y, 1.0);
        assert!(now.air > 0.99 && now.sit < 0.01);
        s.posture = Posture::Ladder(0);
        let before = a.now.rung;
        let (now, _) = go(&mut a, &mut s, DVec3::Y * 0.9, 1.0);
        assert!(((now.rung - before).rem_euclid(1.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_change_of_the_frame_is_no_step() {
        let (mut a, mut s) = (Animator::new(), standing());
        go(&mut a, &mut s, DVec3::Z * 1.6, 1.0);
        let before = a.now;
        // the same person in the same place, but the vehicle stands across
        s.frame = Frame::Vehicle(VehicleId(1));
        s.position = DVec3::new(40.0, 1.2, -9.0);
        s.yaw = 1.5;
        s.velocity = DVec3::X * 1.6;
        let now = a.update(&s, DVec2::ZERO, DT, &Body::default());
        assert!((now.phase - before.phase).abs() < 0.05);
        assert!((now.head_yaw - before.head_yaw).abs() < 0.05);
        assert!((now.speed - 1.6).abs() < 0.01 && now.slope.abs() < 0.01);
        // nonsense changes nothing
        s.position.x = f64::NAN;
        assert_eq!(a.update(&s, DVec2::ZERO, DT, &Body::default()), now);
    }
}
