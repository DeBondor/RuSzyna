// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/localshadows.cpp, shaders/vk14/shadowcube.vert
//! Where a lamp stands, in the world or in the cab, and how its maps look from there.

use glam::{DMat3, DVec3, Mat3, Mat4, Vec3, Vec4};

use crate::camera::Frustum;
use crate::lights::LampData;
use crate::shadows::{Casts, ShadowMap};

use super::CabSpace;

/// A cone of at most this half angle is looked into with a single map.
const NARROW: f32 = 0.72;
/// The least distance of a thing from the middle of a lamp from which it casts shadows, metres: closer there is the lamp itself. A light of a cab
/// often lies right by what holds it back; that of a model is in the head of the lamp, which would hide all of it.
const NEAR: f32 = 0.15;
const NEAR_IN_CAB: f32 = 0.03;
const NEAR_IN_MODEL: f32 = 0.6;
/// Lamps with a shorter reach are not worth a map, metres.
const LEAST_RANGE: f32 = 1.0;
const LEAST_RANGE_IN_CAB: f32 = 0.25;
/// Shadows end this far from a lamp, metres.
pub(super) const MOST_RANGE: f32 = 150.0;
/// A lamp within this distance of where it was has not moved, metres.
pub(super) const SAME: f64 = 0.01;
/// Sides of a cube.
pub(super) const FACES: usize = 6;

/// Which frame a lamp stands still in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Space {
    World,
    Cab,
}

/// A lamp in the frame it may stand still in.
#[derive(Clone, Copy, Debug)]
pub(super) struct Placed {
    pub space: Space,
    pub position: DVec3,
    pub direction: Vec3,
    pub range: f32,
    pub radius: f32,
    pub cos_outer: f32,
    pub cone: bool,
    /// It is a part of a model.
    pub of_model: bool,
}

impl Placed {
    pub fn of(lamp: &LampData, camera: DVec3, cab: Option<&Cab>, of_model: bool) -> Self {
        let world = camera + lamp.place().as_dvec3();
        let inside = cab
            .map(|cab| (cab, cab.to_cab(world)))
            .filter(|(cab, place)| cab.holds(*place, 0.05));
        let (space, position, direction) = match inside {
            Some((cab, place)) => (Space::Cab, place, cab.rotation.transpose() * lamp.direction()),
            None => (Space::World, world, lamp.direction()),
        };
        Self {
            space,
            position,
            direction,
            range: lamp.range().min(MOST_RANGE),
            radius: lamp.colour_radius[3].abs(),
            cos_outer: lamp.cone[0],
            cone: lamp.is_cone(),
            of_model,
        }
    }

    pub fn same(&self, other: &Self) -> bool {
        self.space == other.space
            && self.position.distance_squared(other.position) < SAME * SAME
            && self.cone == other.cone
            && (!self.cone || self.direction.dot(other.direction) > 0.9999)
            && (self.cos_outer - other.cos_outer).abs() < 0.01
    }

    pub fn near(&self) -> f32 {
        let least = match (self.space, self.of_model) {
            (Space::Cab, _) => NEAR_IN_CAB,
            (Space::World, true) => NEAR_IN_MODEL,
            (Space::World, false) => NEAR,
        };
        self.radius.clamp(least, least.max(self.range * 0.5))
    }

    pub fn narrow(&self) -> bool {
        self.cone && self.cos_outer >= NARROW
    }

    pub fn worth(&self) -> bool {
        let least = match self.space {
            Space::Cab => LEAST_RANGE_IN_CAB,
            Space::World => LEAST_RANGE,
        };
        self.range >= least
    }

    /// From the axes of the maps to those of the frame it stands in: the first axis goes along a narrow cone.
    pub fn axes(&self) -> Mat3 {
        if !self.narrow() {
            return Mat3::IDENTITY;
        }
        let along = self.direction.normalize_or(Vec3::NEG_Y);
        let (right, up) = along.any_orthonormal_pair();
        Mat3::from_cols(along, right, up)
    }

    /// Which sides of the cube its light falls into, as bits.
    pub fn sides(&self) -> u8 {
        if self.narrow() {
            return 1;
        }
        if !self.cone {
            return 0b11_1111;
        }
        // the corners of a side are 54.8 degrees away from its middle
        let limit = (self.cos_outer.clamp(-1.0, 1.0).acos() + 0.957).min(std::f32::consts::PI);
        (0..FACES).fold(0, |sides, side| {
            let angle = side_axis(side).dot(self.direction).clamp(-1.0, 1.0).acos();
            sides | u8::from(angle < limit) << side
        })
    }
}

