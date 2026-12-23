// SPDX-License-Identifier: MPL-2.0
//! The other people as they are shown: a little late, and smoothly between the states which came over the network.

use crate::geom::{compose, direction, flat, inverse, lift, yaw_of};
use crate::person::wrap;
use crate::state::{Posture, WalkState};
use crate::world::WalkWorld;
use rsz_core::glam::DVec3;
use rsz_core::{Frame, Pose, math};
use std::collections::VecDeque;

/// How late others are shown when states come 20 times a second: two may be lost without anybody noticing, s.
pub const DELAY: f64 = 0.15;
const MOST: usize = 64;
/// How long somebody goes on when nothing more is heard of them, s.
const GO_ON: f64 = 0.25;
/// Further apart than anybody goes between two states: they were put there, m.
const PUT: f64 = 4.0;
/// How fast what the picture is off by goes away, 1/s.
const SETTLE: f64 = 7.0;

/// The states of one other person.
#[derive(Clone, Debug, Default)]
pub struct Remote {
    states: VecDeque<(f64, WalkState)>,
    /// The time and what was shown.
    shown: Option<(f64, WalkState)>,
    /// What the picture is still off by after a change of the frame, in the frame it shows.
    off: DVec3,
}

impl Remote {
    /// Nothing is known yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes a state with the time it was true at, by any clock which runs evenly. States may come late, twice, or in any order.
    pub fn push(&mut self, time: f64, state: WalkState) {
        if !time.is_finite() || !state.is_finite() {
            return;
        }
        let at = self.states.partition_point(|(t, _)| *t < time);
        if self.states.get(at).is_some_and(|(t, _)| *t == time) {
            return;
        }
        self.states.insert(at, (time, state));
        if self.states.len() > MOST {
            self.states.pop_front();
        }
    }

    /// The newest state, as it came.
    pub fn newest(&self) -> Option<&WalkState> {
        self.states.back().map(|(_, s)| s)
    }

    /// How the person is to be shown. `now` is the time by the clock of the states at which the vehicles in `world` are where
    /// they are, and `delay` how much earlier the person is shown ([`DELAY`]). `None` while nothing is known, or when their
    /// vehicle isn't there.
    pub fn sample(&mut self, now: f64, delay: f64, world: &WalkWorld) -> Option<WalkState> {
        let time = now - delay;
        // one state before the time shown is kept
        while self.states.get(1).is_some_and(|(t, _)| *t <= time) {
            self.states.pop_front();
        }
        let (ta, a) = *self.states.front()?;
        let mut state = match self.states.get(1) {
            Some((tb, b)) if time > ta => {
                let share = ((time - ta) / (tb - ta)).clamp(0.0, 1.0);
                between(&a, b, share, tb - ta, ta - now, world)
            }
            _ => {
                let on = (time - ta).clamp(0.0, GO_ON);
                let mut s = a;
                if matches!(a.posture, Posture::Ground | Posture::Moving) {
                    s.position += lift(flat(a.velocity), 0.0) * on;
                }
                if time - ta > GO_ON {
                    s.velocity = DVec3::ZERO;
                }
                s
            }
        };
        world.pose(state.frame)?;
        self.settle(time, &mut state, world);
        self.shown = Some((time, state));
        Some(state)
    }

    /// Somebody seen late in a train which isn't late is a little further along than on the platform. That is spread over the
    /// moment after they change from one to the other.
    fn settle(&mut self, time: f64, state: &mut WalkState, world: &WalkWorld) {
        let Some((last, shown)) = self.shown else {
            return;
        };
        let dt = (time - last).clamp(0.0, 1.0);
        if shown.frame != state.frame {
            self.off = match world.relative(shown.frame, state.frame) {
                Some(r) => {
                    let went = r.rotation * shown.velocity * dt;
                    r.to_parent(shown.position) + went - state.position
                }
                None => DVec3::ZERO,
            };
            if self.off.length() > PUT {
                self.off = DVec3::ZERO;
            }
        }
        self.off *= math::exp(-SETTLE * dt);
        if self.off.length() < 1e-4 {
            self.off = DVec3::ZERO;
        }
        state.position += self.off;
        // the feet take a stair at once, the body doesn't
        if shown.frame == state.frame && (shown.posture, state.posture) == (Posture::Ground, Posture::Ground)
        {
            let went = state.position - shown.position;
            let most = 1.5 * dt + flat(went).length();
            let late = went.y.clamp(-most, most) - went.y;
            if late.abs() < 0.5 {
                state.position.y += late;
                self.off.y += late;
            }
        }
    }
}

