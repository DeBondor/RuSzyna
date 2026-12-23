// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/derailmotion.h, vehicle/derailmotion.cpp
//! Two bodies, one of them off the track at least: how their buffers and their coupling meet, and how they run into each other.

use glam::DVec3;
use rsz_core::math;

use super::state::BodyPose;
use super::vector::{angle_between, clamp, left_of, level, max, min};

/// The height of the middle of the buffer beam over the rails \[m\]: UIC, 940 to 1065 mm (`buffer_height`).
pub const BUFFER_HEIGHT: f64 = 1.0;
/// Half the spacing of the buffers \[m\]: UIC, 1750 mm (`buffer_half_spacing`).
pub const BUFFER_HALF_SPACING: f64 = 0.875;
/// The height of a buffer head \[m\]: two buffers further apart in height than that miss each other (`buffer_head`).
pub const BUFFER_HEAD: f64 = 0.34;
/// The bend between two bodies \[rad\] the push of the buffers goes all onto the inner buffer at: their play, 45 mm of difference
/// over the spacing (`buffer_lock`).
pub const BUFFER_LOCK: f64 = 0.05;
/// The most a buffer takes \[N\]: past it, it is pressed solid and gives way, the frames push against each other at the middle of
/// the beams (`buffer_limit`).
pub const BUFFER_LIMIT: f64 = 1.0e6;
/// How far the buffers and the coupling stand out of the body at each end \[m\]: the body box is shorter by them, so two ends
/// meeting through their buffers don't touch as bodies until the buffers are pressed in by that (`buffer_length`).
pub const BUFFER_LENGTH: f64 = 0.6;
/// How far behind the faces of its buffers the coupling of an end turns sideways \[m\]: the draw hook swings in the headstock.
/// The screw coupling and the two hooks are drawn straight between the headstocks, so two ends side by side pull each other at
/// less than 20 degrees to their axes, not across them (`hook_depth`).
pub const HOOK_DEPTH: f64 = BUFFER_LENGTH;
/// The least overlap in height \[m\] two bodies run into each other with: lower, one goes over the other (`height_overlap`).
pub const HEIGHT_OVERLAP: f64 = 0.2;
/// The bodies part after a hit with this share of the speed they met at (`contact_restitution`).
pub const CONTACT_RESTITUTION: f64 = 0.2;
/// The friction of the side of one body sliding along the other (`contact_friction`).
pub const CONTACT_FRICTION: f64 = 0.3;
/// The overlap left after a hit \[m\]: only what is over it is taken out by moving the bodies apart (`contact_slop`).
pub const CONTACT_SLOP: f64 = 0.02;
/// The share of it taken out in a step (`contact_correction`).
pub const CONTACT_CORRECTION: f64 = 0.8;

/// The beams of two ends further apart across than this have gone past each other \[m\].
const BEAM_REACH: f64 = 2.0;
/// Nor do they meet pressed into each other deeper than this and the crush of both ends \[m\].
const BEAM_DEPTH: f64 = 1.5;
/// The buffers of two ends this far apart along the line between them are apart, the coupling straight between \[m\].
const BUFFER_REACH: f64 = 0.1;

/// An end of a vehicle, where it meets the vehicle coupled to it (`end_point`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EndPoint {
    /// The middle of the buffer beam, at the height of the buffers.
    pub point: DVec3,
    /// The way the end faces, level.
    pub outward: DVec3,
    /// How far the body is rolled \[rad\]: the buffers of two bodies rolled apart miss each other in height.
    pub roll: f64,
    /// How deep the end is crushed \[m\]: the other end goes so much further in before the two have gone past each other.
    pub crush: f64,
}

/// A force on a body \[N\], at the point it acts at (`end_force`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EndForce {
    /// The force.
    pub force: DVec3,
    /// The point.
    pub point: DVec3,
}

/// Two ends meeting, as the first sees it (`meeting`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Meeting {
    /// How far apart they are \[m\], negative where the buffers press into each other: along the bisector of the bend while they
    /// touch, the distance between the middles of the beams once they are apart.
    pub gap: f64,
    /// The angle \[rad\] the second body turns off the axis of the first, to the left of its end positive.
    pub bend: f64,
    /// Outwards from the first, the bisector of the bend: the buffers push the other way.
    pub push: DVec3,
    /// The way the coupling draws the first: hook to hook, along the line between the headstocks of the two bodies; to the beam
    /// of the second once the ends have gone past each other.
    pub pull: DVec3,
    /// The middle of the beam of the first.
    pub point: DVec3,
    /// How well the buffers meet in height, from 0 where they miss each other (one body lower than the other, or rolled against
    /// it) to 1.
    pub overlap: f64,
}

