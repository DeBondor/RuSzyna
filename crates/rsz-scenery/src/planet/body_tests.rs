// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_world_geometry.cpp, tests/unit/test_planet_track_vehicles.cpp, tests/unit/test_planet_roads.cpp
use std::f64::consts::PI;

use proptest::prelude::*;

use super::*;

const DEGREE: f64 = PI / 180.0;
const PLANE: Body = Body::PLANE;
const EARTH: Body = Body::EARTH;

fn near(a: DVec3, b: DVec3, most: f64) {
    assert!((a - b).length() < most, "{a} isn't {b}");
}

fn at_degrees(latitude: f64, longitude: f64, height: f64) -> DVec3 {
    EARTH.to_cartesian(Geodetic {
        latitude: latitude * DEGREE,
        longitude: longitude * DEGREE,
        height,
    })
}

#[test]
fn metres_come_back_the_same_through_micrometres() {
    for value in [
        123.4567,
        -48_211.25,
        0.000_001,
        524_287.999_999,
        -0.1,
        6_378_137.0,
    ] {
        let place = Position::from_metres(DVec3::splat(value));
        assert_eq!(place.to_metres(), DVec3::splat(value));
    }
    assert_eq!((micrometres(0.001), micrometres(-0.000_000_5)), (1000, -1));
    let point = DVec3::new(6_378_137.123_456, -12.5, 0.000_003);
    assert_eq!(Position::from_metres(point).to_metres(), point);
}

#[test]
fn differences_of_positions_are_exact() {
    let far = 6_378_137_000_000;
    let (a, b) = (Position { x: far, y: 0, z: 1 }, Position { x: -far, y: 5, z: -1 });
    assert_eq!((a - b) + b, a);
    assert_eq!((a - b).x, 12_756_274_000_000);
}

#[test]
fn what_does_not_fit_in_micrometres_is_none() {
    assert_eq!(micrometres_checked(1.5), Some(1_500_000));
    assert!(micrometres_checked(-9.1e12).is_some());
    for bad in [1e13, f64::NAN, f64::INFINITY] {
        assert_eq!(micrometres_checked(bad), None);
    }
}

#[test]
fn the_vertical_of_the_bodies() {
    assert_eq!(PLANE.up(DVec3::new(1000.0, -5.0, 3.0e6)), DVec3::Y);
    let (a, b) = EARTH.semi_axes();
    near(EARTH.up(DVec3::X * a), DVec3::X, 1e-15);
    near(EARTH.up(DVec3::Z * b), DVec3::Z, 1e-15);
    // the geodetic one, not the way from the middle
    let (latitude, longitude) = (45.0 * DEGREE, 20.0 * DEGREE);
    let expected = DVec3::new(
        latitude.cos() * longitude.cos(),
        latitude.cos() * longitude.sin(),
        latitude.sin(),
    );
    near(EARTH.up(at_degrees(45.0, 20.0, 0.0)), expected, 1e-12);
    let ball = Body::ball(1000.0).unwrap();
    let point = DVec3::new(300.0, -400.0, 500.0);
    near(ball.up(point), point.normalize(), 1e-15);
    // in the very middle no way is up
    assert_eq!(EARTH.up(DVec3::ZERO), DVec3::Z);
    assert!(EARTH.local_frame(DVec3::ZERO).is_finite());
    assert!(Body::ball(0.0).is_none() && Body::ball(f64::NAN).is_none());
}

#[test]
fn geodetic_places_go_there_and_back_to_a_micrometre() {
    for latitude in [-90.0, -54.3, 0.0, 0.0001, 52.2297, 89.9999, 90.0] {
        for height in [-430.0, 0.0, 8848.86, 100_000.0] {
            let back = EARTH.to_geodetic(at_degrees(latitude, 21.0122, height));
            assert!((back.latitude - latitude * DEGREE).abs() < 1e-12, "{latitude}");
            assert!((back.height - height).abs() < 1e-6, "{latitude} {height}");
        }
    }
    let point = Geodetic {
        latitude: 0.5,
        longitude: 0.5,
        height: 10.0,
    };
    assert_eq!(PLANE.to_cartesian(point), DVec3::ZERO);
    assert_eq!(PLANE.to_geodetic(DVec3::new(1.0, 2.0, 3.0)).height, 0.0);
}

#[test]
fn a_body_is_written_and_read_back() {
    for body in [EARTH, PLANE, Body::FICTIONAL, Body::ball(6_371_000.0).unwrap()] {
        assert_eq!(Body::from_bytes(&body.to_bytes()), Some(body));
    }
    let of = |kind: u8, a: f64, b: f64| {
        let mut bytes = vec![kind];
        bytes.extend(a.to_le_bytes());
        bytes.extend(b.to_le_bytes());
        Body::from_bytes(&bytes)
    };
    // the poles farther out than the equator, another Earth, a plane with a size, an unknown kind, a record cut short
    assert_eq!(of(1, 1.0, 2.0), None);
    assert_eq!(of(0, 6_378_000.0, 6_356_000.0), None);
    assert_eq!(of(2, 1.0, 1.0), None);
    assert_eq!(of(3, 2.0, 1.0), None);
    assert_eq!(of(1, f64::INFINITY, 1.0), None);
    assert_eq!(Body::from_bytes(&[0; 10]), None);
}

