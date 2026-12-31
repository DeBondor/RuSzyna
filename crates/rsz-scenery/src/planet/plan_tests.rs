// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_world_geometry.cpp, tests/unit/test_planet_track_vehicles.cpp, tests/unit/test_planet_placement_wires.cpp, tests/unit/test_planet_roads.cpp
use std::f64::consts::PI;

use super::*;
use crate::planet::{Geodetic, SceneryPlacement};

const BODY: Body = Body::FICTIONAL;

fn near(a: DVec3, b: DVec3, most: f64) {
    assert!((a - b).length() < most, "{a} isn't {b}");
}

fn anchor() -> DVec3 {
    BODY.to_cartesian(Geodetic {
        latitude: 52.0 * PI / 180.0,
        longitude: 19.0 * PI / 180.0,
        height: 0.0,
    })
}

#[test]
fn a_view_shows_the_world_in_the_axes_at_its_origin() {
    assert_eq!(View::new(&Body::PLANE, DVec3::new(100.0, 2.0, 300.0)), None);
    let origin = BODY.to_cartesian(Geodetic {
        latitude: 0.001,
        longitude: 0.002,
        height: 10.0,
    });
    let view = View::new(&BODY, origin).unwrap();
    near(view.point(origin), origin, 1e-9);
    near(view.vector(BODY.up(origin)), DVec3::Y, 1e-12);
    let north = BODY.from_local(origin, DVec3::Z);
    let point = origin + 50.0 * BODY.up(origin) + 20.0 * north;
    near(view.point(point) - origin, DVec3::new(0.0, 50.0, 20.0), 1e-6);
    near(view.world_point(view.point(point)), point, 1e-6);
    let vector = DVec3::new(0.3, -0.4, 0.5);
    near(view.world_vector(view.vector(vector)), vector, 1e-12);
    // what was made in it, counted from its origin, goes back the same way
    let mut made = [Vertex {
        position: [0.0, 50.0, 20.0],
        normal: [0.0, 1.0, 0.0],
        uv: [0.5; 2],
    }];
    view.turn_to_world(&mut made);
    near(origin + Vec3::from(made[0].position).as_dvec3(), point, 1e-4);
    near(Vec3::from(made[0].normal).as_dvec3(), BODY.up(origin), 1e-6);
}

#[test]
fn the_plan_of_the_plane_is_the_world() {
    let plan = Plan::new(Body::PLANE, DVec3::new(5.0, 6.0, 7.0));
    let point = DVec3::new(1.5, -2.5, 3.5);
    for same in [
        plan.point(point),
        plan.vector(point),
        plan.world_point(point),
        plan.world_vector(point),
        plan.on_body(point),
    ] {
        assert_eq!(same, point);
    }
    let dot = plan.dot(DVec3::new(1.0, 2.0, 3.0), DVec3::new(4.0, 5.0, 6.0));
    assert_eq!(dot, 22.0);
    assert_eq!(plan.axes(point), DMat3::IDENTITY);
    assert_eq!(
        plan.level(point, DVec2::new(0.6, -0.8)),
        DVec3::new(0.6, 0.0, -0.8)
    );
}

#[test]
fn the_plan_on_a_body_is_the_plane_at_its_anchor() {
    let origin = anchor();
    let plan = Plan::new(BODY, origin);
    let eastward = BODY.from_local(origin, DVec3::NEG_X);
    let east = origin + 30.0 * eastward;
    let seen = plan.point(east);
    assert!((seen.x + 30.0).abs() < 1e-6);
    near(plan.world_point(seen), east, 1e-6);
    let up = BODY.up(origin);
    near(plan.vector(up), DVec3::Y, 1e-12);
    near(plan.world_vector(DVec3::Y), up, 1e-12);
    near(plan.world_vector(plan.vector(east)), east, 1e-6);
    // the vertical doesn't count, and the east isn't lost, as in the x and z of the world
    assert!(plan.dot(up, up).abs() < 1e-12);
    assert!((plan.dot(eastward, 2.0 * eastward + 3.0 * up) - 2.0).abs() < 1e-12);
    // a place picked 2 km away
    let picked = plan.on_body(DVec3::new(-2000.0, 12.0, 500.0));
    assert!((BODY.height(picked) - 12.0).abs() < 1e-5);
    let back = plan.point(picked);
    assert!((back.x + 2000.0).hypot(back.z - 500.0) < 0.01);
}

#[test]
fn a_turn_is_a_turn_in_the_plan_and_a_slope_is_none() {
    let plan = Plan::new(BODY, anchor());
    let heading = |front: DVec3| {
        let front = plan.vector(front);
        (-front.x).atan2(front.z)
    };
    let world = |local| plan.world_vector(local);
    let east = world(DVec3::NEG_X);
    let turned = world(DVec3::new(-0.01_f64.cos(), 0.0, 0.01_f64.sin()));
    let climbing = world(DVec3::new(-1.0, 0.01, 0.0)).normalize();
    assert!((heading(east).abs() - PI / 2.0).abs() < 1e-9);
    assert!(((heading(turned) - heading(east)).abs() - 0.01).abs() < 1e-8);
    assert!((heading(climbing) - heading(east)).abs() < 1e-9);
}

#[test]
fn a_model_put_there_later_stands_upright() {
    let placement = SceneryPlacement::new(BODY, None);
    let plan = placement.plan();
    let local = DVec3::new(2000.0, 0.0, -1500.0);
    let place = placement.place(local);
    let axes = plan.axes(place);
    near(axes.y_axis, BODY.up(place), 1e-12);
    assert!(axes.x_axis.dot(axes.z_axis).abs() < 1e-12);
    near(axes.x_axis.cross(axes.y_axis), axes.z_axis, 1e-12);
    // the north of the scenery, but for the turn of the vertical on the way
    let north = placement.frame(local).z_axis;
    assert!(axes.z_axis.dot(north) > (0.05 * PI / 180.0).cos());
    // and the scenery in its own plan is where its files have it
    near(plan.point(place), local, 1.0);
}

#[test]
fn a_direction_of_the_map_lies_level_at_the_place() {
    let plan = Plan::new(BODY, anchor());
    let at = plan.on_body(DVec3::new(120.0, 3.0, -250.0));
    let level = plan.level(at, DVec2::new(0.0, 2.0));
    assert!(level.dot(BODY.up(at)).abs() < 1e-12);
    assert!((level.length() - 2.0).abs() < 1e-12);
    near(level, 2.0 * BODY.from_local(at, DVec3::Z), 1e-3);
}
