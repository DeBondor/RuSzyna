// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/flankcontact.h, vehicle/flankcontact.cpp
//! Vehicles on the rails running into each other from the side, at a switch and on its tracks up to the fouling point.
//!
//! The search of the neighbours along the track meets the vehicles in line with each other only; two on the two ways of a
//! switch, or on the two tracks beyond it, meet here by their bodies.
//!
//! Neither leaves its rails in the contact, so what gives is the body. A side hit by the corner of another vehicle crushes at a
//! low force ([`SIDE_CRUSH`]), deeper in, past the side wall, the floor takes up to the force an end crushes at
//! ([`END_CRUSH`]). The force rises over the first [`CRUSH_RAMP`] of the overlap, so a graze pushes little, and it is no more
//! than stops the two closing in within the step. It is the same whatever the step is.
//!
//! Along the rails it slows a vehicle down or speeds it up, across them it loads its wheels. A vehicle whose corner is in the
//! contact is turned by the push: its leading wheels climb at Nadal's limit held over the window of EN 14363, or at three times
//! that at once. One hit along its side moves across bodily, and only three times the limit takes it off. So the corner that
//! strikes derails and the train struck along its side stays on the rails with its side torn.

pub mod fouling;
pub mod zones;

use rsz_core::GRAVITY;
use rsz_core::glam::DVec3;
use rsz_dynamics::derailment::{CLIMBING_LIMIT, Stretch, WINDOW};
use serde::{Deserialize, Serialize};

use rsz_physics::offtrack::contact::{CONTACT_FRICTION, Contact, Footprint};

use crate::num::{left_of, lerp, level_unit};

/// How far the ends of two vehicles in line go into each other and are still ends meeting \[m\].
pub const END_REACH: f64 = 2.0;
/// How far apart across the ends of two vehicles can be and still meet by their buffers \[m\]: 1.75 m between the two buffers
/// of an end, and the width of a buffer head.
pub const BUFFER_REACH: f64 = 2.2;
/// The force the side of a body is pushed in at, as far as its side wall goes \[N\]. No standard gives one: set so that a
/// coach of 40 to 50 t hit at its middle keeps its wheels below Nadal's limit, as in the accidents known.
pub const SIDE_CRUSH: f64 = 0.25e6;
/// How deep the side wall goes \[m\].
pub const SIDE_DEPTH: f64 = 0.5;
/// The force an end crushes at, and the floor of a body behind its side wall \[N\].
pub const END_CRUSH: f64 = 2.0e6;
/// The overlap the force rises over \[m\].
pub const CRUSH_RAMP: f64 = 0.1;
/// How near its end a contact is at the corner of a body \[m\].
pub const CORNER_REACH: f64 = 1.5;

/// A vehicle where it stands, seen from above.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    /// Its middle.
    pub position: DVec3,
    /// The way its front faces.
    pub front: DVec3,
    /// Over the buffers \[m\].
    pub length: f64,
}

/// Whether two vehicles meet by their ends: the ends facing each other less than [`BUFFER_REACH`] apart across, and the two
/// apart along the first by about their half lengths. Side by side they do not, whichever way they go.
pub fn ends_meet(first: &Placed, second: &Placed) -> bool {
    let front = level_unit(first.front, DVec3::Z);
    let other_front = level_unit(second.front, DVec3::Z);
    let apart = DVec3::new(
        second.position.x - first.position.x,
        0.0,
        second.position.z - first.position.z,
    );
    // the end of each that faces the other
    let end = front
        * if apart.dot(front) >= 0.0 {
            0.5 * first.length
        } else {
            -0.5 * first.length
        };
    let other_end = apart
        + other_front
            * if apart.dot(other_front) <= 0.0 {
                0.5 * second.length
            } else {
                -0.5 * second.length
            };
    let between = other_end - end;
    let in_line = between.dot(left_of(front)).abs() < BUFFER_REACH
        && between.dot(left_of(other_front)).abs() < BUFFER_REACH;
    in_line && apart.dot(front).abs() >= 0.5 * (first.length + second.length) - END_REACH
}

/// Whether the search of the neighbours of the first vehicle, which goes over a switch by one way, goes past the second one,
/// which is there on another: beside it, not ahead of it. A way not known is any one.
pub fn passes_by(path: Option<u8>, other_path: Option<u8>, first: &Placed, second: &Placed) -> bool {
    match (path, other_path) {
        (Some(path), Some(other)) if path != other => !ends_meet(first, second),
        _ => false,
    }
}

/// A vehicle on the rails in a contact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    /// All of it \[kg\], for the force along its rails.
    pub mass: f64,
    /// On the wheels, without the rotating masses \[kg\], for the load of a wheel.
    pub wheel_mass: f64,
    pub axles: i32,
    /// Between the bogie pivots, or the outer axles without bogies \[m\].
    pub pivots: f64,
    pub print: Footprint,
    /// Along its rails, level, the way its front faces.
    pub guide: DVec3,
    /// Along the guide \[m/s\].
    pub speed: f64,
}

/// What a contact does to one of the two.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Load {
    /// The force along its rails, along its guide positive \[N\].
    pub along: f64,
    /// Across them, to the left of its guide positive \[N\].
    pub across: f64,
    /// Y/Q of the wheel the push across loads most.
    pub ratio: f64,
    /// The contact is at its end: the push turns it, and it climbs at Nadal's limit.
    pub corner: bool,
}

