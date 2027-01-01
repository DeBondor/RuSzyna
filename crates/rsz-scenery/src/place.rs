// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp, scene/prefabblocks.cpp
//! Where the coordinates of a text belong: the origin, the scale and the rotation set around them.

use rsz_core::glam::{DMat4, DVec3, Vec3};
use rsz_core::math;
use serde::{Deserialize, Serialize};

/// How deep `origin` and `scale` may be nested. Only a broken scenery gets near it.
const MAX_DEPTH: usize = 10_000;

/// The sine and the cosine of a turn.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Turn {
    sin: f64,
    cos: f64,
}

impl Turn {
    /// The angle goes to radians in single precision, as in the original, so that points come out the same.
    fn degrees(angle: f32) -> Self {
        let radians = f64::from(angle.to_radians());
        Self {
            sin: math::sin(radians),
            cos: math::cos(radians),
        }
    }

    fn about_x(self, v: DVec3) -> DVec3 {
        DVec3::new(
            v.x,
            v.y * self.cos - v.z * self.sin,
            v.y * self.sin + v.z * self.cos,
        )
    }

    fn about_y(self, v: DVec3) -> DVec3 {
        DVec3::new(
            v.x * self.cos + v.z * self.sin,
            v.y,
            v.z * self.cos - v.x * self.sin,
        )
    }

    fn about_z(self, v: DVec3) -> DVec3 {
        DVec3::new(
            v.x * self.cos - v.y * self.sin,
            v.x * self.sin + v.y * self.cos,
            v.z,
        )
    }
}

/// The transformation which holds at a place of the text.
///
/// Not every entry gets all of it, and content relies on that: tracks and wires are only moved, models are turned about
/// the vertical axis, scaled and moved, triangles and lines are turned about all axes and moved but never scaled.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "Written", into = "Written")]
pub struct Place {
    offset: DVec3,
    scale: Vec3,
    rotation: Vec3,
    turns: Option<[Turn; 3]>,
}

/// A place as it is stored: the rest follows from it.
#[derive(Serialize, Deserialize)]
struct Written {
    offset: DVec3,
    scale: Vec3,
    rotation: Vec3,
}

impl From<Written> for Place {
    fn from(written: Written) -> Self {
        let mut place = Self {
            offset: written.offset,
            scale: written.scale,
            ..Self::default()
        };
        place.rotate(written.rotation);
        place
    }
}

impl From<Place> for Written {
    fn from(place: Place) -> Self {
        Self {
            offset: place.offset,
            scale: place.scale,
            rotation: place.rotation,
        }
    }
}

impl Default for Place {
    fn default() -> Self {
        Self {
            offset: DVec3::ZERO,
            scale: Vec3::ONE,
            rotation: Vec3::ZERO,
            turns: None,
        }
    }
}

impl Place {
    /// The sum of the `origin` blocks around, in metres.
    pub fn offset(&self) -> DVec3 {
        self.offset
    }

    /// The product of the `scale` blocks around.
    pub fn scale(&self) -> Vec3 {
        self.scale
    }

    /// The last `rotate`, in degrees about the axes.
    pub fn rotation(&self) -> Vec3 {
        self.rotation
    }

    /// Only moves: tracks and wires.
    pub fn moved(&self, point: DVec3) -> DVec3 {
        point + self.offset
    }

    /// Turns about the vertical axis, scales and moves: models, memory cells, launchers, sounds, power sources,
    /// and the places of `putvalues` events.
    pub fn point(&self, point: DVec3) -> DVec3 {
        let turned = match &self.turns {
            Some([_, y, _]) => y.about_y(point),
            None => point,
        };
        turned * self.scale.as_dvec3() + self.offset
    }

    /// Turns about all axes and moves: triangles and lines.
    pub fn vertex(&self, point: DVec3) -> DVec3 {
        self.direction(point) + self.offset
    }

    /// What [`Place::vertex`] does, as a matrix.
    pub fn transform(&self) -> DMat4 {
        let [x, y, z] = [DVec3::X, DVec3::Y, DVec3::Z].map(|axis| self.direction(axis).extend(0.0));
        DMat4::from_cols(x, y, z, self.offset.extend(1.0))
    }

    /// Turns about all axes, for normals.
    pub fn direction(&self, vector: DVec3) -> DVec3 {
        match &self.turns {
            Some([x, y, z]) => y.about_y(x.about_x(z.about_z(vector))),
            None => vector,
        }
    }

    pub(crate) fn rotate(&mut self, degrees: Vec3) {
        self.rotation = degrees;
        self.turns = (degrees != Vec3::ZERO).then(|| degrees.to_array().map(Turn::degrees));
    }
}

