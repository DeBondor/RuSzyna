// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_collisions.cpp
//! Vehicles pressed off the rails by those behind them, or not: the climbing of a wheel takes a way to roll.

use std::sync::Arc;

use rsz_core::End;
use rsz_dynamics::collision::{PushedEnd, PushedVehicle, pushed_ratio};
use rsz_dynamics::derailment::CLIMBING_LIMIT;
use rsz_physics::types::DerailReason;
use rsz_physics::{Settings, VehicleDefinition};
use rsz_vehicle_def::fiz::Couplings;

use crate::common::{
    APART, crush, drive, full_power, get_going, is_derailed, load, on_the_line, start_diesel,
};
use crate::train::{FULL_COUPLING, Train, real};

/// Y / Q of the leading wheel of a vehicle at the end pressed in by its coupling, as the check of the push takes it.
fn ratio(train: &Train, index: usize, end: End, other_length: f64, radius: f64) -> f64 {
    let (definition, state) = (train.vehicle(index).definition(), train.state(index));
    let wheels = &definition.fiz.wheels;
    let coupler = &state.couplers[end];
    let pushed = PushedVehicle {
        mass: state.body.mass.total - definition.fiz.body.rotating_mass,
        axles: u32::try_from(wheels.axles).unwrap(),
        length: definition.length(),
        pivots: wheels.bogie_distance,
        axle_base: if wheels.bogie_axle_distance > 0.0 {
            wheels.bogie_axle_distance
        } else {
            wheels.bogie_distance
        },
    };
    let end = PushedEnd {
        force: (-end.sign() * coupler.force).max(0.0),
        other_length,
        crush: coupler.crush,
    };
    pushed_ratio(&pushed, &end, radius)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_peak_of_the_springs_does_not_push_an_empty_wagon_off() {
    let (Some(empty), Some(locomotive)) = (real("3wl_v2/3wl"), real("4e_v1/4e")) else {
        return;
    };
    let mut train = on_the_line(Settings::default());
    train.rig.shape.radius = 150.0;
    let length = locomotive.length();
    train.add(empty, 0, APART, 0.0);
    train.add_apart(locomotive, 0, APART, 9.0, 0.5);
    let mut over = 0;
    for _ in 0..500 {
        train.step();
        over += i32::from(ratio(&train, 0, End::Rear, length, 150.0) >= CLIMBING_LIMIT);
    }
    println!(
        "{over} steps past the limit, the wagon at {:.1} km/h",
        train.speed(0)
    );
    // past the climbing limit for some 0.06 s, while the wagon rolls a few centimetres
    assert!(over >= 5);
    assert!(!is_derailed(&train, 0) && !is_derailed(&train, 1));
}

/// Adds a coal wagon with its full load.
fn add_loaded(train: &mut Train, couplings: Couplings, speed: f64) -> usize {
    let index = train.add(real("430w_v2/430w").unwrap(), 0, couplings, speed);
    load(train, index, "coal", 59.5);
    index
}

/// Four loaded coal wagons, and another one behind them, braked in emergency once their brakes are charged.
fn braked_rake(train: &mut Train, last: Option<Arc<VehicleDefinition>>) {
    for _ in 0..4 {
        add_loaded(train, FULL_COUPLING, 0.0);
    }
    if let Some(last) = last {
        train.add(last, 0, FULL_COUPLING, 0.0);
    }
    for (pressure, seconds) in [(5.0, 90.0), (0.0, 30.0)] {
        for index in 0..train.ids.len() {
            train.hold_pipe(index, pressure);
        }
        train.run(seconds);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_train_propelling_an_empty_wagon_into_a_braked_one_pushes_it_off() {
    let Some(empty) = real("3wl_v2/3wl") else { return };
    let mut train = on_the_line(Settings::default());
    train.rig.shape.radius = 150.0;
    braked_rake(&mut train, None);
    let light = train.add_apart(empty, 0, APART, 15.0, 1.0);
    train.add(real("4e_v1/4e").unwrap(), 0, FULL_COUPLING, 15.0);
    for _ in 0..6 {
        add_loaded(&mut train, FULL_COUPLING, 15.0);
    }
    train.run(10.0);
    assert_eq!(
        train.state(light).derailment.collision,
        DerailReason::CollisionPushedOff
    );
}

/// The function is called every second in which a diesel locomotive takes its full power and keeps it for a minute, driven into
/// what stands before it.
fn push(train: &mut Train, locomotive: usize, mut every_second: impl FnMut(&Train)) {
    full_power(train, locomotive, &mut every_second);
    for _ in 0..60 {
        drive(train, locomotive, 1);
        every_second(train);
    }
}

/// What the front of a vehicle is pressed with \[N\].
fn pressing(train: &Train, index: usize) -> f64 {
    (-train.state(index).couplers[End::Front].force).max(0.0)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_locomotive_at_its_starting_effort_does_not_push_an_empty_wagon_off_at_a_stand() {
    // the push is over the climbing limit of the empty wagon, but nothing rolls
    let (Some(empty), Some(locomotive)) = (real("3wl_v2/3wl"), real("st44_v2/m62-1151")) else {
        return;
    };
    let mut train = on_the_line(Settings::default());
    train.rig.shape.radius = 120.0;
    let length = locomotive.length();
    braked_rake(&mut train, Some(empty));
    let light = 4;
    let locomotive = train.add(locomotive, 1, APART, 0.0);
    start_diesel(&mut train, locomotive);
    get_going(&mut train, locomotive);
    let from = train.state(light).body.distance;
    let (mut pushed, mut worst) = (0.0_f64, 0.0_f64);
    push(&mut train, locomotive, |train| {
        pushed = pushed.max(pressing(train, locomotive));
        worst = worst.max(ratio(train, light, End::Rear, length, 120.0));
    });
    let rolled = (train.state(light).body.distance - from) * 1000.0;
    println!(
        "pushed with {:.0} kN, Y/Q {worst:.2}, rolled {rolled:.3} m",
        pushed / 1000.0
    );
    assert!(worst >= CLIMBING_LIMIT);
    assert!(rolled < 0.5);
    assert!(!is_derailed(&train, light));
    assert_eq!(train.state(light).derailment.collision, DerailReason::None);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_locomotive_pushing_a_braked_train_at_full_power_does_not_crush() {
    // the diesel-electric keeps its full power at a stand
    let Some(locomotive) = real("su45_v2/301d") else {
        return;
    };
    let mut train = on_the_line(Settings::default());
    train.rig.voltage = 3000.0;
    braked_rake(&mut train, None);
    let locomotive = train.add(locomotive, 1, APART, 0.0);
    start_diesel(&mut train, locomotive);
    get_going(&mut train, locomotive);
    let (mut pushed, mut seconds) = (0.0_f64, 0);
    push(&mut train, locomotive, |train| {
        let force = pressing(train, locomotive);
        pushed = pushed.max(force);
        seconds += i32::from(force >= 100e3);
    });
    println!(
        "pushed with {:.0} kN, {seconds} s at 100 kN or more",
        pushed / 1000.0
    );
    assert!(pushed > 200e3);
    assert!(seconds >= 55);
    for index in 0..train.ids.len() {
        assert_eq!(End::BOTH.map(|end| crush(&train, index, end)), [0.0; 2]);
        assert!(!is_derailed(&train, index));
    }
}
