// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_cantilever.cpp
//! The plane of a bracket: points, directions, and how a part is turned in it.
//!
//! Y goes level towards the support, Z up, X along the track. A rotation is nine numbers by rows, its columns are the axes of the part.

use std::ops::{Add, Mul, Sub};

use rsz_core::math::{atan2, cos, sin};

use super::Placed;

/// A point or a direction in the plane of a bracket, metres.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Flat {
    /// Towards the support.
    pub y: f64,
    /// Up.
    pub z: f64,
}

impl Flat {
    pub(super) const TO_TRACK: Self = Self::new(-1.0, 0.0);
    pub(super) const TO_SUPPORT: Self = Self::new(1.0, 0.0);
    pub(super) const UP: Self = Self::new(0.0, 1.0);

    /// A point.
    pub const fn new(y: f64, z: f64) -> Self {
        Self { y, z }
    }

    pub(super) fn dot(self, other: Self) -> f64 {
        self.y * other.y + self.z * other.z
    }

    pub(super) fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    /// Of the length one; what has no length points to the track.
    pub(super) fn unit(self) -> Self {
        let size = self.length();
        if size > 1e-9 {
            self * (1.0 / size)
        } else {
            Self::TO_TRACK
        }
    }

    /// Across it, and up.
    pub(super) fn normal(self) -> Self {
        let normal = Self::new(self.z, -self.y);
        if normal.z >= 0.0 { normal } else { normal * -1.0 }
    }

    /// Turned about X.
    pub(super) fn turned(self, angle: f64) -> Self {
        let (c, s) = (cos(angle), sin(angle));
        Self::new(self.y * c - self.z * s, self.y * s + self.z * c)
    }

    pub(super) fn angle(self) -> f64 {
        atan2(self.z, self.y)
    }

    /// How a part lies in its model, by the name of the axis.
    pub(super) fn rest(axis: &str) -> Self {
        match axis {
            "+y" => Self::TO_SUPPORT,
            "-y" => Self::TO_TRACK,
            "+z" => Self::UP,
            _ => Self::new(0.0, -1.0),
        }
    }
}

impl From<[f64; 2]> for Flat {
    fn from(at: [f64; 2]) -> Self {
        Self::new(at[0], at[1])
    }
}

impl Add for Flat {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.y + other.y, self.z + other.z)
    }
}

impl Sub for Flat {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(self.y - other.y, self.z - other.z)
    }
}

impl Mul<f64> for Flat {
    type Output = Self;
    fn mul(self, factor: f64) -> Self {
        Self::new(self.y * factor, self.z * factor)
    }
}

/// A part in the plane: its zero at `origin`, turned about X so that its direction at rest goes along `direction`.
pub(super) fn place(role: &str, part: &str, origin: Flat, direction: Flat, rest: Flat) -> Placed {
    let angle = direction.angle() - rest.angle();
    let (c, s) = (cos(angle), sin(angle));
    let mut placed = Placed::new(role, part, [0.0, origin.y, origin.z]);
    placed.rotation[4] = c;
    placed.rotation[5] = -s;
    placed.rotation[7] = s;
    placed.rotation[8] = c;
    placed
}

/// A quarter of a turn about the long axis of a part which lies in the plane.
pub(super) fn roll_quarter(placed: &mut Placed) {
    let (c, s) = (placed.rotation[4], placed.rotation[7]);
    placed.rotation = [0.0, 0.0, 1.0, s, c, 0.0, -c, s, 0.0];
}

/// Half a turn about the vertical.
pub(super) fn turn_back(placed: &mut Placed) {
    for at in [0, 3, 6, 1, 4, 7] {
        placed.rotation[at] = -placed.rotation[at];
    }
}

/// A rotation turned about X, by the cosine and the sine.
pub(super) fn about_x(r: &[f64; 9], c: f64, s: f64) -> [f64; 9] {
    let mut out = *r;
    for column in 0..3 {
        out[3 + column] = c * r[3 + column] - s * r[6 + column];
        out[6 + column] = s * r[3 + column] + c * r[6 + column];
    }
    out
}

/// A rotation turned about Z, from X to Y.
pub(super) fn about_z(r: &[f64; 9], c: f64, s: f64) -> [f64; 9] {
    let mut out = *r;
    for column in 0..3 {
        out[column] = c * r[column] - s * r[3 + column];
        out[3 + column] = s * r[column] + c * r[3 + column];
    }
    out
}

/// A rotation whose columns are the axes of a part.
pub(super) fn columns(x: [f64; 3], y: [f64; 3], z: [f64; 3]) -> [f64; 9] {
    [x[0], y[0], z[0], x[1], y[1], z[1], x[2], y[2], z[2]]
}

pub(super) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The axis of the track without what of it goes along `main`, of the length one.
pub(super) fn beside(main: [f64; 3]) -> [f64; 3] {
    let x = [1.0 - main[0] * main[0], -main[0] * main[1], -main[0] * main[2]];
    let size = (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt();
    // along the track itself there is nothing left of it
    if size < 1e-9 {
        [0.0, 1.0, 0.0]
    } else {
        x.map(|value| value / size)
    }
}
