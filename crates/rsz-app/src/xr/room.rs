// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vr/openvr_imp.cpp
//! What stands in the room of a player with a headset: the sheet with the interface, and the beam of the controller.
//!
//! All of it is told from the seat: `x` to the right, `y` up, looking along `-z`, metres. The seat is where the head was when the player
//! last made that the middle of the view.

use rsz_core::Pose;
use rsz_core::glam::{DQuat, DVec2, DVec3, Vec2, Vec4};
use rsz_input::xr::{ControllerRay, POINTER_LENGTH};
use rsz_render::Panel;

/// The size of the interface, pixels.
pub const SIZE: (u32, u32) = (1280, 800);
/// The width of the sheet.
const WIDE: f64 = 1.5;
/// How far from the seat it stands.
const AWAY: f64 = 1.25;
/// Its middle is so far below the eyes: one looks down a little at what one reads.
const LOW: f64 = 0.1;
/// Half of the beam at the hand (`vr/openvr_imp.cpp`: 5 mm to each side).
const BEAM: f64 = 0.005;
/// Half of the dot where it ends.
const DOT: f64 = 0.004;
/// The colour of both, with its opacity.
const LIGHT: Vec4 = Vec4::new(0.3, 0.55, 0.6, 0.6);

/// The sheet with the interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet {
    /// Its middle.
    pub centre: DVec3,
    /// `x` to its right, `y` up and `z` towards the player.
    pub rotation: DQuat,
}

/// How the sheet is seen by the eyes: as a picture with this shape and this place ahead of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glass {
    /// Between the eyes.
    pub eye: DVec3,
    /// How the head is turned.
    pub head: DQuat,
    /// Of the sheet.
    pub rotation: DQuat,
    /// The height of its half, 1 m from the eyes.
    pub half: f32,
    /// Where its middle is then, to the right and up.
    pub shift: Vec2,
    /// Its width by its height.
    pub aspect: f32,
    /// Where the player points from: the controller, or the eyes if there is none.
    pub from: DVec3,
    /// Where they point, a unit vector.
    pub way: DVec3,
}

impl Glass {
    /// The same in the world, for a seat.
    pub fn in_world(&self, seat: &Pose) -> Self {
        Self {
            eye: seat.to_parent(self.eye),
            head: seat.rotation * self.head,
            rotation: seat.rotation * self.rotation,
            from: seat.to_parent(self.from),
            way: seat.rotation * self.way,
            ..*self
        }
    }
}

impl Sheet {
    /// The sheet before a head which is turned to the left by `yaw`, radians. `height` is that of the seat.
    pub fn before(yaw: f64, height: f64) -> Self {
        let rotation = DQuat::from_rotation_y(yaw);
        Self {
            centre: rotation * DVec3::new(0.0, height - LOW, -AWAY),
            rotation,
        }
    }

    fn half() -> DVec2 {
        DVec2::new(WIDE, WIDE * f64::from(SIZE.1) / f64::from(SIZE.0)) * 0.5
    }

    /// Its corners in the world, for a seat, as a [`Panel`] wants them.
    pub fn corners(&self, seat: &Pose) -> [DVec3; 4] {
        let half = Self::half();
        [(-1.0, 1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)]
            .map(|(x, y)| self.centre + self.rotation * DVec3::new(x * half.x, y * half.y, 0.0))
            .map(|corner| seat.to_parent(corner))
    }

    /// Where a ray meets its front: how far that is, and the pixel of the interface.
    pub fn hit(&self, from: DVec3, way: DVec3) -> Option<(f64, Vec2)> {
        let back = self.rotation.inverse();
        let (from, way) = (back * (from - self.centre), back * way);
        if from.z <= 0.0 || way.z >= -1e-6 {
            return None;
        }
        let away = -from.z / way.z;
        let share = (from + way * away).truncate() / Self::half();
        let at = (share * DVec2::new(0.5, -0.5) + 0.5).as_vec2();
        let is_on = at.cmpge(Vec2::ZERO).all() && at.cmple(Vec2::ONE).all();
        is_on.then(|| (away, at * Vec2::new(SIZE.0 as f32, SIZE.1 as f32)))
    }

    /// How a head sees it. `None` for one which isn't before it.
    pub fn seen_from(&self, head: &Pose, (from, way): (DVec3, DVec3)) -> Option<Glass> {
        let place = self.rotation.inverse() * (head.position - self.centre);
        if place.z < 0.05 {
            return None;
        }
        let half = Self::half();
        Some(Glass {
            eye: head.position,
            head: head.rotation,
            rotation: self.rotation,
            half: (half.y / place.z) as f32,
            shift: (-place.truncate() / place.z).as_vec2(),
            aspect: (half.x / half.y) as f32,
            from,
            way,
        })
    }
}

