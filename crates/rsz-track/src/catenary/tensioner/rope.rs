// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_tensioner.cpp
//! The eyes at the ends of a rope.

use rsz_core::glam::DVec3;

use super::catalog::DeviceCard;
use super::chain::{placed, side_of, turn_to, unit};
use crate::catenary::cantilever::Placed;

/// The points of a rope to draw, and the eyes at its ends with what is beside the one at the rod. The rope is so much shorter.
pub(in crate::catenary) fn with_eyes(
    rope: &[DVec3],
    device: &DeviceCard,
    role: &str,
) -> (Vec<DVec3>, Vec<Placed>) {
    let mut points: Vec<DVec3> = Vec::with_capacity(rope.len());
    for point in rope {
        if points.last().is_none_or(|last| (*point - *last).length() > 1e-6) {
            points.push(*point);
        }
    }
    let (eye, length) = &device.rope_eye;
    let &[first, second, .., before, last] = &*points else {
        return (points, Vec::new());
    };
    if eye.is_empty() || *length <= 1e-6 {
        return (points, Vec::new());
    }
    let mut parts = Vec::new();
    let ends = [(first, second - first, -1.0), (last, last - before, 1.0)];
    let mut shorter = [DVec3::ZERO; 2];
    for (index, (end, run, way)) in ends.into_iter().enumerate() {
        let joint = end - unit(run) * (way * length.min(run.length()));
        let z = unit(unit(run) * way);
        let y = side_of(z);
        let mut placed = placed(&format!("{role}rope_eye.{}", index + 1), eye, joint);
        turn_to(&mut placed, y, -y.cross(z), z);
        parts.push(placed);
        shorter[index] = joint;
    }
    let (spacer, width) = &device.rope_spacer;
    if !spacer.is_empty() {
        let z = unit(last - before);
        let pin = side_of(z);
        let mut placed = placed(&format!("{role}rope_spacer"), spacer, last - pin * (0.5 * width));
        turn_to(&mut placed, z, pin.cross(z), pin);
        parts.push(placed);
    }
    let count = points.len();
    (points[0], points[count - 1]) = (shorter[0], shorter[1]);
    (points, parts)
}
