// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_camera_views.cpp
//! The cases of the original for a plane; those for a planet have nothing to test here.

use super::*;

const NORTH: DVec3 = DVec3::NEG_Z;
const RIGHT: DVec3 = DVec3::X;
const UP: DVec3 = DVec3::Y;
const BACK: DVec3 = DVec3::Z;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.2e-5 * (1.0 + a.abs().max(b.abs()))
}

fn coach_at(position: DVec3, front: DVec3) -> VehiclePose {
    VehiclePose {
        position,
        front,
        length: 20.0,
        width: 3.0,
        height: 4.0,
    }
}

fn coach() -> VehiclePose {
    coach_at(DVec3::new(100.0, 50.0, 200.0), NORTH)
}

fn hold(mut orbit: Orbit, keys: DVec3, frames: u32, vehicle: &VehiclePose) -> Orbit {
    for _ in 0..frames {
        orbit = orbit.moved(keys, DVec2::ZERO, 0.1, vehicle);
    }
    orbit
}

#[test]
fn an_orbit_starts_outside_ahead_on_the_left_above_the_rails() {
    let coach = coach();
    let orbit = Orbit::start(&coach);
    let sight = orbit.sight(&coach);
    let centre = Orbit::centre(&coach);
    assert_eq!(sight.target, centre);
    assert!(close(sight.eye.distance(centre), orbit.radius));
    assert!(orbit.radius >= Orbit::least_radius(&coach));
    let offset = sight.eye - centre;
    assert!(offset.dot(coach.front) > 0.0);
    assert!(offset.x < 0.0, "on the left of a vehicle facing -z");
    assert!(sight.eye.y > coach.position.y + coach.height);
    assert!(sight.is_usable());
}

#[test]
fn the_radius_stays_between_the_body_and_its_limit() {
    let coach = coach();
    let near = hold(Orbit::start(&coach), -BACK, 600, &coach);
    assert!(close(near.radius, Orbit::least_radius(&coach)));
    assert!(near.radius > 0.5 * coach.length.hypot(coach.width));
    let far = hold(near, BACK, 600, &coach);
    assert!(close(far.radius, ORBIT_MAX_RADIUS));
    assert!(close(
        Orbit::default().clamped(&coach).radius,
        Orbit::start(&coach).radius
    ));
}

#[test]
fn an_orbit_keeps_above_the_rails() {
    let coach = coach();
    for radius in [12.0, 25.0, 100.0, 250.0] {
        let orbit = Orbit {
            radius,
            ..Orbit::start(&coach)
        };
        let low = hold(orbit, -UP, 300, &coach);
        assert!(low.sight(&coach).eye.y >= coach.position.y + RAIL_CLEARANCE - 1e-9);
        assert!(low.elevation >= ORBIT_MIN_ELEVATION - 1e-9);
    }
    let high = hold(Orbit::start(&coach), UP, 300, &coach);
    assert!(close(high.elevation, ORBIT_MAX_ELEVATION));
    let down = high.moved(DVec3::ZERO, DVec2::new(10.0, 0.0), 0.0, &coach);
    assert!(close(down.elevation, Orbit::lowest(&coach, down.radius)));
}

#[test]
fn the_left_key_goes_clockwise() {
    let coach = coach();
    let orbit = Orbit {
        radius: 30.0,
        ..Orbit::default()
    }
    .clamped(&coach);
    let moved = orbit.moved(-RIGHT, DVec2::ZERO, 0.5, &coach);
    assert!(moved.azimuth < orbit.azimuth);
    let sight = moved.sight(&coach);
    assert!((sight.eye - sight.target).x > 0.0);
    let mouse = orbit.moved(DVec3::ZERO, DVec2::new(0.0, -0.2), 0.0, &coach);
    assert!(close(mouse.azimuth, orbit.azimuth - 0.2));
    let mut round = orbit;
    for _ in 0..200 {
        round = round.moved(RIGHT, DVec2::ZERO, 0.1, &coach);
        assert!(round.azimuth.abs() <= PI + 1e-9);
    }
}

