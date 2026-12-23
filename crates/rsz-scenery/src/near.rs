// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/routeprefetch.h
//! Which squares of a scenery are needed: those around a place, and those a train comes to soon.
//!
//! The squares are those the shapes are put together by, [`CELL`] metres wide. The route itself is for whoever has the tracks; here it
//! is a list of points with their distance along it, one every [`ROUTE_STEP`] metres or so.

use std::collections::HashSet;

use rsz_core::glam::DVec3;

use crate::CELL;

/// How far ahead in time the way of a train is looked along, seconds.
pub const HORIZON: f64 = 60.0;
/// From one point of a route to the next, metres.
pub const ROUTE_STEP: f64 = 200.0;
/// How many squares of a route to read at once: more would keep the ones around the player waiting.
pub const AT_ONCE: usize = 4;

/// A square of the world: its number along x and along z.
pub type Square = (i32, i32);

/// The square a place is in.
pub fn square_of(place: DVec3) -> Square {
    let number = |along: f64| (along / CELL).floor() as i32;
    (number(place.x), number(place.z))
}

/// How far the place is from the square, as seen from above. 0 inside of it.
pub fn distance_to(square: Square, place: DVec3) -> f64 {
    let away = |number: i32, along: f64| {
        let low = f64::from(number) * CELL;
        (low - along).max(along - low - CELL).max(0.0)
    };
    rsz_core::math::hypot(away(square.0, place.x), away(square.1, place.z))
}

/// The squares nearer than the distance, the nearest first. No more than 100 km count.
pub fn squares_near(place: DVec3, distance: f64) -> Vec<Square> {
    const FARTHEST: f64 = 100_000.0;
    let distance = distance.min(FARTHEST);
    if !(place.is_finite() && distance >= 0.0) {
        return Vec::new();
    }
    let mut squares = Vec::new();
    let reach = DVec3::new(distance, 0.0, distance);
    let (low, high) = (square_of(place - reach), square_of(place + reach));
    for z in low.1..=high.1 {
        for x in low.0..=high.0 {
            let away = distance_to((x, z), place);
            if away <= distance {
                squares.push((away, (x, z)));
            }
        }
    }
    squares.sort_by(|a, b| a.0.total_cmp(&b.0));
    squares.into_iter().map(|(_, square)| square).collect()
}

/// How far a train gets within the [`HORIZON`] at a speed in metres per second.
pub fn reach(speed: f64) -> f64 {
    speed.max(0.0) * HORIZON
}

/// The way a vehicle moves, told by where it went: the cab it is driven from doesn't say it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Heading {
    from: Option<DVec3>,
    way: DVec3,
}

impl Heading {
    /// The vehicle is at the place now. Gives the way it moves, 1 long; zero until it went a metre. For another vehicle begin with
    /// a new one.
    pub fn update(&mut self, place: DVec3) -> DVec3 {
        let from = *self.from.get_or_insert(place);
        let moved = place - from;
        if moved.length() >= 1.0 {
            self.way = moved.normalize();
            self.from = Some(place);
        }
        self.way
    }
}

/// A point of a route, and how far along it is, metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoutePoint {
    /// Where it is.
    pub place: DVec3,
    /// How far it is.
    pub distance: f64,
}

/// The squares to have for a route, each once, in the order the train comes to them. `around` metres to both sides of the route are
/// looked at. Those `is_there` tells are kept in the list, and of the others no more than `at_once`: the next ones come as these
/// are read. Those `is_near` tells are left out, for they are read because the player is near.
pub fn squares_ahead(
    route: &[RoutePoint],
    around: f64,
    at_once: usize,
    is_near: impl Fn(Square) -> bool,
    is_there: impl Fn(Square) -> bool,
) -> Vec<Square> {
    let mut points: Vec<&RoutePoint> = route.iter().collect();
    points.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    let (mut squares, mut seen, mut asked) = (Vec::new(), HashSet::new(), 0);
    for point in points {
        for square in squares_near(point.place, around) {
            if !seen.insert(square) || is_near(square) {
                continue;
            }
            if !is_there(square) {
                if asked == at_once {
                    continue;
                }
                asked += 1;
            }
            squares.push(square);
        }
    }
    squares
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, z: f64) -> DVec3 {
        DVec3::new(x, 7.0, z)
    }

    #[test]
    fn squares_around_a_place() {
        assert_eq!(square_of(at(-0.5, 1000.0)), (-1, 1));
        assert_eq!(squares_near(at(500.0, 500.0), 499.0), [(0, 0)]);
        let near = squares_near(at(900.0, 500.0), 600.0);
        assert_eq!(near[..2], [(0, 0), (1, 0)]);
        assert_eq!(near.len(), 6);
        assert_eq!(distance_to((2, 1), at(1000.0, 500.0)), 1_250_000.0_f64.sqrt());
        assert!(squares_near(at(f64::NAN, 0.0), 10.0).is_empty());
        assert!(squares_near(at(0.0, 0.0), 1e300).len() < 50_000);
    }

    // test_world_streaming_route.cpp
    #[test]
    fn the_reach_grows_with_the_speed() {
        assert_eq!((reach(0.0), reach(-5.0), reach(10.0)), (0.0, 0.0, 600.0));
    }

    #[test]
    fn the_heading_is_the_way_it_went() {
        let mut heading = Heading::default();
        for (x, expected) in [(0.0, 0.0), (0.5, 0.0), (2.0, 1.0), (2.0, 1.0), (-1.0, -1.0)] {
            assert_eq!(heading.update(at(x, 0.0)), DVec3::new(expected, 0.0, 0.0), "{x}");
        }
    }

    #[test]
    fn squares_come_in_the_order_of_the_route() {
        let route: Vec<_> = [(2500.0, 2500.0), (300.0, 300.0), (1200.0, 1200.0), (900.0, 900.0)]
            .map(|(x, distance)| RoutePoint {
                place: at(x, 500.0),
                distance,
            })
            .to_vec();
        let none = |_| false;
        assert_eq!(
            squares_ahead(&route, 0.0, 8, none, none),
            [(0, 0), (1, 0), (2, 0)]
        );
        // those around the player are left out
        assert_eq!(
            squares_ahead(&route, 0.0, 8, |square| square == (0, 0), none),
            [(1, 0), (2, 0)]
        );
        // of those which aren't there yet only the first few, those which are there all
        let long: Vec<_> = (0..6)
            .map(|index| RoutePoint {
                place: at(500.0 + f64::from(index) * 1000.0, 500.0),
                distance: f64::from(index),
            })
            .collect();
        let odd = |square: Square| square.0 % 2 == 1;
        let ahead = squares_ahead(&long, 0.0, 2, none, odd);
        assert_eq!(ahead, [(0, 0), (1, 0), (2, 0), (3, 0), (5, 0)]);
        assert_eq!(squares_ahead(&long[..1], 600.0, 8, none, none).len(), 5);
    }
}
