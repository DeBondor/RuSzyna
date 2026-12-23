// SPDX-License-Identifier: MPL-2.0
//! Off the feet: jumps, falls, leaving a vehicle, being struck by one, and the way back for whoever fell out of the world.

use crate::body::{FIRM, Obstacles, Stand, Support, TOUCH, find_support, room_above};
use crate::geom::{Aabb, flat};
use crate::near::Surroundings;
use crate::person::{Mode, WalkEvent};
use crate::step::{Going, Stepper, UNSTEADY};
use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{Frame, GRAVITY};

/// How far the legs are pulled up in a jump, m.
const TUCK: f64 = 0.25;
/// A vehicle slower than this pushes a person ahead of itself; a faster one strikes, m/s.
const STRIKES: f64 = 2.0;

impl Stepper<'_> {
    pub(crate) fn move_in_air(&mut self, near: &Surroundings, going: &Going) {
        let (h, delta) = (going.h, going.all * going.h);
        let world_without_ground =
            self.w.frame == Frame::World && !self.world.ground().covers(self.w.position);
        if world_without_ground && near.triangles.is_empty() {
            // the ground isn't loaded yet: wait for it instead of falling through
            self.w.velocity = DVec3::ZERO;
            return;
        }
        let body = self.body;
        let feet = self.w.position.y;
        let rise = (self.w.velocity.y - 0.5 * GRAVITY * h) * h;
        self.w.velocity.y = (self.w.velocity.y - GRAVITY * h).max(-60.0);
        self.w.falling += h;
        let from = going.from;
        let stand = Stand {
            low: feet + rise.min(0.0) + TUCK,
            top: feet + rise.max(0.0) + self.w.height,
        };
        let shape = *self.shape(self.w.slim);
        let obstacles = Obstacles::new(near, &shape, stand, from, delta.length() + 0.1, &going.skip);
        let at = obstacles.slide(from, delta, shape.radius);
        self.arrive(near, going, at);
        let at = flat(self.w.position);
        let mut y = feet + rise;
        if rise > 0.0 {
            let room = room_above(near, body, at, feet + self.w.height, rise);
            if room < rise {
                y = feet + room;
                self.w.velocity.y = 0.0;
            }
        }
        let frame = self.w.frame;
        let (firm, other) = find_support(near, body, at, (y, feet + TUCK), |o| Self::is_own(frame, near, o));
        let other = other.filter(|o| rise <= 0.0 && firm.is_none_or(|f| o.height > f.height + 0.1));
        if let Some(s) = other {
            self.w.step_to(s.height);
            if s.normal.y >= FIRM {
                self.land(near, s);
                return;
            }
            // down the slope, not into it
            let v = self.w.velocity;
            self.w.velocity = (v - s.normal * v.dot(s.normal).min(0.0)) / (1.0 + 0.5 * h);
            self.w.unsteady += h;
            if self.w.unsteady >= UNSTEADY && self.w.velocity.length() < 0.6 {
                self.land(near, s);
            }
            return;
        }
        match firm {
            Some(s) => self.land(near, s),
            None => self.w.position.y = y,
        }
    }

    pub(crate) fn land(&mut self, near: &Surroundings, s: Support) {
        let at = flat(self.w.position);
        let speed = -self.w.velocity.y;
        let stand = Stand {
            low: s.height + self.body.step,
            top: s.height + self.w.height,
        };
        let there = Obstacles::new(near, self.shape(self.w.slim), stand, at, 0.3, &[]);
        if there.depth(there.slide(at, DVec2::ZERO, self.body.radius)) > TOUCH {
            self.w.height = self.body.crouch_height;
        }
        self.stand_on(near, s);
        self.events.push(WalkEvent::Landed {
            speed: speed.max(0.0),
        });
    }

    /// Somebody in the air beside a vehicle belongs to the world again, and keeps the speed of the train.
    pub(crate) fn leave_vehicle(&mut self, near: &Surroundings) {
        let Frame::Vehicle(id) = self.w.frame else {
            return;
        };
        if self.w.mode != Mode::Air {
            return;
        }
        for i in 0..near.bridges.len() {
            let along = near.bridges[i].bridge.along(self.w.position);
            if near.bridges[i].bridge.vehicles.contains(&id) && (-0.3..1.3).contains(&along) {
                if let Some(frame) = Self::bridge_frame(self.w.frame, near, i, self.w.position) {
                    self.go_to(frame);
                }
                return;
            }
        }
        if let Some(v) = self.world.vehicle(id) {
            let (hull, p) = (&v.walk.hull, self.w.position);
            let beside = p.x < hull.min.x - 0.05
                || p.x > hull.max.x + 0.05
                || p.z < hull.min.z - 0.05
                || p.z > hull.max.z + 0.05;
            if beside && !v.walk.grid.is_inside(p) {
                self.go_to(Frame::World);
            }
        }
    }

    /// Puts back whoever fell out of the world.
    pub(crate) fn rescue(&mut self) {
        if self.w.mode != Mode::Air {
            return;
        }
        let p = self.w.position;
        let gone = match self.w.frame {
            Frame::Vehicle(id) => self.world.vehicle(id).is_some_and(|v| {
                let g = &v.walk.grid;
                g.is_inside(self.w.safe) && g.lowest().is_some_and(|low| p.y < low - 1.0)
            }),
            Frame::World => {
                self.w.falling > 10.0 || self.world.ground().lowest(p).is_some_and(|low| p.y < low - 5.0)
            }
        };
        if gone {
            let eyes = self.w.eyes();
            self.w.position = self.w.safe;
            self.w.velocity = DVec3::ZERO;
            self.w.mode = Mode::Ground;
            self.w.falling = 0.0;
            self.w.keep_eyes(&eyes);
            self.w.sway = DVec3::ZERO;
            self.events.push(WalkEvent::Rescued);
        }
    }

    /// Whether the end of a moving vehicle hit the person in this piece of a step.
    pub(crate) fn struck(&mut self, h: f64) -> bool {
        let feet = self.w.position;
        let region = Aabb::new(feet, feet + DVec3::Y * self.w.height).inflate(DVec3::splat(self.body.radius));
        let mut hit = None;
        self.world.vehicles_near(&region, |id, v| {
            let m = v.motion();
            let relative = m.velocity_at(feet) - self.w.velocity;
            if hit.is_some() || relative.length_squared() < STRIKES * STRIKES {
                return;
            }
            let (now, before) = (m.pose.to_local(feet), m.pose_in(-h).to_local(feet));
            let hull = v.walk().hull;
            // the sides of the body are for the walls of the mesh: a person close to a passing train isn't hit
            let room = Aabb::new(
                DVec3::new(
                    hull.min.x + 0.2,
                    hull.min.y - self.w.height,
                    hull.min.z - self.body.radius,
                ),
                DVec3::new(hull.max.x - 0.2, hull.max.y, hull.max.z + self.body.radius),
            );
            let was_past_end = before.z > hull.max.z || before.z < hull.min.z;
            if room.contains(now) && was_past_end {
                let side = if now.x < 0.0 {
                    hull.min.x - 0.35
                } else {
                    hull.max.x + 0.35
                };
                let aside = m.pose.to_parent(DVec3::new(side, now.y, now.z));
                hit = Some((id, relative.length(), DVec3::new(aside.x, feet.y, aside.z)));
            }
        });
        let Some((vehicle, speed, aside)) = hit else {
            return false;
        };
        let eyes = self.w.eyes();
        self.w.position = aside;
        self.w.velocity = DVec3::ZERO;
        self.w.mode = Mode::Air;
        self.w.keep_eyes(&eyes);
        self.events.push(WalkEvent::Struck { vehicle, speed });
        true
    }
}