#[test]
fn an_orbit_turns_with_the_vehicle() {
    let north = coach_at(DVec3::new(0.0, 10.0, 0.0), NORTH);
    let east = coach_at(
        DVec3::new(500.0, 20.0, -300.0),
        DVec3::new(1.0, 0.05, 0.0).normalize(),
    );
    let orbit = Orbit::start(&north);
    let (before, after) = (orbit.sight(&north), orbit.sight(&east));
    let (a, b) = (before.eye - before.target, after.eye - after.target);
    assert!(close(b.y, a.y) && close(b.x, -a.z) && close(b.z, a.x));
    assert_eq!(after.target, Orbit::centre(&east));
}

#[test]
fn a_longer_vehicle_keeps_the_orbit_outside() {
    let long = VehiclePose {
        length: 40.0,
        ..coach()
    };
    let orbit = Orbit {
        radius: Orbit::least_radius(&coach()),
        ..Orbit::default()
    }
    .clamped(&long);
    assert!(close(orbit.radius, Orbit::least_radius(&long)) && orbit.radius > 20.0);
}

#[test]
fn from_above_the_way_of_driving_is_up() {
    let coach = coach();
    let view = TopDown::default().clamped(&coach, 100.0);
    assert!(view.height >= TopDown::least_height(&coach));
    let sight = view.sight(&coach, 1.0);
    assert!(close(sight.eye.x, coach.position.x) && close(sight.eye.z, coach.position.z));
    assert!(close(sight.eye.y, coach.position.y + view.height));
    assert!(close(sight.up.z, -1.0));
    assert!(close(view.sight(&coach, -1.0).up.z, 1.0));
    let east = coach_at(DVec3::ZERO, RIGHT);
    assert!(close(view.sight(&east, 1.0).up.x, 1.0));
}

#[test]
fn the_view_from_above_moves_within_its_limits() {
    let coach = coach();
    let limit = 60.0;
    let mut view = TopDown::default().clamped(&coach, limit);
    let height = view.height;
    let forward = view.moved(-BACK, 1.0, &coach, limit);
    assert!(forward.along > 0.0);
    assert!(forward.sight(&coach, -1.0).eye.z > coach.position.z);
    let right = view.moved(RIGHT, 1.0, &coach, limit);
    assert!(right.sight(&coach, 1.0).eye.x > coach.position.x);
    assert!(right.sight(&coach, -1.0).eye.x < coach.position.x);
    for _ in 0..600 {
        view = view.moved(DVec3::new(1.0, -1.0, -1.0), 0.1, &coach, limit);
    }
    assert!(close(view.along, limit) && close(view.across, TOPDOWN_MAX_ACROSS));
    assert!(close(view.height, TopDown::least_height(&coach)) && view.height < height);
    for _ in 0..600 {
        view = view.moved(UP, 0.1, &coach, limit);
    }
    assert!(close(view.height, TOPDOWN_MAX_HEIGHT));
}

#[test]
fn the_way_of_driving_seen_from_another_vehicle() {
    assert_eq!(driving_facing(NORTH, NORTH, 1), 1.0);
    assert_eq!(driving_facing(NORTH, NORTH, -1), -1.0);
    assert_eq!(driving_facing(NORTH, NORTH, 0), 1.0);
    assert_eq!(driving_facing(BACK, NORTH, 1), -1.0);
    assert_eq!(driving_facing(BACK, NORTH, -1), 1.0);
}

#[test]
fn steps_through_a_train_stop_at_its_ends() {
    for (index, count, step, expected) in [
        (2, 5, 1, 3),
        (2, 5, -1, 1),
        (0, 5, -1, 0),
        (4, 5, 1, 4),
        (1, 5, 10, 4),
        (3, 1, 1, 0),
        (3, 0, 1, 0),
        (7, 3, 0, 2),
    ] {
        assert_eq!(step_index(index, count, step), expected);
    }
}

