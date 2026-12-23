// SPDX-License-Identifier: MPL-2.0
//! The host's look at what players say about their own person: how fast it was, and whether it can be there.

use crate::body::{Body, Obstacles, Stand};
use crate::geom::{Aabb, compose, flat, inverse};
use crate::near::Surroundings;
use crate::state::{Posture, WalkState};
use crate::world::{LadderRef, SeatRef, WalkWorld};
use rsz_core::glam::DVec3;
use rsz_core::{Frame, Pose, VehicleId};

/// How much faster than possible somebody may seem to be, since messages don't come evenly.
const EASY: f64 = 1.25;
/// So many seconds of walking may come at once after a pause of the connection.
const PAUSE: f64 = 1.5;
/// Upwards, m/s: running up stairs.
const RISE: f64 = 4.0;
/// Two places further apart than this say nothing about walls between them, m.
const STRETCH: f64 = 0.6;

/// Why a state isn't believed.
#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
pub enum Refusal {
    /// A number in it is none.
    #[error("the state holds something which is no number")]
    NotNumbers,
    /// There is no vehicle of this number.
    #[error("the person is in vehicle {0}, which isn't there")]
    NoVehicle(u32),
    /// They went further than anybody does in the time.
    #[error("the person went {went:.1} m, but {allowed:.1} m were possible")]
    TooFast {
        /// m
        went: f64,
        /// m
        allowed: f64,
    },
    /// There is a wall between this place and the last one.
    #[error("the person went through a wall")]
    ThroughWall,
    /// The seat or ladder of this number is too far from where they were.
    #[error("the person holds seat or ladder {0}, which isn't there or is too far away")]
    OutOfReach(u16),
    /// They are below everything one could stand on.
    #[error("the person is under the ground")]
    UnderGround,
}

/// Follows one player's person on the host.
#[derive(Clone, Copy, Debug)]
pub struct Checker {
    last: WalkState,
    /// How far the person may go now, m.
    spare: f64,
    /// And how far up.
    spare_up: f64,
    /// What is left of the speed of a train they jumped off, m/s.
    carried: f64,
}

impl Checker {
    /// `state` is where the host itself put the person.
    pub fn new(state: WalkState) -> Self {
        Self {
            last: state,
            spare: 1.0,
            spare_up: 1.5,
            carried: 0.0,
        }
    }

    /// The last state which was believed. A refused player is sent back here.
    pub fn last(&self) -> &WalkState {
        &self.last
    }

    /// Believes a state, or says why not. `dt` is the time since the last one which was believed, by the clock of the host.
    pub fn check(
        &mut self,
        state: &WalkState,
        dt: f64,
        world: &WalkWorld,
        body: &Body,
    ) -> Result<(), Refusal> {
        if !state.is_finite() {
            return Err(Refusal::NotNumbers);
        }
        let dt = if dt.is_finite() { dt.clamp(0.0, 10.0) } else { 0.0 };
        let Some(before) = self.before(state.frame, dt, world) else {
            let Frame::Vehicle(VehicleId(id)) = state.frame else {
                return Err(Refusal::NotNumbers);
            };
            return Err(Refusal::NoVehicle(id));
        };
        // the last state, seen from the frame of the new one
        let from = before.to_parent(self.last.position);
        let carried = if self.last.frame == state.frame {
            self.carried
        } else {
            let at = |f: Frame, p: DVec3| world.frame_velocity(f, p).unwrap_or(DVec3::ZERO);
            let relative = at(self.last.frame, self.last.position) - at(state.frame, state.position);
            flat(relative).length()
        };
        let speed = EASY * body.run_speed.max(carried + body.walk_speed);
        let spare = (self.spare + speed * dt).min(speed * PAUSE);
        let spare_up = (self.spare_up + RISE * dt).min(RISE * PAUSE);
        let (went, up) = (flat(state.position - from).length(), state.position.y - from.y);
        if went > spare || up > spare_up {
            return Err(Refusal::TooFast {
                went: went.max(up),
                allowed: if went > spare { spare } else { spare_up },
            });
        }
        self.possible(state, from, world, body)?;
        *self = Self {
            last: *state,
            spare: spare - went,
            spare_up: spare_up - up.max(0.0),
            carried: match state.posture {
                Posture::Air => carried,
                _ => (carried - 0.8 * body.skid * dt).max(0.0),
            },
        };
        Ok(())
    }

    /// The pose of the last frame in another one when the last state was true.
    fn before(&self, frame: Frame, dt: f64, world: &WalkWorld) -> Option<Pose> {
        if frame == self.last.frame {
            return world.pose(frame).map(|_| Pose::IDENTITY);
        }
        let then = |f: Frame| match f {
            Frame::World => Some(Pose::IDENTITY),
            Frame::Vehicle(id) => Some(world.vehicle(id)?.motion().pose_in(-dt)),
        };
        let new = then(frame)?;
        // the vehicle they were in may be gone by now: then there is nothing to compare with but the vehicle they are in
        Some(then(self.last.frame).map_or(Pose::IDENTITY, |old| compose(&inverse(&new), &old)))
    }

    fn possible(
        &self,
        state: &WalkState,
        from: DVec3,
        world: &WalkWorld,
        body: &Body,
    ) -> Result<(), Refusal> {
        let near = |place: DVec3, reach: f64| place.distance(state.position) < reach;
        match (state.posture, state.frame) {
            (Posture::Sitting(seat), frame) => {
                let there = match frame {
                    Frame::Vehicle(vehicle) => world.seat(SeatRef { vehicle, seat }),
                    Frame::World => None,
                };
                return match there {
                    Some(s) if near(s.position, 0.1) => Ok(()),
                    _ => Err(Refusal::OutOfReach(seat)),
                };
            }
            (Posture::Ladder(ladder), frame) => {
                return match world.ladder(LadderRef { frame, ladder }) {
                    Some(l) if near(l.at(state.position.y), 1.0) => Ok(()),
                    _ => Err(Refusal::OutOfReach(ladder)),
                };
            }
            // up an edge or into a seat the way isn't on the feet
            (Posture::Moving, _) => return Ok(()),
            _ => {}
        }
        if state.frame == Frame::World
            && world
                .ground()
                .lowest(state.position)
                .is_some_and(|low| state.position.y < low - 6.0)
        {
            return Err(Refusal::UnderGround);
        }
        let on_feet = !matches!(
            self.last.posture,
            Posture::Moving | Posture::Sitting(_) | Posture::Ladder(_)
        );
        if on_feet && flat(state.position - from).length() < STRETCH {
            // only what reaches from the knees to the chest at both places counts: no step, no beam
            let stand = Stand {
                low: from.y.max(state.position.y) + body.step + 0.1,
                top: from.y.min(state.position.y) + 0.65 * body.crouch_height,
            };
            if stand.top > stand.low + 0.1 {
                let region = Aabb::of([
                    from,
                    state.position,
                    from + DVec3::Y * body.height,
                    state.position + DVec3::Y * body.height,
                ])
                .inflate(DVec3::splat(0.1));
                let around = Surroundings::gather(world, state.frame, state.position, &region);
                // here a door may already be shut which was still open where the player is
                let moving: Vec<usize> = (0..around.doors.len())
                    .filter(|i| {
                        let d = &around.doors[*i];
                        d.gap.1 - d.gap.0 > 0.0
                    })
                    .collect();
                let to = flat(state.position);
                let walls = Obstacles::new(&around, body, stand, to, STRETCH, &moving);
                if walls.crosses(flat(from), to) {
                    return Err(Refusal::ThroughWall);
                }
            }
        }
        Ok(())
    }
}