/// The way a side of the cube looks: `+x`, `-x`, `+y`, `-y`, `+z`, `-z`.
fn side_axis(side: usize) -> Vec3 {
    let mut axis = Vec3::ZERO;
    axis[side / 2] = if side.is_multiple_of(2) { 1.0 } else { -1.0 };
    axis
}

/// The cab as the maps see it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Cab {
    pub origin: DVec3,
    pub rotation: Mat3,
    low: Vec3,
    high: Vec3,
}

impl Cab {
    /// `None` for one with broken numbers.
    pub fn of(space: &CabSpace) -> Option<Self> {
        let axes = DMat3::from_mat4(space.transform);
        let axes = DMat3::from_cols(
            axes.x_axis.try_normalize()?,
            axes.y_axis.try_normalize()?,
            axes.z_axis.try_normalize()?,
        );
        let sound =
            space.transform.is_finite() && space.low.is_finite() && space.high.cmpgt(space.low + 0.1).all();
        sound.then(|| Self {
            origin: space.transform.w_axis.truncate(),
            rotation: axes.as_mat3(),
            low: space.low,
            high: space.high,
        })
    }

    pub fn to_cab(self, world: DVec3) -> DVec3 {
        self.rotation.as_dmat3().transpose() * (world - self.origin)
    }

    pub fn holds(&self, place: DVec3, margin: f32) -> bool {
        let place = place.as_vec3();
        place.cmpge(self.low - margin).all() && place.cmple(self.high + margin).all()
    }

    pub fn holds_world(&self, world: DVec3, margin: f32) -> bool {
        self.holds(self.to_cab(world), margin)
    }

    /// The middle of its box, from the camera.
    pub fn middle(&self, camera: DVec3) -> Vec3 {
        let middle = (self.low + self.high) * 0.5;
        (self.origin + self.rotation.as_dmat3() * middle.as_dvec3() - camera).as_vec3()
    }

    pub fn half(&self) -> Vec3 {
        (self.high - self.low) * 0.5
    }
}

/// Half of the width of a map 1 m away from the lamp. A side of a cube reaches a little over its edge, for the softness.
pub(super) fn half_width(lamp: &Placed, size: f32) -> f32 {
    if lamp.narrow() {
        let outer = lamp.cos_outer.clamp(NARROW, 1.0).acos();
        outer.tan().max(0.02) * (1.0 + 8.0 / size)
    } else {
        1.0 + 8.0 / size
    }
}

/// Where a lamp is, from the camera, and the axes of its maps in the world, by columns.
pub(super) fn place_of(lamp: &Placed, cab: Option<&Cab>, camera: DVec3) -> (Vec3, Mat3) {
    match (lamp.space, cab) {
        (Space::Cab, Some(cab)) => {
            let turn = cab.rotation;
            let place = cab.origin - camera + turn.as_dmat3() * lamp.position;
            (place.as_vec3(), turn * lamp.axes())
        }
        _ => ((lamp.position - camera).as_vec3(), lamp.axes()),
    }
}

/// The view of a side of the cube around a lamp.
pub(super) fn side_map(
    lamp: &Placed,
    side: usize,
    camera: DVec3,
    cab: Option<&Cab>,
    size: u32,
    casts: Casts,
) -> ShadowMap {
    let (place, axes) = place_of(lamp, cab, camera);
    let (near, far) = (lamp.near(), lamp.range.max(1.0));
    let axis = side / 2;
    let along = axes.col(axis) * if side.is_multiple_of(2) { 1.0 } else { -1.0 };
    let (right, up) = (axes.col((axis + 1) % 3), axes.col((axis + 2) % 3));
    look_from(
        place,
        [right, up, along],
        half_width(lamp, size as f32),
        (near, far),
        size,
        casts,
    )
}

