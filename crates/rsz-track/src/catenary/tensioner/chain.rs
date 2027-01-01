// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_tensioner.cpp
//! Parts one after another, and what is bolted to the pole.

use std::f64::consts::PI;

use rsz_core::glam::DVec3;
use rsz_core::math::{cos, sin};

use super::catalog::Link;
use super::{Input, Tensioned};
use crate::catenary::cantilever::Placed;

pub(super) fn unit(way: DVec3) -> DVec3 {
    let length = way.length();
    if length > 1e-12 {
        way * (1.0 / length)
    } else {
        DVec3::X
    }
}

/// The way to the left, square to another way.
pub(super) fn side_of(way: DVec3) -> DVec3 {
    let side = DVec3::Y - way * way.y;
    if side.length() > 1e-9 {
        unit(side)
    } else {
        DVec3::Z
    }
}

/// Gives a part its axes.
pub(super) fn turn_to(placed: &mut Placed, x: DVec3, y: DVec3, z: DVec3) {
    placed.rotation = [x.x, y.x, z.x, x.y, y.y, z.y, x.z, y.z, z.z];
}

pub(super) fn placed(role: &str, part: &str, at: DVec3) -> Placed {
    Placed::new(role, part, at.to_array())
}

/// A long part: it goes in -X of its own.
pub(super) fn placed_along(role: &str, part: &str, at: DVec3, way: DVec3) -> Placed {
    let mut placed = placed(role, part, at);
    let x = -unit(way);
    let y = -side_of(x);
    turn_to(&mut placed, x, y, x.cross(y));
    placed
}

/// Parts one after another from a place. Returns where they end.
pub(super) fn place_chain(links: &[Link], role: &str, from: DVec3, way: DVec3, out: &mut Tensioned) -> DVec3 {
    let (mut from, step) = (from, unit(way));
    for (index, link) in links.iter().enumerate() {
        let role = format!("{role}.{}", index + 1);
        let end = from + step * link.length;
        // one the other way round begins at its end
        let mut placed = match link.name.strip_prefix('~') {
            Some(name) => placed_along(&role, name, end, -step),
            None => placed_along(&role, &link.name, from, step),
        };
        if link.roll != 0.0 {
            let angle = link.roll * PI / 180.0;
            let (c, s) = (cos(angle), sin(angle));
            for row in placed.rotation.as_chunks_mut::<3>().0 {
                (row[1], row[2]) = (c * row[1] + s * row[2], -s * row[1] + c * row[2]);
            }
        }
        out.parts.push(placed);
        from = end;
    }
    from
}

/// Half a turn about the long axis of a part.
pub(super) fn turn_half(placed: &mut Placed) {
    for row in placed.rotation.as_chunks_mut::<3>().0 {
        (row[1], row[2]) = (-row[1], -row[2]);
    }
}

/// The axes of the pole against those of the device: what is on the pole is worked out in them, and brought here.
#[derive(Clone, Copy)]
pub(super) struct Structure {
    angle: f64,
    cosine: f64,
    sine: f64,
}

impl Structure {
    pub(super) fn new(angle: f64) -> Self {
        Self {
            angle,
            cosine: cos(angle),
            sine: sin(angle),
        }
    }

    pub(super) fn at(&self, place: DVec3) -> DVec3 {
        let (c, s) = (self.cosine, self.sine);
        DVec3::new(c * place.x - s * place.y, s * place.x + c * place.y, place.z)
    }

    pub(super) fn turn(&self, parts: &mut [Placed]) {
        if self.angle == 0.0 {
            return;
        }
        for part in parts {
            part.position = self.at(part.position.into()).to_array();
            let r = part.rotation;
            let [x, y, z] =
                [0, 1, 2].map(|column| self.at(DVec3::new(r[column], r[3 + column], r[6 + column])));
            turn_to(part, x, y, z);
        }
    }
}

/// The front of a bracket on the face of the pole. Upside down the hole is over its zero.
pub(super) fn place_front(role: &str, part: &str, at: DVec3, upside: bool, out: &mut Tensioned) {
    if part.is_empty() {
        return;
    }
    let mut placed = placed(role, part, at);
    let (y, z) = if upside {
        (DVec3::Y, -DVec3::Z)
    } else {
        (-DVec3::Y, DVec3::Z)
    };
    turn_to(&mut placed, -DVec3::X, y, z);
    out.parts.push(placed);
}

/// Its back, on the other side of the pole.
pub(super) fn place_back(
    (role, part): (&str, &str),
    at: DVec3,
    upside: bool,
    bolt: f64,
    input: &Input,
    out: &mut Tensioned,
) {
    let depth = input.depth.of(at.z);
    if part.is_empty() || depth <= 0.0 {
        return;
    }
    let mut placed = placed(role, part, DVec3::new(-depth, at.y, at.z));
    if upside {
        turn_to(&mut placed, DVec3::X, -DVec3::Y, -DVec3::Z);
    }
    out.parts.push(placed);
    if depth > bolt + 1e-6 {
        out.warn_once("the bracket bolts are shorter than the structure is deep");
    }
}