#[test]
fn the_slope_of_a_track_is_that_against_the_vertical_there() {
    for ahead in [
        DVec3::new(0.6, -0.008, 0.8),
        DVec3::new(-0.0, 0.0, 1.0),
        DVec3::new(0.1, 0.012_345_678_9, -0.99),
    ] {
        let slope = PLANE.track_gradient(ahead, DVec3::new(1234.5, 6.0, -789.0));
        assert_eq!(slope.to_bits(), (-ahead.y).to_bits());
    }
    // at the equator, where up is +x: to the north, climbing by 1 per mille
    let at = DVec3::X * EARTH.semi_axes().0;
    let climbing = DVec3::new(0.001, 0.0, 1.0).normalize();
    let slope = EARTH.track_gradient(climbing, at);
    assert!((slope + 0.001 / 1.000_001_f64.sqrt()).abs() < 1e-8);
    // level 1 km to the north, where the vertical has turned
    let turned = 1000.0 / 6_335_439.0;
    let north = EARTH.to_cartesian(Geodetic {
        latitude: turned,
        ..Geodetic::default()
    });
    let level = EARTH.up(north).cross(DVec3::Y).normalize();
    assert!(EARTH.track_gradient(level, north).abs() < 1e-12);
    let against_the_start = level.dot(EARTH.up(at)).abs();
    assert!((against_the_start / turned - 1.0).abs() < 1e-3);
}

#[test]
fn the_tightest_curve_is_that_seen_from_above() {
    // an arc of 500 m, 100 m long, climbing by 10 per mille
    let arc: Vec<DVec3> = (0..=20)
        .map(|index| {
            let angle = f64::from(index) * 5.0 / 500.0;
            DVec3::new(
                500.0 * (1.0 - angle.cos()),
                f64::from(index) * 0.05,
                500.0 * angle.sin(),
            )
        })
        .collect();
    let is = |body: &Body, points: &[DVec3], radius: f64, share: f64| {
        let found = body.tightest_plan_radius(points).unwrap();
        assert!((found / radius - 1.0).abs() < share, "{found} isn't {radius}");
    };
    is(&PLANE, &arc, 500.0, 1e-6);
    let straight = [DVec3::ZERO, DVec3::new(0.0, 0.1, 5.0), DVec3::new(0.0, 0.3, 10.0)];
    assert_eq!(PLANE.tightest_plan_radius(&straight), None);
    assert_eq!(PLANE.tightest_plan_radius(&[]), None);
    let at = DVec3::X * EARTH.semi_axes().0;
    let to_world = EARTH.local_frame(at).transpose();
    let placed = |points: &[DVec3]| -> Vec<DVec3> { points.iter().map(|p| at + to_world * *p).collect() };
    is(&EARTH, &placed(&arc), 500.0, 1e-6);
    // the other way the x and z of the world have the climb against the turn
    let eastward: Vec<DVec3> = arc.iter().map(|p| DVec3::new(-p.z, p.y, p.x)).collect();
    is(&EARTH, &placed(&eastward), 500.0, 1e-6);
    assert!(PLANE.tightest_plan_radius(&placed(&eastward)).unwrap() < 1.0);
    // straight ahead over a crest of 2 km: no curve from above
    let crest: Vec<DVec3> = (0..=20)
        .map(|index| {
            let along = f64::from(index) * 5.0 - 50.0;
            DVec3::new(0.0, -along * along / 4000.0, along + 50.0)
        })
        .collect();
    assert_eq!(EARTH.tightest_plan_radius(&placed(&crest)), None);
    assert_eq!(PLANE.tightest_plan_radius(&crest), None);
    is(&PLANE, &placed(&crest), 2000.0, 1e-3);
}

#[test]
fn a_quarter_turn_goes_about_the_vertical() {
    let (vector, place) = (DVec3::new(3.0, 0.5, -4.0), DVec3::new(100.0, 2.0, -50.0));
    assert_eq!(
        PLANE.quarter_turn(place, vector, false),
        DVec3::new(4.0, 0.5, 3.0)
    );
    assert_eq!(
        PLANE.quarter_turn(place, vector, true),
        DVec3::new(-4.0, 0.5, -3.0)
    );
    let at = DVec3::X * EARTH.semi_axes().0;
    let to_world = EARTH.local_frame(at).transpose();
    for back in [false, true] {
        let turned = EARTH.quarter_turn(at, to_world * vector, back);
        near(turned, to_world * PLANE.quarter_turn(at, vector, back), 1e-12);
    }
}