/// How two ends meet (`meet`).
pub fn meet(first: &EndPoint, second: &EndPoint) -> Meeting {
    let outward = level(first.outward, DVec3::Z);
    let otherward = level(second.outward, -outward);
    let push = level(outward - otherward, outward);
    let bend = angle_between(outward, -otherward);
    let apart = DVec3::new(
        second.point.x - first.point.x,
        0.0,
        second.point.z - first.point.z,
    );
    let along = apart.dot(push);
    let across = apart.dot(left_of(push));
    let distance = apart.length();
    // the coupling draws hook to hook, between the headstocks behind the buffers: along the bisector of the bend by the depth
    // of both, across as far as the ends are apart across
    let hooks = apart + (outward - otherward) * HOOK_DEPTH;
    let mut pull = if hooks.dot(push) > 0.05 {
        hooks / hooks.length()
    } else {
        push
    };
    // the ends face each other (bent by less than a right angle) and meet within the depth of the buffers and the ends
    // crushed behind them
    let depth = BEAM_DEPTH + max(first.crush, 0.0) + max(second.crush, 0.0);
    let facing = outward.dot(otherward) < 0.0;
    let gap = if along <= 0.0 && facing && along > -depth && across.abs() < BEAM_REACH {
        // the buffers press into each other
        along
    } else if along <= 0.0 {
        // the ends went past each other, or one body turned about: only the coupling holds them, stretched as far as the beams
        // are apart, and it draws them back the way that closes it: between the beams, not hook to hook, whose line turns
        // about over the hooks gone past each other
        pull = if distance > 0.05 { apart / distance } else { push };
        distance
    } else {
        // apart, the coupling between the middles of the beams; as they come together, the buffers in line
        math::hypot(along, across) - across.abs() * max(0.0, 1.0 - along / BUFFER_REACH)
    };
    // the buffers of the outer side of a body rolled against the other one lift or drop by its roll
    let apart_in_height = (second.point.y - first.point.y).abs()
        + BUFFER_HALF_SPACING * math::sin(second.roll - first.roll).abs();
    Meeting {
        gap,
        bend,
        push,
        pull,
        point: first.point,
        overlap: clamp(1.0 - apart_in_height / BUFFER_HEAD, 0.0, 1.0),
    }
}

/// The force on the first end of a meeting, with a compression \[N\] pushing it (negative: the coupling pulling it): through the
/// inner buffer of the bend, off the middle of the beam as far as the buffers meet and hold (`force_on`).
pub fn force_on(meeting: &Meeting, compression: f64) -> EndForce {
    if compression > 0.0 {
        // the inner buffer of the bend takes more of the push, all of it past the play of the buffers; as far as the buffers
        // meet in height, and as much of it as a buffer takes, the rest at the middle of the beam
        let holding = BUFFER_HALF_SPACING * meeting.overlap * min(1.0, BUFFER_LIMIT / compression);
        EndForce {
            point: meeting.point
                + left_of(meeting.push) * (holding * clamp(meeting.bend / BUFFER_LOCK, -1.0, 1.0)),
            force: -meeting.push * compression,
        }
    } else {
        EndForce {
            point: meeting.point,
            force: meeting.pull * (-compression),
        }
    }
}

/// Where a body stands on the ground: the rectangle under its box (the box of the body, the buffers left out, rolled and pitched
/// as it lies, seen from above along its level axis), and the height it reaches from and to (`footprint`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footprint {
    /// The middle of the rectangle, level.
    pub centre: DVec3,
    /// Along the body, level.
    pub axis: DVec3,
    /// Half its length \[m\].
    pub half_length: f64,
    /// Half its width \[m\].
    pub half_width: f64,
    /// The lowest point of the box \[m\].
    pub low: f64,
    /// The highest point of the box \[m\].
    pub high: f64,
}

