// SPDX-License-Identifier: MPL-2.0
//! The part of the picture something takes, so that what is made for it alone needn't be made for all of the picture.

use glam::{Mat4, Vec2, Vec3, Vec4, Vec4Swizzles};

/// An upright rectangle of the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Patch {
    /// The corners in the clip space, -1 to 1 in the picture.
    low: Vec2,
    high: Vec2,
    /// Distance along the view of the nearest thing in it, metres.
    pub nearest: f32,
}

impl Patch {
    /// Around a box: its middle and half of its sides in a frame, and what takes that frame to the clip space, where the last number is the
    /// distance along the view. What is nearer than `near` isn't seen. `None`: no part of the box is in the picture.
    pub fn of_box(centre: Vec3, half: Vec3, to_clip: &Mat4, near: f32) -> Option<Self> {
        let corners: [Vec4; 8] = std::array::from_fn(|corner| {
            let side = |axis: usize| if corner >> axis & 1 == 0 { -1.0 } else { 1.0 };
            *to_clip * (centre + half * Vec3::new(side(0), side(1), side(2))).extend(1.0)
        });
        let mut found: Option<Self> = None;
        let mut add = |place: Vec4| {
            let at = place.xy() / place.w;
            let point = Self {
                low: at,
                high: at,
                nearest: place.w,
            };
            found = Some(found.map_or(point, |found| found.with(point)));
        };
        for (number, corner) in corners.iter().enumerate() {
            if corner.w >= near {
                add(*corner);
            }
            // where the edges go through the near plane
            for axis in 0..3 {
                let other = corners[number | 1 << axis];
                if number >> axis & 1 == 0 && (corner.w < near) != (other.w < near) {
                    let share = (near - corner.w) / (other.w - corner.w);
                    add(corner.lerp(other, share).xyz().extend(near));
                }
            }
        }
        found.filter(|found| {
            let numbers = found.low.is_finite() && found.high.is_finite();
            numbers && found.low.cmple(Vec2::ONE).all() && found.high.cmpge(Vec2::NEG_ONE).all()
        })
    }

    /// Around both.
    pub fn with(self, other: Self) -> Self {
        Self {
            low: self.low.min(other.low),
            high: self.high.max(other.high),
            nearest: self.nearest.min(other.nearest),
        }
    }

    /// The pixels it takes in a picture of a size, with so many more around it: the left upper corner and the size.
    pub fn pixels(&self, (width, height): (u32, u32), margin: f32) -> [u32; 4] {
        let size = Vec2::new(width as f32, height as f32);
        // up in the clip space is down in the rows of a picture
        let left_top = Vec2::new(self.low.x + 1.0, 1.0 - self.high.y) * 0.5 * size - margin;
        let right_bottom = Vec2::new(self.high.x + 1.0, 1.0 - self.low.y) * 0.5 * size + margin;
        let from = left_top.floor().clamp(Vec2::ZERO, size - 1.0);
        let to = right_bottom.ceil().clamp(from + 1.0, size);
        [from.x, from.y, to.x - from.x, to.y - from.y].map(|number| number as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, View};

    /// A view of 90 degrees up and across, along -z.
    fn clip() -> Mat4 {
        let camera = Camera {
            fov: std::f32::consts::FRAC_PI_2,
            ..Camera::default()
        };
        View::new(&camera, 1.0, Vec2::ZERO).clip
    }

    #[test]
    fn a_box_ahead_takes_its_part_of_the_picture() {
        // almost 1 m to each side at 10 m, above the middle
        let patch = Patch::of_box(
            Vec3::new(0.0, 4.5, -10.0),
            Vec3::new(0.99, 0.49, 0.0),
            &clip(),
            0.1,
        );
        let patch = patch.expect("it is in the view");
        assert!((patch.nearest - 10.0).abs() < 1e-4);
        assert_eq!(patch.pixels((200, 200), 0.0), [90, 50, 20, 10]);
        assert_eq!(patch.pixels((200, 200), 5.0), [85, 45, 30, 20]);
        assert_eq!(patch.pixels((200, 200), 1e6), [0, 0, 200, 200]);
    }

    #[test]
    fn what_is_beside_or_behind_takes_nothing() {
        for centre in [Vec3::new(30.0, 0.0, -10.0), Vec3::new(0.0, 0.0, 10.0)] {
            assert_eq!(Patch::of_box(centre, Vec3::ONE, &clip(), 0.1), None);
        }
        assert_eq!(Patch::of_box(Vec3::NAN, Vec3::ONE, &clip(), 0.1), None);
    }

    #[test]
    fn a_sheet_under_the_camera_is_seen_up_to_the_horizon() {
        // a sea 3 m below, 1 km to each side: all of the lower half of the picture
        let patch = Patch::of_box(
            Vec3::new(0.0, -3.0, 0.0),
            Vec3::new(1000.0, 0.0, 1000.0),
            &clip(),
            0.1,
        );
        let [x, y, width, height] = patch.expect("it is seen").pixels((200, 200), 0.0);
        assert_eq!((x, width, y + height), (0, 200, 200));
        assert!((99..=101).contains(&y), "{y}");
    }

    #[test]
    fn two_are_held_by_one() {
        let of = |x| Patch::of_box(Vec3::new(x, 0.0, -10.0), Vec3::ONE, &clip(), 0.1).expect("a patch");
        let [x, _, width, _] = of(-5.0).with(of(5.0)).pixels((200, 200), 0.0);
        assert!(x < 45 && x + width > 155);
    }
}