#[test]
fn the_ends_of_a_train_by_the_way_it_goes() {
    let places = [0.0, 20.0, 40.0].map(|z| DVec3::new(0.0, 0.0, z));
    assert_eq!(train_ends(&places, NORTH), Some((0, 2)));
    assert_eq!(train_ends(&places, BACK), Some((2, 0)));
    assert_eq!(train_ends(&[], BACK), None);
}

#[test]
fn the_view_of_couplings_begins_where_something_comes_closer() {
    assert_eq!(first_coupling(None, None, 5), 0);
    assert_eq!(first_coupling(Some(30.0), None, 5), 0);
    assert_eq!(first_coupling(None, Some(30.0), 5), 5);
    assert_eq!(first_coupling(Some(50.0), Some(10.0), 5), 5);
    assert_eq!(first_coupling(Some(10.0), Some(50.0), 5), 0);
    assert_eq!(first_coupling(None, Some(COUPLER_WATCH_RANGE + 1.0), 5), 0);
}

#[test]
fn the_view_of_a_coupling_steps_back_for_a_vehicle_coming_closer() {
    let coupler = Coupler {
        position: DVec3::new(0.0, 10.0, -10.0),
        outward: NORTH,
        width: 3.0,
    };
    let view = CouplerView::default();
    let alone = view.sight(&coupler, None);
    assert!(close(alone.eye.x, -(1.5 + view.distance)));
    assert!(alone.eye.z > coupler.position.z);
    assert!(close(alone.eye.y, 10.0 + BUFFER_HEIGHT + view.height));
    assert!(alone.target.z < coupler.position.z);
    let at = |z: f64| view.sight(&coupler, Some(DVec3::new(0.0, 10.0, z)));
    let coming = at(-40.0);
    assert!(coming.eye.x < alone.eye.x);
    assert!(close(coming.target.z, -25.0) && close(coming.target.y, 10.0 + BUFFER_HEIGHT));
    assert!(close(at(-12.0).eye.x, alone.eye.x));
    assert!(close(at(-500.0).eye.x, -(1.5 + COUPLER_MAX_DISTANCE)));
}

#[test]
fn the_keys_of_the_view_of_a_coupling() {
    let mut view = CouplerView::default().moved(RIGHT, 0.1);
    assert_eq!(view.side, -1.0);
    view = view.moved(DVec3::ZERO, 0.1);
    assert_eq!(view.side, -1.0);
    view = view.moved(-RIGHT, 0.1);
    assert_eq!(view.side, 1.0);
    for _ in 0..600 {
        view = view.moved(UP + BACK, 0.1);
    }
    assert!(close(view.distance, COUPLER_MAX_DISTANCE) && close(view.height, COUPLER_MAX_HEIGHT));
    for _ in 0..600 {
        view = view.moved(-UP - BACK, 0.1);
    }
    assert!(close(view.distance, COUPLER_MIN_DISTANCE) && close(view.height, COUPLER_MIN_HEIGHT));
}

#[test]
fn along_an_arc_and_back_to_its_curvature() {
    let start = DVec3::new(0.0, 5.0, 0.0);
    let (straight, way) = along_arc(start, NORTH, 0.0, 100.0);
    assert!(close(straight.z, -100.0) && close(straight.y, 5.0) && close(way.z, -1.0));
    let radius = 500.0;
    let (point, way) = along_arc(start, NORTH, 1.0 / radius, 0.5 * PI * radius);
    assert!(close(point.x, -radius) && close(point.z, -radius));
    assert!(close(way.x, -1.0) && way.z.abs() < 1e-9);
    let angle: f64 = 25.0 / radius;
    let ahead = DVec3::new(-radius + radius * angle.cos(), 0.0, -radius * angle.sin());
    let ahead_way = DVec3::new(-angle.sin(), 0.0, -angle.cos());
    let curvature = line_curvature((ahead, ahead_way), (DVec3::ZERO, NORTH));
    assert!((curvature * radius - 1.0).abs() < 0.01);
    let mirrored = DVec3::new(-ahead_way.x, 0.0, ahead_way.z);
    assert!(line_curvature((ahead, mirrored), (DVec3::ZERO, NORTH)) < 0.0);
    assert_eq!(
        line_curvature((DVec3::ZERO, ahead_way), (DVec3::ZERO, NORTH)),
        0.0
    );
}

