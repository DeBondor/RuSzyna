// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_road_simple.cpp
//! A road vehicle going by the light model of `rsz_dynamics::road_motion` in the steps of the fleet, as the driver of the program
//! hands it what it asks for.

use rsz_dynamics::road_motion::{Demand, HEAVY_ACCELERATION};
use rsz_physics::{FrameTime, VehicleCommand as C};

use crate::train::{Train, assert_near, changed};

/// As near as `doctest::Approx` takes without a tolerance.
const APPROX: f64 = 1.2e-5;

fn speed_up(kmh: f64) -> Demand {
    Demand {
        speed: kmh / 3.6,
        acceleration: 2.0,
        power: true,
    }
}

/// The bus at a speed \[km/h\], going by the light model.
fn bus(speed: f64, demand: Demand, way: i32) -> Option<Train> {
    let mut train = Train::new();
    train.add(
        changed("road/man/nl293", &[])?,
        1,
        rsz_vehicle_def::fiz::Couplings::default(),
        speed,
    );
    assert!(train.command(0, C::SetRoadSimple { on: true }));
    assert!(train.state(0).road.simple);
    train.command(0, C::SetRoadDemand { demand, way });
    Some(train)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_bus_speeds_up_to_the_speed_its_driver_allows_and_no_further() {
    let Some(mut train) = bus(0.0, speed_up(40.0), 1) else {
        return;
    };
    let cylinder = train.cylinder(0);
    let power = train.state(0).traction.engine_power;
    let mut fastest: f64 = 0.0;
    for _ in 0..30 {
        train.run(1.0);
        fastest = fastest.max(train.speed(0));
    }
    assert!(fastest <= 40.0 * (1.0 + APPROX));
    assert_near(train.speed(0), 40.0, APPROX);
    let state = train.state(0);
    assert_near(state.body.speed, 40.0, APPROX);
    assert_near(state.body.smooth_acceleration, 0.0, APPROX);
    // without its engine and its brakes stepped
    assert_eq!(train.cylinder(0), cylinder);
    assert_eq!(state.traction.engine_power, power);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_bus_speeds_up_as_a_bus_can() {
    let Some(mut train) = bus(0.0, speed_up(50.0), 1) else {
        return;
    };
    train.run(1.0);
    let state = train.state(0);
    let limits = &state.road.limits;
    assert_near(state.body.smooth_acceleration, limits.acceleration, 0.05);
    assert_near(limits.acceleration, HEAVY_ACCELERATION, APPROX);
    assert_near(limits.speed, 90.0 / 3.6, APPROX);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_steps_of_a_frame_but_the_last_go_by_the_light_model_too() {
    let Some(mut train) = bus(0.0, speed_up(30.0), 1) else {
        return;
    };
    let before = train.state(0).body.distance;
    for _ in 0..200 {
        train.rig.step(FrameTime::of_steps(10));
    }
    assert_near(train.speed(0), 30.0, APPROX);
    // 30 km/h after 6.9 s at 1.2 m/s²
    let seconds = FrameTime::of_steps(10).total() * 200.0;
    let distance = (train.state(0).body.distance - before) * 1000.0;
    assert_near(distance, 8.33 * seconds - 8.33 * 8.33 / 2.4, 0.02);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn its_driver_brakes_it_to_a_stand_and_it_stays_standing() {
    let braking = Demand {
        speed: 40.0 / 3.6,
        acceleration: -3.0,
        power: false,
    };
    let Some(mut train) = bus(40.0, braking, 1) else {
        return;
    };
    let before = train.state(0).body.distance;
    train.run(10.0);
    assert_eq!(train.speed(0), 0.0);
    let distance = (train.state(0).body.distance - before) * 1000.0;
    assert_near(distance, 11.11 * 11.11 / 6.0, 0.02);
    train.run(5.0);
    assert_eq!(train.speed(0), 0.0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn it_goes_the_other_way_along_its_axis() {
    let Some(mut train) = bus(0.0, speed_up(30.0), -1) else {
        return;
    };
    train.run(20.0);
    assert_near(train.speed(0), -30.0, APPROX);
    assert_near(train.state(0).body.speed, 30.0, APPROX);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn back_to_its_forces_it_goes_on_from_the_speed_it_had() {
    let Some(mut train) = bus(0.0, speed_up(40.0), 1) else {
        return;
    };
    train.run(20.0);
    assert_near(train.speed(0), 40.0, APPROX);
    assert!(train.command(0, C::SetRoadSimple { on: false }));
    train.step();
    assert_near(train.speed(0), 40.0, 0.01);
    // its forces are its own again: with no power given, it slows down
    train.run(1.0);
    assert!(train.speed(0) < 40.0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn up_a_gentle_hill_a_bus_holds_its_speed_and_up_a_steep_one_it_slows_down() {
    let Some(mut train) = bus(40.0, speed_up(40.0), 1) else {
        return;
    };
    train.rig.shape.slope = -0.04;
    train.run(20.0);
    assert_near(train.speed(0), 40.0, APPROX);

    let Some(mut train) = bus(40.0, speed_up(40.0), 1) else {
        return;
    };
    train.rig.shape.slope = -0.12;
    train.run(60.0);
    // 12 W/kg hold 1.18 m/s² of the slope and the resistance at about 36 km/h
    let speed = train.speed(0);
    assert!((33.0..38.0).contains(&speed), "{speed}");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_other_way_along_its_axis_the_same_grade_is_down_the_hill() {
    let Some(mut train) = bus(0.0, speed_up(30.0), -1) else {
        return;
    };
    train.rig.shape.slope = -0.06;
    train.run(30.0);
    assert!(train.speed(0) < 0.0);
    let before = train.state(0).body.speed;
    let demand = Demand {
        speed: 60.0 / 3.6,
        acceleration: 0.0,
        power: false,
    };
    train.command(0, C::SetRoadDemand { demand, way: -1 });
    train.run(2.0);
    assert!(train.speed(0) < 0.0);
    assert!(train.state(0).body.speed > before);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn standing_on_a_slope_its_brakes_hold_it() {
    let Some(mut train) = bus(0.0, Demand::default(), 1) else {
        return;
    };
    train.rig.shape.slope = 0.08;
    train.run(10.0);
    assert_eq!(train.speed(0), 0.0);
}