/// `since` is when the first state was true, counted from now, in seconds.
fn between(a: &WalkState, b: &WalkState, share: f64, apart: f64, since: f64, world: &WalkWorld) -> WalkState {
    let then = |f: Frame| match f {
        Frame::World => Some(Pose::IDENTITY),
        Frame::Vehicle(id) => Some(world.vehicle(id)?.motion().pose_in(since)),
    };
    let relative = if a.frame == b.frame {
        Some(Pose::IDENTITY)
    } else {
        then(b.frame)
            .zip(then(a.frame))
            .map(|(new, old)| compose(&inverse(&new), &old))
    };
    let Some(relative) = relative else {
        return if share < 0.5 { *a } else { *b };
    };
    let (pa, pb) = (relative.to_parent(a.position), b.position);
    let (va, vb) = if a.frame == b.frame {
        (a.velocity, b.velocity)
    } else {
        (b.velocity, b.velocity)
    };
    let ya = if a.frame == b.frame {
        a.yaw
    } else {
        yaw_of(flat(relative.rotation * lift(direction(a.yaw), 0.0)))
    };
    let near = if share < 0.5 { a } else { b };
    let far = pa.distance(pb);
    let position = if far > PUT + 2.0 * va.length().max(vb.length()) * apart {
        // put somewhere else: there is no way between the two
        return if share < 0.5 { *a } else { *b };
    } else if apart < 0.35 && far > 1e-3 && a.posture == b.posture {
        // a curve which leaves and arrives with the right speed
        let (s, s2, s3) = (share, share * share, share * share * share);
        let limit = |v: DVec3| (v * apart).clamp_length_max(2.0 * far);
        pa * (2.0 * s3 - 3.0 * s2 + 1.0)
            + limit(va) * (s3 - 2.0 * s2 + s)
            + pb * (3.0 * s2 - 2.0 * s3)
            + limit(vb) * (s3 - s2)
    } else {
        pa.lerp(pb, share)
    };
    WalkState {
        frame: b.frame,
        position,
        velocity: va.lerp(vb, share),
        yaw: wrap(ya + wrap(b.yaw - ya) * share),
        pitch: a.pitch + (b.pitch - a.pitch) * share,
        height: a.height + (b.height - a.height) * share,
        // a ladder or a seat is a number in the frame, and that of `a` may be another
        posture: if a.frame == b.frame {
            near.posture
        } else {
            b.posture
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rsz_core::VehicleId;

    fn at(z: f64) -> WalkState {
        WalkState {
            frame: Frame::World,
            position: DVec3::new(100.0, 5.0, z),
            velocity: DVec3::Z * 1.6,
            yaw: 0.0,
            pitch: 0.0,
            height: 1.75,
            posture: Posture::Ground,
        }
    }

    /// Somebody walks at 1.6 m/s, and their states come in the order of `times`, of 20 a second.
    fn walking(times: &[u32]) -> Remote {
        let mut r = Remote::new();
        for i in times {
            let t = f64::from(*i) * 0.05;
            r.push(t, at(1.6 * t));
        }
        r
    }

    fn shown(r: &mut Remote, now: f64) -> f64 {
        r.sample(now, DELAY, &WalkWorld::new()).unwrap().position.z
    }

    #[test]
    fn late_lost_and_double_states_change_nothing() {
        let all: Vec<u32> = (0..20).collect();
        let mixed = [0, 2, 1, 1, 3, 5, 6, 4, 9, 9, 8, 10, 13, 12, 19, 15];
        for times in [&all[..], &mixed[..]] {
            let mut r = walking(times);
            for i in 10..60 {
                let now = f64::from(i) / 60.0;
                let expected = 1.6 * (now - DELAY);
                assert!((shown(&mut r, now) - expected).abs() < 1e-9, "{now}");
            }
        }
    }

    #[test]
    fn goes_on_a_little_and_then_stands() {
        let mut r = walking(&[0, 1, 2]);
        let far = shown(&mut r, 0.1 + DELAY + 0.2);
        assert!((far - 1.6 * 0.3).abs() < 1e-9);
        let end = shown(&mut r, 9.0);
        assert!((end - 1.6 * 0.35).abs() < 1e-9);
        assert_eq!(
            r.sample(9.1, DELAY, &WalkWorld::new()).unwrap().velocity,
            DVec3::ZERO
        );
    }

    #[test]
    fn nothing_known_and_nonsense() {
        let mut r = Remote::new();
        assert!(r.sample(1.0, DELAY, &WalkWorld::new()).is_none());
        r.push(f64::NAN, at(0.0));
        r.push(1.0, at(f64::INFINITY));
        assert!(r.newest().is_none());
        // in a vehicle which isn't there
        r.push(
            1.0,
            WalkState {
                frame: Frame::Vehicle(VehicleId(4)),
                ..at(0.0)
            },
        );
        assert!(r.sample(1.2, DELAY, &WalkWorld::new()).is_none());
    }

    #[test]
    fn whoever_is_put_elsewhere_does_not_fly_there() {
        let mut r = Remote::new();
        r.push(0.0, at(0.0));
        r.push(0.05, at(500.0));
        for i in 0..10 {
            let z = shown(&mut r, DELAY + 0.005 * f64::from(i));
            assert!((-0.1..1.0).contains(&z) || (499.0..501.0).contains(&z), "{z}");
        }
    }

    proptest! {
        #[test]
        fn is_always_finite_and_near(
            states in prop::collection::vec((0.0..2.0_f64, -3.0..3.0_f64, -4.0..4.0_f64), 1..30),
            looks in prop::collection::vec(-1.0..4.0_f64, 1..20),
        ) {
            let mut r = Remote::new();
            for (t, z, v) in states {
                r.push(t, WalkState { velocity: DVec3::Z * v, ..at(z) });
            }
            for now in looks {
                let s = r.sample(now, DELAY, &WalkWorld::new()).unwrap();
                prop_assert!(s.is_finite());
                prop_assert!(s.position.z.abs() < 12.0, "{}", s.position.z);
            }
        }
    }
}