/// The blocks open at a place of the text.
#[derive(Clone, Debug, Default)]
pub(crate) struct Placement {
    pub place: Place,
    offsets: Vec<DVec3>,
    scales: Vec<Vec3>,
}

impl Placement {
    /// Opens an `origin` block; false when there are too many.
    pub fn open_origin(&mut self, offset: DVec3) -> bool {
        self.offsets.push(self.place.offset);
        self.place.offset += offset;
        let fits = self.offsets.len() <= MAX_DEPTH;
        if !fits {
            self.close_origin();
        }
        fits
    }

    /// Closes an `origin` block; false when there is none.
    pub fn close_origin(&mut self) -> bool {
        let outer = self.offsets.pop();
        self.place.offset = outer.unwrap_or(self.place.offset);
        outer.is_some()
    }

    /// Opens a `scale` block; false when there are too many.
    pub fn open_scale(&mut self, factor: Vec3) -> bool {
        self.scales.push(self.place.scale);
        self.place.scale *= factor;
        let fits = self.scales.len() <= MAX_DEPTH;
        if !fits {
            self.close_scale();
        }
        fits
    }

    /// Closes a `scale` block; false when there is none.
    pub fn close_scale(&mut self) -> bool {
        let outer = self.scales.pop();
        self.place.scale = outer.unwrap_or(self.place.scale);
        outer.is_some()
    }

    /// Whether a point is the place of the include given once more, where one relative to it belongs.
    pub fn gives_origin_again(&self, point: DVec3) -> bool {
        /// Metres.
        const NEAR: f64 = 0.01;
        let Some(outer) = self.offsets.last().filter(|_| point.length() >= NEAR) else {
            return false;
        };
        point.distance(self.place.offset - *outer) < NEAR
    }

    /// How many blocks are open.
    pub fn open(&self) -> (usize, usize) {
        (self.offsets.len(), self.scales.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: DVec3, b: DVec3) -> bool {
        a.distance(b) < 1e-6
    }

    #[test]
    fn origins_add_and_scales_multiply() {
        let mut placement = Placement::default();
        assert!(placement.open_origin(DVec3::new(100.0, 0.0, 10.0)));
        assert!(placement.open_origin(DVec3::new(1.0, 2.0, 3.0)));
        assert!(placement.open_scale(Vec3::new(2.0, 1.0, 1.0)));
        assert!(placement.open_scale(Vec3::new(3.0, 1.0, 2.0)));
        assert_eq!(placement.place.offset(), DVec3::new(101.0, 2.0, 13.0));
        assert_eq!(placement.place.scale(), Vec3::new(6.0, 1.0, 2.0));
        assert_eq!(placement.place.point(DVec3::ONE), DVec3::new(107.0, 3.0, 15.0));
        assert_eq!(placement.place.moved(DVec3::ONE), DVec3::new(102.0, 3.0, 14.0));
        assert_eq!(placement.place.vertex(DVec3::ONE), DVec3::new(102.0, 3.0, 14.0));
        assert!(placement.close_origin() && placement.close_scale());
        assert_eq!(placement.place.offset(), DVec3::new(100.0, 0.0, 10.0));
        assert_eq!(placement.place.scale(), Vec3::new(2.0, 1.0, 1.0));
        assert!(placement.close_origin() && !placement.close_origin());
        assert_eq!(placement.place.offset(), DVec3::ZERO);
    }

    #[test]
    fn points_turn_about_the_vertical_axis_and_vertices_about_all() {
        let mut place = Place::default();
        place.rotate(Vec3::new(90.0, 90.0, 90.0));
        assert!(close(place.point(DVec3::X), DVec3::NEG_Z));
        // z takes x to y, x takes y to z, y takes z to x
        assert!(close(place.vertex(DVec3::X), DVec3::X));
        // z takes y to -x, x leaves it, y takes it to z
        assert!(close(place.vertex(DVec3::Y), DVec3::Z));
        place.rotate(Vec3::ZERO);
        assert_eq!(place, Place::default());
    }

    #[test]
    fn depth_is_limited() {
        let mut placement = Placement::default();
        for _ in 0..MAX_DEPTH {
            assert!(placement.open_origin(DVec3::X) && placement.open_scale(Vec3::ONE));
        }
        assert!(!placement.open_origin(DVec3::X) && !placement.open_scale(Vec3::ONE));
        assert_eq!(placement.open(), (MAX_DEPTH, MAX_DEPTH));
        assert_eq!(placement.place.offset().x, MAX_DEPTH as f64);
    }
}