/// The beam of a controller, and the dot where it ends on something. `length` is how far that is, if there is anything. Both turn their
/// flat side to `eye`, all in the world.
pub fn beam(ray: &ControllerRay, length: Option<f64>, eye: DVec3) -> ([Panel<'static>; 2], usize) {
    let long = length.unwrap_or(POINTER_LENGTH).clamp(0.0, POINTER_LENGTH);
    let tip = ray.point_at(long);
    let towards = (eye - ray.origin).normalize_or(DVec3::Y);
    let side = ray.direction.cross(towards).normalize_or(DVec3::X) * BEAM;
    let plain = |corners| Panel {
        corners,
        picture: None,
        colour: LIGHT,
    };
    let beam = plain([tip, tip, ray.origin - side, ray.origin + side]);
    let back = (eye - tip).normalize_or(DVec3::Z);
    let right = DVec3::Y.cross(back).normalize_or(DVec3::X) * DOT;
    let up = back.cross(right);
    let dot = plain([
        tip - right + up,
        tip + right + up,
        tip - right - up,
        tip + right - up,
    ]);
    // one which ends in the air has no dot
    let ends = length.is_some_and(|length| length <= POINTER_LENGTH);
    ([beam, dot], if ends { 2 } else { 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIDDLE: Vec2 = Vec2::new(640.0, 400.0);

    #[test]
    fn a_ray_finds_the_pixel_it_points_at() {
        let sheet = Sheet::before(0.0, 0.0);
        let straight = |from: DVec3| sheet.hit(from, DVec3::NEG_Z);
        let (away, at) = straight(DVec3::new(0.0, -LOW, 0.0)).expect("the middle");
        assert!(
            (away - AWAY).abs() < 1e-9 && at.distance(MIDDLE) < 0.01,
            "{away} {at}"
        );
        // a quarter of the width to the right, and up
        let (_, at) = straight(DVec3::new(WIDE * 0.25, 0.1, 0.2)).expect("on it");
        assert!((at.x - 960.0).abs() < 0.01 && at.y < 400.0, "{at}");
        assert!(straight(DVec3::new(WIDE, 0.0, 0.0)).is_none(), "beside it");
        assert!(straight(DVec3::new(0.0, 0.0, -2.0)).is_none(), "behind it");
        assert!(sheet.hit(DVec3::ZERO, DVec3::Z).is_none(), "the other way");
    }

    #[test]
    fn the_sheet_stands_where_the_head_is_turned_to_and_as_high_as_the_seat() {
        let sheet = Sheet::before(std::f64::consts::FRAC_PI_2, 0.3);
        assert!(sheet.centre.distance(DVec3::new(-AWAY, 0.3 - LOW, 0.0)) < 1e-9);
        let (_, at) = sheet
            .hit(DVec3::new(0.0, 0.3 - LOW, 0.0), DVec3::NEG_X)
            .expect("to the left");
        assert!(at.distance(MIDDLE) < 0.01);
    }

    /// What is seen through a pixel of the sheet is where the ray through this pixel goes.
    #[test]
    fn the_glass_has_the_shape_of_the_sheet() {
        let sheet = Sheet::before(0.4, 0.1);
        let eye = DVec3::new(0.07, 0.15, -0.1);
        let head = |position| Pose {
            position,
            rotation: DQuat::IDENTITY,
        };
        let ahead = (eye, DVec3::NEG_Z);
        let glass = sheet.seen_from(&head(eye), ahead).expect("before it");
        for (x, y) in [(-0.9_f32, 0.8_f32), (0.0, 0.0), (0.6, -0.7)] {
            let aside = (Vec2::new(x * glass.aspect, y) * glass.half + glass.shift).as_dvec2();
            let way = glass.rotation * aside.extend(-1.0).normalize();
            let (_, at) = sheet.hit(eye, way).expect("on the sheet");
            let wanted = Vec2::new((x + 1.0) * 640.0, (1.0 - y) * 400.0);
            assert!(at.distance(wanted) < 0.05, "{at} for {wanted}");
        }
        assert!(sheet.seen_from(&head(sheet.centre), ahead).is_none());
    }

    #[test]
    fn the_beam_ends_where_something_is() {
        let ray = ControllerRay {
            origin: DVec3::new(0.2, -0.3, -0.2),
            direction: DVec3::NEG_Z,
            length: POINTER_LENGTH,
        };
        let (panels, count) = beam(&ray, Some(0.5), DVec3::ZERO);
        assert_eq!(count, 2);
        let tip = DVec3::new(0.2, -0.3, -0.7);
        assert!(panels[0].corners[0].distance(tip) < 1e-9 && panels[0].corners[0] == panels[0].corners[1]);
        let [.., left, right] = panels[0].corners;
        assert!((left.distance(right) - 2.0 * BEAM).abs() < 1e-9);
        let dot = panels[1].corners.iter().sum::<DVec3>() / 4.0;
        assert!(dot.distance(tip) < 1e-9);
        // nothing there, or too far
        for length in [None, Some(9.0)] {
            let (panels, count) = beam(&ray, length, DVec3::ZERO);
            assert_eq!(count, 1);
            assert!((panels[0].corners[0].z + 2.2).abs() < 1e-9);
        }
    }
}
