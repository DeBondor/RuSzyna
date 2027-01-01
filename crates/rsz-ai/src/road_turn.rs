// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/roadturn.h, world/roadturn.cpp
//! How fast the computer drives a road vehicle round the corner of a crossing.

use rsz_core::math;
use rsz_track::Segment;

use crate::state::least_speed;

/// The acceleration to the side a driver turns with in the town \[m/s²\]: about a quarter of what the tyres hold on a dry road.
const COMFORT: f64 = 2.5;
/// The most at a turn, however wide it is \[km/h\].
const FASTEST: f64 = 30.0;
/// The least \[km/h\]: the points of a scenery can make a corner sharper than any car can turn.
const SLOWEST: f64 = 10.0;

/// The way over a crossing (`Way`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corner {
    /// How long it is \[m\].
    pub length: f64,
    /// How far the road turns from its start to its end \[rad\].
    pub turn: f64,
}

impl Corner {
    /// The one of a path (`Through`).
    pub fn of(path: &Segment) -> Self {
        let length = path.length();
        if length.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
            return Self::default();
        }
        // the directions from the points of the curve, as its control vectors can be zero
        let first = path.point(0.02) - path.point(0.0);
        let last = path.point(1.0) - path.point(0.98);
        let lengths = first.length() * last.length();
        if lengths.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
            return Self::default();
        }
        Self {
            length,
            turn: math::acos((first.dot(last) / lengths).clamp(-1.0, 1.0)),
        }
    }

    /// The comfortable speed on its mean radius \[km/h\] (`Speed`): the tightest one of a curve given by its control points is often
    /// that of a kink no driver follows.
    pub fn speed(self) -> f64 {
        let turn = self.turn.abs();
        if self.length <= 0.0 || turn <= 0.0 {
            return FASTEST;
        }
        (3.6 * (COMFORT * self.length / turn).sqrt()).clamp(SLOWEST, FASTEST)
    }
}

/// The speed at a crossing with a limit, under 0 for none, over a way by its number in the original (`Limit`): 1 is straight on, 0
/// none picked. The turn never lifts the limit, a stop among them.
pub fn limit(allowed: f64, route: i8, corner: Corner) -> f64 {
    if route != 0 && route != 1 {
        least_speed(allowed, corner.speed())
    } else {
        allowed
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `test_road_turn.cpp`.

    use std::f64::consts::PI;

    use rsz_core::glam::DVec3;
    use rsz_track::{Division, Shape};

    use super::*;

    fn path(controls: Option<[DVec3; 2]>, end: DVec3) -> Segment {
        let shape = Shape {
            start: DVec3::ZERO,
            controls,
            end,
            step: 1.0,
            ..Shape::default()
        };
        Segment::new(&shape, &Division::default(), &mut |fault| panic!("{fault:?}"))
    }

    /// A turn by 90 degrees on a radius.
    fn quarter(radius: f64) -> Corner {
        let control = 4.0 / 3.0 * math::tan(PI / 8.0) * radius;
        Corner::of(&path(
            Some([
                DVec3::new(0.0, 0.0, control),
                DVec3::new(radius - control, 0.0, radius),
            ]),
            DVec3::new(radius, 0.0, radius),
        ))
    }

    fn near(one: f64, other: f64, share: f64) -> bool {
        (one - other).abs() <= share * other.abs()
    }

    #[test]
    fn the_speed_goes_with_the_root_of_the_mean_radius() {
        let speed = |radius: f64, turn: f64| {
            Corner {
                length: 0.5 * PI * radius,
                turn,
            }
            .speed()
        };
        let quarter = 0.5 * PI;
        assert!(near(speed(10.0, quarter), 18.0, 1e-9));
        assert!(near(speed(20.0, quarter), 3.6 * 50.0_f64.sqrt(), 1e-9));
        assert_eq!((speed(1.0, quarter), speed(100.0, quarter)), (10.0, 30.0));
        // to the other side
        assert!(near(speed(10.0, -quarter), 18.0, 1e-9));
        // straight on across the main road, or no way known
        assert_eq!(speed(20.0, 0.0), 30.0);
        assert_eq!(Corner::default().speed(), 30.0);
    }

    #[test]
    fn the_corner_is_read_from_the_path() {
        let turn = quarter(10.0);
        assert!(near(turn.length, 0.5 * PI * 10.0, 0.01), "{turn:?}");
        assert!(near(turn.turn, 0.5 * PI, 0.03), "{turn:?}");
        let straight = Corner::of(&path(None, DVec3::new(0.0, 0.0, 20.0)));
        assert!(straight.turn.abs() < 1e-6, "{straight:?}");
    }

    #[test]
    fn a_car_slows_down_for_the_turn_which_never_lifts_the_limit() {
        let speed = |allowed, radius, route| limit(allowed, route, quarter(radius));
        for route in [3, -3] {
            assert!(near(speed(-1.0, 10.0, route), 18.0, 0.03), "{route}");
        }
        assert!(near(speed(50.0, 10.0, 3), 18.0, 0.03));
        assert_eq!(speed(12.0, 10.0, 3), 12.0);
        // closed by the scenery
        assert_eq!(speed(0.0, 10.0, 3), 0.0);
        // a wide turn
        assert_eq!(speed(-1.0, 60.0, 3), 30.0);
        // straight on, and no way picked yet
        assert_eq!([speed(-1.0, 10.0, 1), speed(50.0, 10.0, 1)], [-1.0, 50.0]);
        assert_eq!(speed(50.0, 10.0, 0), 50.0);
        // straight on from the other end counts as a turn
        let straight = Corner::of(&path(None, DVec3::new(0.0, 0.0, 20.0)));
        assert_eq!(limit(50.0, -1, straight), 30.0);
    }
}