/// The view from a place along the last of three axes, `wide` being half of what is seen 1 m away. `lamp_tap` in the shader does the same sums.
pub(super) fn look_from(
    place: Vec3,
    [right, up, along]: [Vec3; 3],
    wide: f32,
    (near, far): (f32, f32),
    size: u32,
    casts: Casts,
) -> ShadowMap {
    let row = |axis: Vec3, scale: f32| (axis * scale).extend(-axis.dot(place) * scale);
    let depth = far / (far - near);
    let rows = [
        row(right, 1.0 / wide),
        row(up, 1.0 / wide),
        row(along, depth) + Vec4::W * (-near * depth),
        row(along, 1.0),
    ];
    let clip = Mat4::from_cols_array_2d(&rows.map(|row| row.to_array())).transpose();
    ShadowMap {
        clip,
        // the shaders of the effects find their way by themselves
        lookup: clip,
        volume: Frustum::of(&clip),
        texel: 2.0 * wide * far / size as f32,
        least: 2.0 * wide * far / size as f32 * crate::shadows::LEAST,
        far,
        casts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{DMat4, DQuat, Vec3Swizzles, Vec4Swizzles};

    fn lamp(position: DVec3) -> Placed {
        Placed {
            space: Space::World,
            position,
            direction: Vec3::NEG_Y,
            range: 20.0,
            radius: 0.1,
            cos_outer: -1.0,
            cone: false,
            of_model: false,
        }
    }

    #[test]
    fn each_way_is_in_the_map_of_its_side() {
        let place = lamp(DVec3::new(3.0, 4.0, 5.0));
        for index in 0..500 {
            let angle = index as f32 * 2.399_963;
            let height = 1.0 - (index as f32 + 0.5) / 250.0;
            let ring = (1.0 - height * height).sqrt();
            let way = Vec3::new(ring * angle.cos(), height, ring * angle.sin()) * 7.0;
            let axis = way.abs().max_position();
            let side = axis * 2 + usize::from(way[axis] < 0.0);
            let map = side_map(&place, side, DVec3::ZERO, None, 256, Casts::All);
            let clip = map.clip * (Vec3::new(3.0, 4.0, 5.0) + way).extend(1.0);
            let spot = clip.xyz() / clip.w;
            assert!(spot.xy().abs().max_element() <= 1.0, "{way} {spot}");
            assert!((0.0..1.0).contains(&spot.z), "{spot}");
            assert!(
                (clip.w - way[axis].abs()).abs() < 1e-5,
                "the depth goes by the axis"
            );
            assert!(map.volume.sees(Vec3::new(3.0, 4.0, 5.0) + way, 0.01));
            assert!(
                !map.volume.sees(Vec3::new(3.0, 4.0, 5.0) + way * 10.0, 0.01),
                "past the range"
            );
        }
    }

    #[test]
    fn a_cone_needs_only_the_sides_it_shines_into() {
        let street = Placed {
            cone: true,
            cos_outer: 60_f32.to_radians().cos(),
            ..lamp(DVec3::ZERO)
        };
        let sides = street.sides();
        assert_eq!(sides & 0b1000, 0b1000, "down");
        assert_eq!(sides & 0b0100, 0, "not up: {sides:b}");
        let torch = Placed {
            cone: true,
            cos_outer: 16_f32.to_radians().cos(),
            direction: Vec3::new(0.6, -0.1, 0.7).normalize(),
            ..lamp(DVec3::ZERO)
        };
        assert_eq!(torch.sides(), 1);
        let map = side_map(&torch, 0, DVec3::ZERO, None, 256, Casts::All);
        let clip = map.clip * (torch.direction * 10.0).extend(1.0);
        assert!(
            clip.xy().length() < 1e-4 && (clip.w - 10.0).abs() < 1e-4,
            "{clip}"
        );
    }

    #[test]
    fn a_lamp_of_a_cab_stands_still_in_a_moving_train() {
        let cab_at = |along: f64, turn: f64| {
            Cab::of(&CabSpace {
                transform: DMat4::from_rotation_translation(
                    DQuat::from_rotation_y(turn),
                    DVec3::new(50_000.0, 100.0, along),
                ),
                low: Vec3::new(-1.4, 1.0, 5.0),
                high: Vec3::new(1.4, 3.3, 7.0),
            })
            .expect("a sound cab")
        };
        let inside = DVec3::new(0.4, 3.0, 6.0);
        let mut last: Option<Placed> = None;
        for (along, turn) in [(0.0, 0.0), (0.7, 0.01), (1.4, 0.02)] {
            let cab = cab_at(along, turn);
            let world = cab.origin + cab.rotation.as_dmat3() * inside;
            let camera = world + DVec3::new(0.3, -0.5, 0.2);
            let data = LampData::of(
                &crate::frame::Lamp {
                    position: world,
                    shadows: true,
                    ..crate::frame::Lamp::default()
                },
                &crate::Camera {
                    position: camera,
                    ..crate::Camera::default()
                },
            )
            .expect("a sound lamp");
            let placed = Placed::of(&data, camera, Some(&cab), false);
            assert_eq!(placed.space, Space::Cab);
            assert!(last.is_none_or(|last| last.same(&placed)), "{last:?} {placed:?}");
            let (from, _) = place_of(&placed, Some(&cab), camera);
            assert!((from - data.place()).length() < 1e-4);
            last = Some(placed);
        }
        let broken = CabSpace {
            transform: DMat4::ZERO,
            low: Vec3::ZERO,
            high: Vec3::ONE,
        };
        assert!(Cab::of(&broken).is_none());
    }
}
