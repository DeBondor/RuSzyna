// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/map.cpp (the transform of render_contents)
//! The plan the map is drawn in, and the window onto it.

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::math;
use serde::{Deserialize, Serialize};

/// The farthest a place of the plan may be from the origin, metres. What is farther comes from a broken number.
const FARTHEST: f64 = 1.0e8;

/// A place of the world on the plan: metres to the east (`x`) and to the north (`y`). North is `+z` of the world and east is
/// `-x`, as the original draws its map.
pub fn plan(point: DVec3) -> DVec2 {
    DVec2::new(-point.x, point.z)
}

/// The place of the world at a height which is there on the plan.
pub fn world(point: DVec2, height: f64) -> DVec3 {
    DVec3::new(-point.x, height, point.y)
}

/// Whether a place can be drawn at all.
pub(crate) fn is_sound(point: DVec2) -> bool {
    point.abs().max_element() < FARTHEST
}

/// The unit vector to the right of a way on the plan.
pub(crate) fn right_of(way: DVec2) -> DVec2 {
    DVec2::new(way.y, -way.x)
}

/// A rectangle of the plan along its axes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    /// The south-western corner.
    pub min: DVec2,
    /// The north-eastern corner.
    pub max: DVec2,
}

impl Default for Rect {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl Rect {
    /// With nothing in it: what is joined to it makes it.
    pub const EMPTY: Rect = Rect {
        min: DVec2::INFINITY,
        max: DVec2::NEG_INFINITY,
    };

    /// The smallest one around the points.
    pub fn around(points: impl IntoIterator<Item = DVec2>) -> Self {
        points.into_iter().fold(Self::EMPTY, |all, point| Self {
            min: all.min.min(point),
            max: all.max.max(point),
        })
    }

    /// A square around a point.
    pub fn about(point: DVec2, reach: f64) -> Self {
        Self {
            min: point - reach,
            max: point + reach,
        }
    }

    /// The smallest one around both.
    pub fn union(self, other: Self) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    /// Larger by so much on each side.
    pub fn grown(self, by: f64) -> Self {
        Self {
            min: self.min - by,
            max: self.max + by,
        }
    }

    /// Nothing was put in.
    pub fn is_empty(&self) -> bool {
        !(self.min.x <= self.max.x && self.min.y <= self.max.y)
    }

    /// Whether they touch.
    pub fn meets(&self, other: &Self) -> bool {
        self.min.cmple(other.max).all() && other.min.cmple(self.max).all()
    }

    /// Whether a point is in it.
    pub fn holds(&self, point: DVec2) -> bool {
        self.min.cmple(point).all() && point.cmple(self.max).all()
    }

    /// The middle.
    pub fn middle(&self) -> DVec2 {
        (self.min + self.max) * 0.5
    }

    /// The width and the height.
    pub fn size(&self) -> DVec2 {
        self.max - self.min
    }
}

/// The window onto the plan: what of it is seen in a picture of some size. Pixels count from the upper left corner, to the right
/// and down.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    /// What of the plan is in the middle.
    pub centre: DVec2,
    /// Metres of the plan in a pixel.
    pub scale: f64,
    /// The bearing which is up, radians clockwise from north.
    pub turn: f64,
    /// The width and the height, pixels.
    pub size: [f32; 2],
}

/// The finest and the coarsest scale, metres in a pixel.
const SCALES: [f64; 2] = [0.01, 10_000.0];

impl View {
    /// North up, on a place.
    pub fn new(centre: DVec2, scale: f64, size: [f32; 2]) -> Self {
        Self {
            centre,
            scale: scale.clamp(SCALES[0], SCALES[1]),
            turn: 0.0,
            size,
        }
    }

    /// The whole of a rectangle, with a margin in pixels around it.
    pub fn of(rect: Rect, size: [f32; 2], margin: f32) -> Self {
        if rect.is_empty() {
            return Self::new(DVec2::ZERO, 10.0, size);
        }
        let room = size.map(|side| f64::from((side - 2.0 * margin).max(1.0)));
        let extent = rect.size();
        let scale = (extent.x / room[0]).max(extent.y / room[1]).max(0.05);
        Self::new(rect.middle(), scale, size)
    }

    /// The directions of the picture on the plan: to the right and up.
    fn axes(&self) -> (DVec2, DVec2) {
        let up = DVec2::new(math::sin(self.turn), math::cos(self.turn));
        (right_of(up), up)
    }

    fn half(&self) -> DVec2 {
        DVec2::new(f64::from(self.size[0]), f64::from(self.size[1])) * 0.5
    }

    /// Where a place of the plan is in the picture, pixels.
    pub fn to_picture(&self, point: DVec2) -> [f32; 2] {
        let at = self.pixel(point);
        [at.x as f32, at.y as f32]
    }

    pub(crate) fn pixel(&self, point: DVec2) -> DVec2 {
        let (right, up) = self.axes();
        let off = (point - self.centre) / self.scale;
        self.half() + DVec2::new(off.dot(right), -off.dot(up))
    }

