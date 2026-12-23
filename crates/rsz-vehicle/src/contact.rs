// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/derailmotion.h, vehicle/derailmotion.cpp (contacts)
//! The bodies of two vehicles in each other: where each stands on the ground, how deep they overlap and the impulse of the
//! hit.
//!
//! Used for vehicles off the track, for those side by side at a switch ([`crate::flank`]) and for road vehicles
//! ([`crate::road`]).

use rsz_core::glam::DVec3;
use rsz_core::math;
use rsz_core::GRAVITY;

/// How far the buffers and the coupling stand out of the body at each end \[m\]: two ends meeting through their buffers do not
/// touch as bodies until the buffers are pressed in by that.
pub const BUFFER_LENGTH: f64 = 0.6;
/// The least overlap in height two bodies run into each other with \[m\]: lower, one goes over the other.
pub const HEIGHT_OVERLAP: f64 = 0.2;
/// The bodies part after a hit with this share of the speed they met at.
pub const RESTITUTION: f64 = 0.2;
/// The friction of the side of one body sliding along the other.
pub const FRICTION: f64 = 0.3;
/// The overlap left alone after a hit \[m\].
pub const SLOP: f64 = 0.02;
/// The share of the overlap past [`SLOP`] taken out in a step by moving the bodies apart.
pub const CORRECTION: f64 = 0.8;

/// To the left of a level direction.
pub(crate) fn left_of(way: DVec3) -> DVec3 {
    DVec3::new(way.z, 0.0, -way.x)
}

/// How a body lies: the origin of its model at the height of the rails, its axes and how much shorter its ends are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lying {
    /// \[m\]
    pub position: DVec3,
    /// The way the front faces.
    pub front: DVec3,
    /// To its left.
    pub left: DVec3,
    /// To its roof.
    pub up: DVec3,
    /// Crushed at the front and at the rear \[m\].
    pub crushed: [f64; 2],
}

/// The rectangle under the box of a body, seen from above, and the height it reaches from and to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footprint {
    /// Of the rectangle, level.
    pub centre: DVec3,
    /// Along the body, level.
    pub axis: DVec3,
    /// \[m\]
    pub half_length: f64,
    /// \[m\]
    pub half_width: f64,
    /// The lowest point of the box \[m\].
    pub low: f64,
    /// The highest one \[m\].
    pub high: f64,
}

impl Default for Footprint {
    fn default() -> Self {
        Self {
            centre: DVec3::ZERO,
            axis: DVec3::Z,
            half_length: 10.0,
            half_width: 1.5,
            low: 0.0,
            high: 4.0,
        }
    }
}

impl Footprint {
    /// Of a body of a length over the buffers, a width and a height above the rails.
    pub fn of(lying: &Lying, length: f64, width: f64, height: f64) -> Self {
        let axis = crate::num::level_unit(lying.front, DVec3::Z);
        let left = left_of(axis);
        let flat = math::hypot(lying.front.x, lying.front.z).max(0.1);
        let [crushed_front, crushed_rear] = lying.crushed.map(|depth| depth.max(0.0));
        let half_length = (0.5 * (length - crushed_front - crushed_rear) - BUFFER_LENGTH).max(0.5) * flat;
        // the corners of its cross section, from the rails to the roof, as it is rolled
        let (mut low, mut high) = (f64::MAX, f64::MIN);
        let (mut most_left, mut most_right) = (f64::MIN, f64::MAX);
        for across in [-0.5 * width, 0.5 * width] {
            for up in [0.0, height] {
                let offset = lying.left * across + lying.up * up;
                let aside = offset.dot(left);
                most_left = most_left.max(aside);
                most_right = most_right.min(aside);
                low = low.min(lying.position.y + offset.y);
                high = high.max(lying.position.y + offset.y);
            }
        }
        // pitched, the ends rise and drop by the slope over half its length
        let rise = lying.front.y.abs() / flat * half_length;
        Self {
            // the crushed ends move the middle of what is left away from the end crushed more
            centre: DVec3::new(lying.position.x, 0.0, lying.position.z)
                + left * (0.5 * (most_left + most_right))
                + axis * (0.5 * (crushed_rear - crushed_front) * flat),
            axis,
            half_length,
            half_width: 0.5 * (most_left - most_right),
            low: low - rise,
            high: high + rise,
        }
    }