/// What comes of a contact in a step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Response {
    /// Pressing the two apart \[N\].
    pub force: f64,
    /// The speed they close in at across the contact \[m/s\], none when parting.
    pub closing: f64,
    pub first: Load,
    pub second: Load,
}

impl Body {
    /// The inverse of the mass it moves with the way of a direction: along its rails only.
    fn inverse_mass(&self, direction: DVec3) -> f64 {
        if self.mass <= 0.0 {
            return 0.0;
        }
        let along = direction.dot(self.guide);
        along * along / self.mass
    }

    /// The force the face the contact pushes in gives way at \[N\].
    fn face_force(&self, normal: DVec3, depth: f64) -> f64 {
        if normal.dot(self.print.axis).abs() >= std::f64::consts::FRAC_1_SQRT_2 {
            END_CRUSH
        } else if depth <= SIDE_DEPTH {
            SIDE_CRUSH
        } else {
            lerp(
                SIDE_CRUSH,
                END_CRUSH,
                ((depth - SIDE_DEPTH) / SIDE_DEPTH).min(1.0),
            )
        }
    }

    /// A force along and across its rails, and what it does to its wheels.
    fn load(&self, force: DVec3, point: DVec3) -> Load {
        let across = force.dot(left_of(self.guide));
        let offset = DVec3::new(point.x - self.print.centre.x, 0.0, point.z - self.print.centre.z);
        let along = offset.dot(self.print.axis);
        Load {
            along: force.dot(self.guide),
            across,
            ratio: self.climb_ratio(across, along),
            corner: along.abs() >= self.print.half_length - CORNER_REACH,
        }
    }

    /// Y/Q of the wheel of the end pushed across with a force \[N\] so far from its middle \[m\].
    pub fn climb_ratio(&self, across: f64, along: f64) -> f64 {
        let axles = f64::from(self.axles.max(2));
        let wheel_load = self.wheel_mass * GRAVITY / (2.0 * axles);
        if wheel_load <= 0.0 {
            return 0.0;
        }
        // the push of that end is taken by the axles under it, half of them, each by its flanging wheel
        let pivots = if self.pivots > 0.0 {
            self.pivots
        } else {
            self.print.half_length
        };
        end_share(along, pivots) * across.abs() / (0.5 * axles).max(1.0) / wheel_load
    }
}

/// The share of a push across a body so far from its middle \[m\] that the end nearer to it takes: rigid, on two bogies.
pub fn end_share(along: f64, pivots: f64) -> f64 {
    if pivots <= 1e-3 {
        1.0
    } else {
        0.5 + along.abs() / pivots
    }
}

/// The force the faces of the two give way at \[N\], that of the weaker one.
pub fn crush_force(contact: &Contact, first: &Body, second: &Body) -> f64 {
    let weaker = first
        .face_force(contact.normal, contact.depth)
        .min(second.face_force(contact.normal, contact.depth));
    weaker * (contact.depth.max(0.0) / CRUSH_RAMP).min(1.0)
}

/// The force of a contact over a step \[s\]: the two apart along its normal, and the friction of the sides sliding along each
/// other.
pub fn respond(contact: &Contact, first: &Body, second: &Body, dt: f64) -> Response {
    let normal = level_unit(contact.normal, DVec3::Z);
    let relative = second.guide * second.speed - first.guide * first.speed;
    let closing = -relative.dot(normal);
    if closing <= 0.0 || dt <= 0.0 || contact.depth <= 0.0 {
        // parting, or sliding along each other only: a crushed side does not spring back
        return Response {
            first: first.load(DVec3::ZERO, contact.point),
            second: second.load(DVec3::ZERO, contact.point),
            ..Response::default()
        };
    }
    // no more than stops the closing within the step: the bodies don't bounce off each other
    let inverse = first.inverse_mass(normal) + second.inverse_mass(normal);
    let mut force = crush_force(contact, first, second);
    if inverse > 0.0 {
        force = force.min(closing / (inverse * dt));
    }
    let mut on_second = normal * force;
    let sliding = relative + normal * closing;
    let slide = sliding.length();
    if slide > 1e-6 {
        let way = sliding / slide;
        let inverse = first.inverse_mass(way) + second.inverse_mass(way);
        let mut friction = CONTACT_FRICTION * force;
        if inverse > 0.0 {
            friction = friction.min(slide / (inverse * dt));
        }
        on_second -= way * friction;
    }
    Response {
        force,
        closing,
        first: first.load(-on_second, contact.point),
        second: second.load(on_second, contact.point),
    }
}

/// Whether the wheels of a vehicle in a contact climbed the rail, step by step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Climb {
    window: Stretch,
}

impl Climb {
    /// True once they did, as the vehicle rolled so far in the step \[m\].
    pub fn update(&mut self, pushed: &Load, travel: f64) -> bool {
        let climbs = pushed.corner && pushed.ratio >= CLIMBING_LIMIT;
        let climbed = self.window.update(climbs, travel, WINDOW);
        climbed || pushed.ratio >= 3.0 * CLIMBING_LIMIT
    }

    /// How far they climb already \[m\].
    pub fn distance(&self) -> f64 {
        self.window.distance()
    }
}

#[cfg(test)]
mod tests;