fn train() -> TrainMotion {
    TrainMotion {
        head: DVec3::ZERO,
        tail: DVec3::new(0.0, 0.0, 100.0),
        direction: NORTH,
        speed: 20.0,
        curvature: 0.0,
        width: 3.0,
    }
}

#[test]
fn who_stands_at_the_track_waits_for_the_train_and_moves_on() {
    let train = train();
    let nobody = Trackside::default();
    assert!(nobody.is_over(&train));
    let view = nobody.next(&train);
    assert!(close(view.spot.z, -20.0 * TRACKSIDE_LEAD_TIME));
    assert!(close(view.spot.x, 1.5 + TRACKSIDE_DISTANCE) && close(view.spot.y, TRACKSIDE_EYES));
    for step in 0..50 {
        let run = DVec3::new(0.0, 0.0, 10.0 * f64::from(step));
        let passing = TrainMotion {
            head: train.head - run,
            tail: train.tail - run,
            ..train
        };
        assert_eq!(
            view.is_over(&passing),
            view.spot.z - passing.tail.z > TRACKSIDE_PASSED
        );
    }
    let run = DVec3::new(0.0, 0.0, 500.0);
    let gone = TrainMotion {
        head: train.head - run,
        tail: train.tail - run,
        ..train
    };
    let next = view.next(&gone);
    assert_eq!(next.side, -view.side);
    assert!(close(next.spot.x, -(1.5 + TRACKSIDE_DISTANCE)) && next.spot.z < gone.head.z);
    assert!(!next.is_over(&gone));
}

#[test]
fn a_spot_in_a_curve_keeps_to_the_line() {
    let radius = 400.0;
    let curved = TrainMotion {
        speed: 40.0,
        curvature: 1.0 / radius,
        ..train()
    };
    let view = Trackside::default().next(&curved);
    let centre = DVec3::new(-radius, 0.0, 0.0);
    assert!(close(
        flat_distance(view.spot, centre),
        radius + 1.5 + TRACKSIDE_DISTANCE
    ));
    assert!(view.spot.z >= -radius - 1e-6);
    let standing = TrainMotion {
        speed: 0.0,
        ..train()
    };
    let near = Trackside::default().next(&standing);
    assert!(close(near.spot.z, -TRACKSIDE_MIN_LEAD) && !near.is_over(&standing));
    let away = TrainMotion {
        head: DVec3::new(0.0, 0.0, 2000.0),
        tail: DVec3::new(0.0, 0.0, 2100.0),
        ..standing
    };
    assert!(near.is_over(&away));
}

#[test]
fn the_views_which_stand_still() {
    let position = DVec3::new(100.0, 50.0, 200.0);
    let front = DVec3::new(0.3_f64.sin(), 0.02, -(0.3_f64.cos()));
    let left = DVec3::new(-(0.3_f64.cos()), 0.01, -(0.3_f64.sin()));
    let camera = DVec3::new(130.0, 70.0, 180.0);
    assert_eq!(
        drive_by(position, -front, left),
        position - front * 50.0 + DVec3::new(-10.0 * left.x, 1.6, -10.0 * left.z)
    );
    let place = beside(camera, position, left, 3.1);
    assert!(close(place.y, 51.6 + 0.01 * 3.1));
}