    /// The corners, in turn round it.
    fn corners(&self) -> [DVec3; 4] {
        let along = self.axis * self.half_length;
        let across = left_of(self.axis) * self.half_width;
        [
            self.centre + along + across,
            self.centre + along - across,
            self.centre - along - across,
            self.centre - along + across,
        ]
    }

    /// Whether a point is inside it, seen from above.
    fn holds(&self, point: DVec3) -> bool {
        let offset = level_offset(self.centre, point);
        offset.dot(self.axis).abs() <= self.half_length
            && offset.dot(left_of(self.axis)).abs() <= self.half_width
    }
}

fn level_offset(from: DVec3, to: DVec3) -> DVec3 {
    DVec3::new(to.x - from.x, 0.0, to.z - from.z)
}

/// Two bodies in each other.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Contact {
    /// The least the rectangles overlap across any of their sides \[m\].
    pub depth: f64,
    /// The way out of the first into the second, level.
    pub normal: DVec3,
    /// Where they touch.
    pub point: DVec3,
}

/// Whether two bodies are in each other, and how.
pub fn collide(first: &Footprint, second: &Footprint) -> Option<Contact> {
    if first.high.min(second.high) - first.low.max(second.low) < HEIGHT_OVERLAP {
        // one goes over the other
        return None;
    }
    // the separating axes: the sides of both rectangles; the one they overlap least across is the way out
    let (one, two) = (first.corners(), second.corners());
    let apart = level_offset(first.centre, second.centre);
    let (mut depth, mut normal) = (f64::MAX, DVec3::X);
    for axis in [first.axis, left_of(first.axis), second.axis, left_of(second.axis)] {
        let spread = |corners: &[DVec3; 4]| {
            corners.iter().fold((f64::MAX, f64::MIN), |(low, high), corner| {
                let along = corner.dot(axis);
                (low.min(along), high.max(along))
            })
        };
        let ((low1, high1), (low2, high2)) = (spread(&one), spread(&two));
        let overlap = high1.min(high2) - low1.max(low2);
        // not a number: nowhere, so not in each other
        if overlap.is_nan() || overlap <= 0.0 {
            return None;
        }
        if overlap < depth {
            depth = overlap;
            normal = if apart.dot(axis) >= 0.0 { axis } else { -axis };
        }
    }
    // the middle of the corners of each inside the other
    let inside = one
        .iter()
        .filter(|corner| second.holds(**corner))
        .chain(two.iter().filter(|corner| first.holds(**corner)));
    let (sum, count) = inside.fold((DVec3::ZERO, 0), |(sum, count), corner| (sum + *corner, count + 1));
    let mut point = if count > 0 {
        sum / f64::from(count)
    } else {
        // two long sides across each other, no corner inside the other: between the middles
        0.5 * (first.centre + second.centre)
    };
    point.y = 0.0;
    Some(Contact { depth, normal, point })
}

/// A body in a contact, for the impulse of the hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moving {
    /// \[kg\], none for one which does not move.
    pub mass: f64,
    /// Its middle.
    pub base: DVec3,
    /// Of its middle \[m/s\].
    pub velocity: DVec3,
    /// How fast it turns \[rad/s\], to the left positive.
    pub yaw_rate: f64,
    /// The square of its radius of gyration about the vertical \[m2\].
    pub gyration: f64,
    /// On its track it moves only along it, and does not turn: the way of the track.
    pub guide: Option<DVec3>,
}

/// About the vertical, to the left positive.
fn cross_up(arm: DVec3, force: DVec3) -> f64 {
    arm.z * force.x - arm.x * force.z
}

