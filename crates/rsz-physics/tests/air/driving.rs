// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_controls.cpp, tests/unit/test_consist_braking.cpp, tests/unit/test_physics_lod.cpp
//! Trains driven from the cab: the emergency brakes, the releasers and the buttons, the electropneumatic brake and its blending
//! with the electrodynamic one.

use rsz_brakes::{BrakeDelays, HandlePosition};
use rsz_physics::VehicleCommand as C;
use rsz_physics::controllers::positions;

use crate::driven::Driven;
use crate::train::{FULL_COUPLING, Train, assert_near, real};

const FREIGHT: [&str; 3] = ["4e_v1/4e", "bdhpumn_v3/bdhpumn", "3wl_v2/3wl"];

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_alarm_chain_and_the_radio_stop_a_train() {
    let Some(mut driven) = Driven::ready(&FREIGHT, 0.0) else {
        return;
    };
    // it doesn't need its motors to get to its speed here
    driven.train.rig.push(15.0);
    driven.drive(5);
    driven.train.command(1, C::AlarmChainSwitch { on: true });
    driven.drive(40);
    assert!(driven.has_stopped());
    assert!(driven.train.pipe(0) < 0.5);
    assert!(driven.cylinder(2) > 1.0);
    driven.train.command(1, C::AlarmChainSwitch { on: false });
    driven.drive(10);
    // the valve stays cut off the empty pipe of such a locomotive until the releaser is held
    assert!(driven.train.pipe(0) < 0.5);
    driven.recharge();
    assert!(driven.train.pipe(0) > 4.5, "{}", driven.train.pipe(0));

    driven.train.rig.push(15.0);
    driven.drive(5);
    driven.cab(C::RadiostopSwitch { on: true });
    driven.drive(40);
    assert!(driven.has_stopped());
    assert!(driven.train.pipe(0) < 0.5);
    driven.cab(C::RadiostopSwitch { on: false });
    driven.drive(10);
    driven.recharge();
    assert!(driven.train.pipe(0) > 4.5, "{}", driven.train.pipe(0));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_releaser_of_the_cab_works_along_the_train_and_a_wagons_on_the_wagon() {
    let Some(mut driven) = Driven::ready(&FREIGHT, 0.0) else {
        return;
    };
    driven.brake(HandlePosition::FullService, 20);
    assert!(driven.cylinder(0) > 1.0);
    assert!(driven.cylinder(2) > 1.0);
    driven.train.handle_to(0, HandlePosition::CutOff);
    let (coach, wagon) = (driven.cylinder(1), driven.cylinder(2));
    driven.cab(C::BrakeReleaser { on: true });
    driven.drive(10);
    driven.cab(C::BrakeReleaser { on: false });
    assert!(driven.cylinder(0) < 0.5);
    assert!(driven.cylinder(1) < coach - 1.0);
    assert!(driven.cylinder(2) < wagon - 0.5);
    // the pipe stays where the application left it
    assert!(driven.train.pipe(0) < 4.0);
    let wagon = driven.cylinder(2);
    driven.train.command(2, C::BrakeReleaser { on: true });
    driven.drive(10);
    driven.train.command(2, C::BrakeReleaser { on: false });
    assert!(driven.cylinder(2) < wagon - 0.5);
    for button in 0..3 {
        driven.cab(C::UniversalBrakeButton { button, on: true });
        driven.drive(5);
        driven.cab(C::UniversalBrakeButton { button, on: false });
        driven.drive(5);
    }
    driven.brake(HandlePosition::Running, 60);
    assert!(driven.train.pipe(0) > 4.8);
    assert!(driven.is_released());
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_electropneumatic_brake_works_every_car_by_wire() {
    use HandlePosition as P;
    let trains: [&[&str]; 2] = [
        &[
            "ed72_v1/5bs-ra",
            "ed72_v1/6bs-sa",
            "ed72_v1/6bs-sb",
            "ed72_v1/5bs-rb",
        ],
        &["ew58_v1/ew58-sa", "ew58_v1/ew58-d", "ew58_v1/ew58-sb"],
    ];
    for paths in trains {
        let Some(mut driven) = Driven::ready(paths, 0.0) else {
            return;
        };
        driven.cab(C::SwitchEpBrake { on: true });
        driven.drive(5);
        driven.brake(P::EpBrake, 15);
        driven.brake(P::EpHold, 15);
        driven.brake(P::EpRelease, 15);
        assert!(driven.is_released(), "{}", paths[0]);
        driven.brake(P::EpBrake, 15);
        assert!(driven.train.pipe(0) > 4.8, "{}", paths[0]);
        assert!(driven.cylinder(0) > 1.0, "{}", paths[0]);
        assert!(driven.cylinder(paths.len() - 1) > 1.0, "{}", paths[0]);
        // the EW58 releases in the running position; the ED72 holds the application there, with this brake switched off too
        driven.brake(P::Running, 15);
        let holds = paths.len() == 4;
        assert_eq!(driven.is_released(), !holds, "{}", paths[0]);
        driven.cab(C::SwitchEpBrake { on: false });
        driven.drive(30);
        assert_eq!(driven.is_released(), !holds, "{}", paths[0]);
    }
}

/// An Elf of three cars ready to run, standing with its brakes released.
fn elf() -> Option<Driven> {
    let mut driven = Driven::new(&["elf_v1/21we-a", "elf_v1/21we-b", "elf_v1/21we-c"], 0.0)?;
    driven.start_up();
    driven.forward();
    driven.release_brakes();
    Some(driven)
}

fn set_controller(driven: &mut Driven, position: i32) {
    driven.train.vehicle_mut(0).state.controllers.main = position;
}

/// The figures of the blending: the mass \[t\], the deceleration \[m/s2\], the demand \[kN\], the vehicles which take no more.
fn figures(driven: &Driven) -> [f64; 4] {
    let figures = driven.train.brakes(0).consist_blending.figures();
    [
        figures.mass,
        figures.max_deceleration,
        figures.demand,
        f64::from(figures.saturated),
    ]
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_full_braking_position_asks_for_the_most_deceleration_of_the_whole_train() {
    let Some(mut driven) = elf() else { return };
    set_controller(&mut driven, 0);
    driven.train.run(2.0);
    let [mass, most, demand, _] = figures(&driven);
    let highest = driven
        .train
        .vehicle(0)
        .definition()
        .fiz
        .brakes
        .blending
        .max_deceleration;
    assert!(most > 0.0 && most <= highest);
    let tonnes: f64 = (0..3)
        .map(|index| driven.train.state(index).body.mass.total * 0.001)
        .sum();
    assert_near(mass, tonnes, 1e-5);
    assert_near(demand, most * tonnes, 1e-5);
    let shunting = driven.train.state(0).controllers.shunt_mode;
    for index in 0..3 {
        let position = driven.train.brakes(index).levers.independent_eim;
        assert!(position > 0.0 && position <= 1.0, "{index}: {position}");
        assert_eq!(driven.train.state(index).controllers.shunt_mode, shunting);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn nothing_is_asked_for_with_the_controller_at_neutral_on_the_move() {
    let Some(mut driven) = elf() else { return };
    let neutral = positions::no_power(driven.train.vehicle(0).definition());
    set_controller(&mut driven, neutral);
    driven.train.run(10.0);
    assert_near(driven.train.state(0).controllers.integrated.demand, 0.0, 1e-5);
    driven.train.rig.push(10.0);
    // the blending of a frame goes by the speeds of its start
    driven.train.run(0.02);
    assert_near(figures(&driven)[2], 0.0, 1e-5);
    for index in 0..3 {
        assert_near(driven.train.brakes(index).levers.independent_eim, 0.0, 1e-5);
    }
}

/// Where the electropneumatic brakes of the cars stand at full braking at a standstill, with the most each takes \[m/s2\], and
/// how many are over that.
fn limited(most: [f64; 3]) -> Option<([f64; 3], f64)> {
    let mut train = Driven::new(&[], 0.0)?;
    for (index, letter) in ["a", "b", "c"].into_iter().enumerate() {
        let definition = real(&format!("elf_v1/21we-{letter}"))?;
        let mut fiz = definition.fiz.clone();
        fiz.induction.braking.max_ep_deceleration = most[index];
        let definition = rsz_physics::VehicleDefinition::new(format!("21we-{letter}"), fiz).unwrap();
        train
            .train
            .add(definition, i32::from(index == 0), FULL_COUPLING, 0.0);
    }
    let mut driven = Driven {
        lead: 0,
        engine: (0..3)
            .find(|&index| train.train.vehicle(index).definition().power() > 1.0)
            .unwrap(),
        pantographs: (0..3)
            .find(|&index| train.train.vehicle(index).definition().has_collectors())
            .unwrap(),
        train: train.train,
    };
    driven.start_up();
    driven.forward();
    driven.release_brakes();
    set_controller(&mut driven, 0);
    driven.train.run(2.0);
    let position = |index: usize| driven.train.brakes(index).levers.independent_eim;
    Some(([0, 1, 2].map(position), figures(&driven)[3]))
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_force_over_what_a_car_takes_goes_to_the_others() {
    let cases = [
        ([10.0, 10.0, 10.0], [0.716803, 0.716803, 0.716803], 0.0),
        ([10.0, 0.2, 10.0], [1.266691, 0.166916, 1.266691], 1.0),
        ([1.5, 0.2, 1.5], [1.07776, 0.166916, 1.07776], 3.0),
        ([0.2, 0.2, 0.2], [0.184425, 0.166916, 0.184425], 3.0),
    ];
    for (most, wanted, over) in cases {
        let Some(limited) = limited(most) else { return };
        println!("{most:?}: {limited:?}");
        assert_eq!(limited.1, over, "{most:?}");
        for (ours, wanted) in limited.0.iter().zip(wanted) {
            assert_near(*ours, wanted, 1e-5);
        }
    }
}

/// A locomotive with a driver and five empty wagons with the slowest brakes, standing charged.
fn charged_freight_train() -> Option<Train> {
    let mut train = Train::new();
    train.add(real("st44_v2/m62-1151")?, 1, FULL_COUPLING, 0.0);
    for _ in 0..5 {
        let index = train.add(real("3wl_v2/3wl")?, 0, FULL_COUPLING, 0.0);
        train.delay(index, BrakeDelays::G);
    }
    train.hold_reservoir(0, 8.0);
    train.hold_pipe(0, 5.0);
    train.run(120.0);
    train.let_pipe_go(0);
    train.handle_to(0, HandlePosition::Running);
    train.run(30.0);
    Some(train)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_train_settled_at_once_has_its_brakes_as_after_a_minute_and_a_half() {
    let (Some(mut train), Some(mut forces)) = (charged_freight_train(), charged_freight_train()) else {
        return;
    };
    for index in 0..6 {
        assert!(train.cylinder(index) < 0.1);
    }
    forces.handle_to(0, HandlePosition::FullService);
    forces.run(90.0);
    train.handle_to(0, HandlePosition::FullService);
    let first = train.ids[0];
    assert!(train.rig.fleet.settle_consist_brakes(first));
    for index in 0..6 {
        assert!(forces.cylinder(index) > 1.0);
        assert_near(train.cylinder(index), forces.cylinder(index), 0.05);
        assert_near(train.pipe(index), forces.pipe(index), 0.03);
    }
}