/// The footprint of a body of a length (over the buffers), a width and a height (over the rails) in a pose, shorter by the crush of
/// its ends (`footprint_of`).
pub fn footprint_of(pose: &BodyPose, length: f64, width: f64, height: f64) -> Footprint {
    let axis = level(pose.front, DVec3::Z);
    let left = left_of(axis);
    let flat = max(math::hypot(pose.front.x, pose.front.z), 0.1);
    let crushed_front = max(pose.crushed_front, 0.0);
    let crushed_rear = max(pose.crushed_rear, 0.0);
    let half_length = max(
        0.5 * (length - crushed_front - crushed_rear) - BUFFER_LENGTH,
        0.5,
    ) * flat;
    // the corners of its cross section, from the rails to the roof, as it is rolled
    let (mut low, mut high) = (f64::MAX, f64::MIN);
    let (mut most_left, mut most_right) = (f64::MIN, f64::MAX);
    for across in [-0.5 * width, 0.5 * width] {
        for up in [0.0, height] {
            let corner = pose.position + pose.left * across + pose.up * up;
            let aside = (corner - pose.position).dot(left);
            most_left = max(most_left, aside);
            most_right = min(most_right, aside);
            low = min(low, corner.y);
            high = max(high, corner.y);
        }
    }
    // the crushed ends move the middle of what is left of the body away from the end crushed more
    let centre = DVec3::new(pose.position.x, 0.0, pose.position.z)
        + left * (0.5 * (most_left + most_right))
        + axis * (0.5 * (crushed_rear - crushed_front) * flat);
    // pitched, the ends rise and drop by the slope over half its length
    let rise = pose.front.y.abs() / flat * half_length;
    Footprint {
        centre,
        axis,
        half_length,
        half_width: 0.5 * (most_left - most_right),
        low: low - rise,
        high: high + rise,
    }
}

impl Footprint {
    /// The corners in turn round it.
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

    /// Whether a point is inside it, in the plan.
    fn holds(&self, point: DVec3) -> bool {
        let offset = DVec3::new(point.x - self.centre.x, 0.0, point.z - self.centre.z);
        offset.dot(self.axis).abs() <= self.half_length
            && offset.dot(left_of(self.axis)).abs() <= self.half_width
    }
}

/// Two bodies in each other (`contact`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    /// How deep \[m\]: the least the rectangles overlap across any of their sides.
    pub depth: f64,
    /// The way out of the first into the second, level.
    pub normal: DVec3,
    /// The point they touch at.
    pub point: DVec3,
}

/// Where two bodies are in each other, none if they aren't (`collide`).
pub fn collide(first: &Footprint, second: &Footprint) -> Option<Contact> {
    if min(first.high, second.high) - max(first.low, second.low) < HEIGHT_OVERLAP {
        // one goes over the other
        return None;
    }
    // the separating axes: the sides of both rectangles; the one they overlap least across is the way out
    let corners = [first.corners(), second.corners()];
    let apart = DVec3::new(
        second.centre.x - first.centre.x,
        0.0,
        second.centre.z - first.centre.z,
    );
    let mut depth = f64::MAX;
    let mut normal = DVec3::X;
    for axis in [
        first.axis,
        left_of(first.axis),
        second.axis,
        left_of(second.axis),
    ] {
        let [(low1, high1), (low2, high2)] = corners.map(|corners| {
            corners.iter().fold((f64::MAX, f64::MIN), |(low, high), corner| {
                let along = corner.dot(axis);
                (min(low, along), max(high, along))
            })
        });
        let overlap = min(high1, high2) - max(low1, low2);
        if overlap <= 0.0 {
            return None;
        }
        if overlap < depth {
            depth = overlap;
            normal = if apart.dot(axis) >= 0.0 { axis } else { -axis };
        }
    }
    // the point: the middle of the corners of each inside the other
    let mut sum = DVec3::ZERO;
    let mut count = 0;
    let inside = corners[0]
        .iter()
        .filter(|corner| second.holds(**corner))
        .chain(corners[1].iter().filter(|corner| first.holds(**corner)));
    for corner in inside {
        sum += *corner;
        count += 1;
    }
    let mut point = if count > 0 {
        sum / f64::from(count)
    } else {
        // crossed without a corner inside the other (two long sides across each other): between the middles
        0.5 * (first.centre + second.centre)
    };
    point.y = 0.0;
    Some(Contact {
        depth,
        normal,
        point,
    })
}