impl Moving {
    /// The inverse of the mass it moves with at a point the way of a direction.
    fn inverse_mass(&self, point: DVec3, direction: DVec3) -> f64 {
        if self.mass <= 0.0 {
            return 0.0;
        }
        if let Some(guide) = self.guide {
            let along = direction.dot(guide);
            return along * along / self.mass;
        }
        let turning = cross_up(level_offset(self.base, point), direction);
        (1.0 + turning * turning / self.gyration.max(1e-3)) / self.mass
    }

    /// The velocity of a point of it \[m/s\].
    pub fn velocity_at(&self, point: DVec3) -> DVec3 {
        if self.guide.is_some() {
            return self.velocity;
        }
        self.velocity + self.yaw_rate * left_of(level_offset(self.base, point))
    }

    /// What an impulse at a point changes its velocity \[m/s\] and its yaw rate \[rad/s\] by.
    pub fn change(&self, impulse: DVec3, point: DVec3) -> (DVec3, f64) {
        if self.mass <= 0.0 {
            return (DVec3::ZERO, 0.0);
        }
        if let Some(guide) = self.guide {
            return (guide * (impulse.dot(guide) / self.mass), 0.0);
        }
        let arm = level_offset(self.base, point);
        (
            DVec3::new(impulse.x, 0.0, impulse.z) / self.mass,
            cross_up(arm, impulse) / (self.mass * self.gyration.max(1e-3)),
        )
    }
}

/// The impulse on the second body of a contact \[N s\], the first gets the opposite one: it stops the two closing in on each
/// other at the point, parting them with the restitution, and the friction holds them sliding along each other.
pub fn impulse(contact: &Contact, first: &Moving, second: &Moving, restitution: f64) -> DVec3 {
    let normal = contact.normal;
    let relative = second.velocity_at(contact.point) - first.velocity_at(contact.point);
    let closing = relative.dot(normal);
    if closing >= 0.0 {
        // parting already
        return DVec3::ZERO;
    }
    let inverse = first.inverse_mass(contact.point, normal) + second.inverse_mass(contact.point, normal);
    if inverse <= 0.0 {
        return DVec3::ZERO;
    }
    let push = -(1.0 + restitution) * closing / inverse;
    let mut result = normal * push;
    // the friction of the sides, no more than stops the sliding
    let sliding = relative - normal * closing;
    let slide = sliding.length();
    if slide > 1e-6 {
        let along = sliding / slide;
        let inverse = first.inverse_mass(contact.point, along) + second.inverse_mass(contact.point, along);
        if inverse > 0.0 {
            result -= along * (FRICTION * push).min(slide / inverse);
        }
    }
    result
}