    /// What of the plan is at a pixel.
    pub fn to_plan(&self, pixel: [f32; 2]) -> DVec2 {
        let (right, up) = self.axes();
        let off = (DVec2::new(f64::from(pixel[0]), f64::from(pixel[1])) - self.half()) * self.scale;
        self.centre + right * off.x - up * off.y
    }

    /// The part of the plan which is seen; when turned, the rectangle around it.
    pub fn seen(&self) -> Rect {
        let [width, height] = self.size;
        Rect::around(
            [[0.0, 0.0], [width, 0.0], [0.0, height], [width, height]].map(|corner| self.to_plan(corner)),
        )
    }

    /// Nearer (`factor` above 1) or farther. What is at the pixel stays there. The original brings it to the middle and moves the
    /// mouse after it.
    pub fn zoom(&mut self, pixel: [f32; 2], factor: f64) {
        if !(factor.is_finite() && factor > 0.0) {
            return;
        }
        let kept = self.to_plan(pixel);
        self.scale = (self.scale / factor).clamp(SCALES[0], SCALES[1]);
        self.centre += kept - self.to_plan(pixel);
    }

    /// Drags the plan by so many pixels.
    pub fn pan(&mut self, by: [f32; 2]) {
        let half = self.size.map(|side| side * 0.5);
        self.centre = self.to_plan([half[0] - by[0], half[1] - by[1]]);
    }

    /// Follows something which goes a way in the world: it is in the middle, and its way is up. A way straight up or of no length
    /// leaves the picture as it is turned.
    pub fn follow(&mut self, place: DVec3, way: DVec3) {
        self.centre = plan(place);
        let way = plan(way);
        if way.length_squared() > 1e-12 {
            self.turn = math::atan2(way.x, way.y);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(one: DVec2, other: DVec2) -> bool {
        one.distance(other) < 1e-3
    }

    #[test]
    fn north_is_up_and_east_is_to_the_right() {
        let view = View::new(DVec2::new(100.0, 200.0), 2.0, [400.0, 300.0]);
        assert_eq!(view.to_picture(DVec2::new(100.0, 200.0)), [200.0, 150.0]);
        // 20 m towards +z is north, 20 m towards -x is east
        assert_eq!(
            view.to_picture(plan(DVec3::new(-100.0, 5.0, 220.0))),
            [200.0, 140.0]
        );
        assert_eq!(
            view.to_picture(plan(DVec3::new(-120.0, 5.0, 200.0))),
            [210.0, 150.0]
        );
        assert_eq!(
            world(plan(DVec3::new(-100.0, 5.0, 220.0)), 5.0),
            DVec3::new(-100.0, 5.0, 220.0)
        );
    }

    #[test]
    fn a_turned_view_goes_there_and_back() {
        let mut view = View::new(DVec2::ZERO, 0.5, [640.0, 480.0]);
        // a train to the west
        view.follow(DVec3::new(50.0, 0.0, 10.0), DVec3::new(1.0, 0.0, 0.0));
        let ahead = view.to_picture(plan(DVec3::new(60.0, 0.0, 10.0)));
        assert!(
            (ahead[0] - 320.0).abs() < 1e-3 && (ahead[1] - 220.0).abs() < 1e-3,
            "{ahead:?}"
        );
        let point = DVec2::new(13.0, -77.0);
        assert!(near(view.to_plan(view.to_picture(point)), point));
        assert!(view.seen().holds(view.centre));
        let turn = view.turn;
        view.follow(DVec3::ZERO, DVec3::Y);
        assert_eq!(view.turn, turn);
    }

    #[test]
    fn zooming_keeps_what_is_under_the_mouse_and_panning_drags_it() {
        let mut view = View::new(DVec2::new(5.0, 6.0), 4.0, [500.0, 500.0]);
        view.turn = 0.4;
        let mouse = [100.0, 420.0];
        let under = view.to_plan(mouse);
        view.zoom(mouse, 8.0);
        assert!((view.scale - 0.5).abs() < 1e-12 && near(view.to_plan(mouse), under));
        view.pan([30.0, -12.0]);
        assert!(near(view.to_plan([130.0, 408.0]), under));
        view.zoom(mouse, f64::NAN);
        view.zoom(mouse, 1e30);
        assert_eq!(view.scale, SCALES[0]);
    }

    #[test]
    fn a_view_of_a_rectangle_has_all_of_it() {
        let rect = Rect::around([DVec2::new(-10.0, 0.0), DVec2::new(990.0, 100.0)]);
        let view = View::of(rect, [220.0, 200.0], 10.0);
        assert!((view.scale - 5.0).abs() < 1e-9);
        assert!(view.seen().holds(rect.min) && view.seen().holds(rect.max));
        assert!(View::of(Rect::EMPTY, [10.0, 10.0], 20.0).scale > 0.0);
        assert!(Rect::EMPTY.is_empty() && !rect.is_empty() && !Rect::EMPTY.meets(&rect));
    }
}