#[test]
fn the_local_axes_are_west_up_and_north() {
    assert_eq!(
        PLANE.local_frame(DVec3::new(1234.5, 6.0, -789.0)),
        DMat3::IDENTITY
    );
    let equator = EARTH.local_frame(DVec3::X * EARTH.semi_axes().0);
    near(equator * DVec3::NEG_Y, DVec3::X, 1e-12);
    near(equator * DVec3::X, DVec3::Y, 1e-12);
    near(equator * DVec3::Z, DVec3::Z, 1e-12);
    for (latitude, longitude, height) in [(0.9, 0.37, 120.0), (-0.4, -2.5, 0.0), (0.5 * PI, 0.0, 0.0)] {
        let at = EARTH.to_cartesian(Geodetic {
            latitude,
            longitude,
            height,
        });
        let frame = EARTH.local_frame(at);
        let rows = frame.transpose();
        assert!((frame.determinant() - 1.0).abs() < 1e-9);
        assert!(rows.x_axis.dot(rows.z_axis).abs() < 1e-12);
        near(rows.y_axis, EARTH.up(at), 1e-12);
        near(rows.x_axis.cross(rows.y_axis), rows.z_axis, 1e-9);
    }
}

#[test]
fn the_wind_turns_with_the_axes_and_stays_to_the_bit_on_the_plane() {
    let at = DVec3::new(1234.5, 6.0, -789.0);
    let vector = DVec3::new(-0.0, 3.25, -1e-300);
    assert_eq!(PLANE.to_local(at, vector).x.to_bits(), vector.x.to_bits());
    assert_eq!(PLANE.to_local(at, vector), vector);
    assert_eq!(PLANE.from_local(at, vector), vector);
    let point = at_degrees(52.0, 19.0, 100.0);
    near(EARTH.from_local(point, DVec3::Y), EARTH.up(point), 1e-12);
    assert!((EARTH.to_local(point, EARTH.up(point)).y - 1.0).abs() < 1e-12);
    let north = EARTH.from_local(point, DVec3::Z * 5.0);
    assert!(north.dot(EARTH.up(point)).abs() < 1e-12 && north.z > 0.0);
    near(EARTH.to_local(point, north), DVec3::Z * 5.0, 1e-12);
}

#[test]
fn up_and_level_on_the_plane_are_those_of_y_to_the_bit() {
    let point = DVec3::new(1234.5678, 0.125, -987.654321);
    for vector in [
        DVec3::new(0.3, -0.7, 0.61),
        DVec3::new(-0.0, 0.25, 1.0),
        DVec3::new(-3.5, 0.0123456789, -0.0),
    ] {
        let level = PLANE.level(point, vector);
        assert_eq!(level.x.to_bits(), vector.x.to_bits());
        assert_eq!(level.y.to_bits(), 0.0_f64.to_bits());
        assert_eq!(level.z.to_bits(), vector.z.to_bits());
        assert_eq!(PLANE.rise(point, vector), vector.y);
        assert_eq!(
            PLANE.level_left(point, vector),
            DVec3::new(vector.z, 0.0, -vector.x)
        );
    }
    assert_eq!(PLANE.lift(point, -0.375), DVec3::new(0.0, -0.375, 0.0));
    assert_eq!(PLANE.height(point), point.y);
}

#[test]
fn up_and_level_on_a_body_go_by_the_vertical_there() {
    let at = at_degrees(52.0, 19.0, 3.0);
    let up = EARTH.up(at);
    assert!(up.y < 0.5, "far from the y of the world");
    let rows = EARTH.local_frame(at).transpose();
    let (west, north) = (rows.x_axis, rows.z_axis);
    let slanted = 3.0 * west + 5.0 * up;
    near(EARTH.level(at, slanted), 3.0 * west, 1e-12);
    assert!((EARTH.rise(at, slanted) - 5.0).abs() < 1e-12);
    // to the left of the way north is the west
    near(EARTH.level_left(at, north), west, 1e-12);
    assert!((EARTH.height(at + EARTH.lift(at, 2.0)) - 5.0).abs() < 1e-7);
    // 200 m to the east along a level track, and along one climbing by 10 per mille
    let n = EARTH.a / (1.0 - EARTH.eccentricity_squared() * (52.0 * DEGREE).sin().powi(2)).sqrt();
    let step = 200.0 / (n * (52.0 * DEGREE).cos()) / DEGREE;
    let slope = |height| {
        let rise = EARTH.height(at_degrees(52.0, 19.0 + step, height)) - EARTH.height(at);
        (rise / 200.0 * 1000.0).round()
    };
    assert_eq!((slope(3.0), slope(5.0)), (0.0, 10.0));
}

proptest! {
    #[test]
    fn garbage_is_no_body_or_one_which_works(bytes in prop::collection::vec(any::<u8>(), 0..24)) {
        if let Some(body) = Body::from_bytes(&bytes) {
            prop_assert!(body.up(DVec3::new(1.0, 2.0, 3.0)).is_finite());
        }
    }
}