/// A body in a contact, for the impulse (`contact_body`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContactBody {
    /// Its mass \[kg\], 0 for one which doesn't move.
    pub mass: f64,
    /// Its middle.
    pub base: DVec3,
    /// The velocity of its middle \[m/s\].
    pub velocity: DVec3,
    /// How fast it turns \[rad/s\].
    pub yaw_rate: f64,
    /// The square of its radius of gyration about the vertical \[m2\].
    pub gyration: f64,
    /// On the rails it moves only along the track this way, not turning (`guided`, `guide`).
    pub guide: Option<DVec3>,
}

impl Default for ContactBody {
    fn default() -> Self {
        Self {
            mass: 0.0,
            base: DVec3::ZERO,
            velocity: DVec3::ZERO,
            yaw_rate: 0.0,
            gyration: 30.0,
            guide: None,
        }
    }
}

/// About the vertical, to the left positive.
fn cross_up(arm: DVec3, force: DVec3) -> f64 {
    arm.z * force.x - arm.x * force.z
}

impl ContactBody {
    fn arm(&self, point: DVec3) -> DVec3 {
        DVec3::new(point.x - self.base.x, 0.0, point.z - self.base.z)
    }

    /// The inverse of the mass the body moves with at a point the way of a direction (`inverse_mass`).
    fn inverse_mass(&self, point: DVec3, direction: DVec3) -> f64 {
        if self.mass <= 0.0 {
            return 0.0;
        }
        if let Some(guide) = self.guide {
            let along = direction.dot(guide);
            return along * along / self.mass;
        }
        let turning = cross_up(self.arm(point), direction);
        (1.0 + turning * turning / max(self.gyration, 1e-3)) / self.mass
    }

    /// The velocity of a point of the body \[m/s\] (`velocity_at`).
    pub fn velocity_at(&self, point: DVec3) -> DVec3 {
        if self.guide.is_some() {
            return self.velocity;
        }
        // turning about the vertical at the yaw rate: up across the arm
        let arm = self.arm(point);
        self.velocity + self.yaw_rate * DVec3::new(arm.z, 0.0, -arm.x)
    }

    /// The change of the velocity \[m/s\] and of the yaw rate \[rad/s\] of the body by an impulse at a point (`impulse_change`).
    pub fn impulse_change(&self, impulse: DVec3, point: DVec3) -> (DVec3, f64) {
        if self.mass <= 0.0 {
            return (DVec3::ZERO, 0.0);
        }
        if let Some(guide) = self.guide {
            return (guide * (impulse.dot(guide) / self.mass), 0.0);
        }
        (
            DVec3::new(impulse.x, 0.0, impulse.z) / self.mass,
            cross_up(self.arm(point), impulse) / (self.mass * max(self.gyration, 1e-3)),
        )
    }
}

/// The impulse \[N s\] on the second body of a contact, the first gets the opposite one: it stops the two closing in on each other
/// at the point, parting them with the restitution ([`CONTACT_RESTITUTION`] for vehicles off the track), and the friction holds
/// them sliding along each other (`contact_impulse`).
pub fn contact_impulse(
    contact: &Contact,
    first: &ContactBody,
    second: &ContactBody,
    restitution: f64,
) -> DVec3 {
    let normal = contact.normal;
    let relative = second.velocity_at(contact.point) - first.velocity_at(contact.point);
    let closing = relative.dot(normal);
    if closing >= 0.0 {
        // parting already
        return DVec3::ZERO;
    }
    let inverse =
        first.inverse_mass(contact.point, normal) + second.inverse_mass(contact.point, normal);
    if inverse <= 0.0 {
        return DVec3::ZERO;
    }
    let push = -(1.0 + restitution) * closing / inverse;
    let mut result = normal * push;
    // the friction of the sides sliding along each other, no more than stops the sliding
    let sliding = relative - normal * closing;
    let slide = sliding.length();
    if slide > 1e-6 {
        let along = sliding / slide;
        let along_inverse =
            first.inverse_mass(contact.point, along) + second.inverse_mass(contact.point, along);
        if along_inverse > 0.0 {
            result -= along * min(CONTACT_FRICTION * push, slide / along_inverse);
        }
    }
    result
}
