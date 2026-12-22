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
        if shown.frame == state.frame && (shown.posture, state.posture) == (Posture::Ground, Posture::Ground) {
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
    let (va, vb) = if a.frame == b.frame { (a.velocity, b.velocity) } else { (b.velocity, b.velocity) };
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
        posture: if a.frame == b.frame { near.posture } else { b.posture },
    }
}