/// The Y/Q of the leading wheel of an end which is pulled or pushed with a force \[N\] at an angle \[rad\] to its axis: the
/// part across, taken by the axles of that end, half of them, against the load of a wheel of a vehicle of the mass \[kg\].
pub fn pull_ratio(force: f64, angle: f64, mass: f64, axles: i32) -> f64 {
    let axles = f64::from(axles.max(2));
    let load = mass * GRAVITY / (2.0 * axles);
    if load <= 0.0 {
        return 0.0;
    }
    (force * math::sin(angle)).abs() / (0.5 * axles) / load
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::near;

    pub(crate) fn upright(position: DVec3, front: DVec3) -> Lying {
        Lying { position, front, left: left_of(front), up: DVec3::Y, crushed: [0.0; 2] }
    }

    #[test]
    fn the_box_is_shorter_than_the_vehicle_by_its_buffers_and_its_crushed_ends() {
        let mut lying = upright(DVec3::new(3.0, 1.0, 5.0), DVec3::Z);
        let print = Footprint::of(&lying, 20.0, 3.0, 4.0);
        assert!(near(print.half_length, 9.4) && near(print.half_width, 1.5));
        assert!(near(print.low, 1.0) && near(print.high, 5.0));
        assert_eq!(print.centre, DVec3::new(3.0, 0.0, 5.0));
        lying.crushed = [1.0, 0.0];
        let print = Footprint::of(&lying, 20.0, 3.0, 4.0);
        assert!(near(print.half_length, 8.9) && near(print.centre.z, 4.5));
        // on its side it is as wide as it was high
        lying.crushed = [0.0; 2];
        (lying.left, lying.up) = (DVec3::Y, DVec3::NEG_X);
        let print = Footprint::of(&lying, 20.0, 3.0, 4.0);
        assert!(near(print.half_width, 2.0) && near(print.centre.x, 1.0));
        assert!(near(print.high - print.low, 3.0));
    }

    #[test]
    fn two_bodies_meet_across_the_side_they_overlap_least() {
        let one = Footprint::of(&upright(DVec3::ZERO, DVec3::Z), 20.0, 3.0, 4.0);
        let beside = Footprint::of(&upright(DVec3::new(2.8, 0.0, 4.0), DVec3::Z), 20.0, 3.0, 4.0);
        let hit = collide(&one, &beside).expect("the two overlap");
        assert!(near(hit.depth, 0.2) && hit.normal == DVec3::X);
        assert!(near(hit.point.x, 1.4) && near(hit.point.z, 2.0));
        assert!(near(collide(&beside, &one).expect("the other way round").normal.x, -1.0));
        assert!(collide(&one, &Footprint { centre: DVec3::X * 3.1, ..beside }).is_none());
        // on a bridge over it
        assert!(collide(&one, &Footprint { low: 3.9, high: 8.0, ..beside }).is_none());
        // crossed in the middle: no corner of either inside the other
        let across = Footprint::of(&upright(DVec3::Z * 2.0, DVec3::X), 20.0, 3.0, 4.0);
        assert_eq!(collide(&one, &across).expect("crossed").point, DVec3::Z);
        assert!(collide(&one, &Footprint { centre: DVec3::splat(f64::NAN), ..beside }).is_none());
    }

    #[test]
    fn a_hit_keeps_the_momentum_and_parts_the_two_with_the_restitution() {
        let contact = Contact { depth: 0.1, normal: DVec3::Z, point: DVec3::ZERO };
        let first = Moving {
            mass: 1000.0,
            base: DVec3::Z * -5.0,
            velocity: DVec3::Z * 4.0,
            yaw_rate: 0.0,
            gyration: 30.0,
            guide: None,
        };
        let second = Moving { mass: 3000.0, base: DVec3::Z * 5.0, velocity: DVec3::ZERO, ..first };
        let push = impulse(&contact, &first, &second, RESTITUTION);
        let (one, turned) = first.change(-push, contact.point);
        let (two, _) = second.change(push, contact.point);
        assert_eq!(turned, 0.0);
        let (after1, after2) = (first.velocity + one, second.velocity + two);
        assert!(near(after1.z * 1000.0 + after2.z * 3000.0, 4000.0));
        assert!(near(after2.z - after1.z, 0.8));
        // parting they push nothing
        let leaving = Moving { velocity: DVec3::Z * -1.0, ..first };
        assert_eq!(impulse(&contact, &leaving, &second, RESTITUTION), DVec3::ZERO);
        // hit off its middle, one turns
        let aside = Contact { point: DVec3::X * 1.0, ..contact };
        let push = impulse(&aside, &first, &second, RESTITUTION);
        assert!(second.change(push, aside.point).1 < 0.0);
        // on its track it takes only what goes along it
        let railed = Moving { guide: Some(DVec3::X), ..second };
        assert_eq!(railed.change(DVec3::Z * 500.0, aside.point), (DVec3::ZERO, 0.0));
    }

    #[test]
    fn the_pull_across_loads_the_wheels_of_an_end() {
        // 40 t on four axles: 49 kN a wheel; 98 kN across on two axles is as much on each
        let ratio = pull_ratio(98_100.0, 0.5 * std::f64::consts::PI, 40_000.0, 4);
        assert!(near(ratio, 1.0));
        assert!(pull_ratio(98_100.0, 0.1, 40_000.0, 4) < 0.11);
        assert_eq!(pull_ratio(1.0, 1.0, 0.0, 4), 0.0);
    }
}
