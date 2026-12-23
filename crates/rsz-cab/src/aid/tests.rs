// SPDX-License-Identifier: MPL-2.0

use rsz_input::Command as C;
use rsz_vehicle_def::cab::ControlType;

use super::*;
use crate::bench::{Bench, add, remove};
use crate::cab::CabInput;

/// Of a vehicle at rest in a cab with its own lever for the independent brake.
fn rest() -> AidInput {
    AidInput {
        has_demand: false,
        has_joint_controller: false,
        has_split_brake: false,
        has_integrated_brake: false,
        demand: 0.0,
        dynamic_brake: 0.0,
        dynamic_brake_positions: 0,
        main: 0,
        second: 0,
        train_brake: 0.0,
        independent_brake: 0.0,
        has_independent_lever: true,
        has_joint_lever: false,
    }
}

#[test]
fn a_split_brake_shows_as_steps_under_zero() {
    let vectron = AidInput {
        has_demand: true,
        has_split_brake: true,
        dynamic_brake_positions: 15,
        has_joint_lever: true,
        main: 3,
        ..rest()
    };
    let idle = vectron.compute();
    assert_eq!((idle.throttle[0], idle.dynamic_brake), (3, None));
    let braking = AidInput {
        dynamic_brake: 0.4,
        demand: -0.4,
        ..vectron
    };
    let shown = braking.compute();
    assert_eq!((shown.throttle[0], shown.dynamic_brake), (-6, Some(40)));
    assert_eq!(shown.independent_brake, Some(0.0));
    // the lower half of the joint controller is that lever, so it is no control of the independent brake
    let without = AidInput {
        has_independent_lever: false,
        ..braking
    };
    assert_eq!(without.compute().independent_brake, None);
}

#[test]
fn a_joint_controller_shows_the_demand() {
    let traxx = AidInput {
        has_demand: true,
        has_joint_controller: true,
        main: 4,
        second: 9,
        ..rest()
    };
    let driving = AidInput { demand: 0.6, ..traxx }.compute();
    assert_eq!((driving.throttle, driving.dynamic_brake), ([60, 4], None));
    let braking = AidInput {
        demand: -0.254,
        main: 0,
        ..traxx
    }
    .compute();
    assert_eq!((braking.throttle, braking.dynamic_brake), ([0, 0], Some(25)));
}

#[test]
fn a_brake_nobody_can_reach_is_left_out_until_it_is_applied() {
    let elf = AidInput {
        has_independent_lever: false,
        ..rest()
    };
    assert_eq!(elf.compute().independent_brake, None);
    let applied = AidInput {
        independent_brake: 0.3,
        ..elf
    }
    .compute();
    assert!((applied.independent_brake.unwrap() - 3.0).abs() < 1e-9);
    // the lower half of a joint controller is a control of it
    let shunter = AidInput {
        has_joint_lever: true,
        ..elf
    };
    assert_eq!(shunter.compute().independent_brake, Some(0.0));
}

#[test]
fn an_integrated_brake_shows_the_demand_once() {
    let input = AidInput {
        has_demand: true,
        has_joint_controller: true,
        has_integrated_brake: true,
        demand: -0.35,
        train_brake: 2.0,
        ..rest()
    };
    let shown = input.compute();
    assert!((shown.brake - 35.0).abs() < 1e-9);
    assert_eq!((shown.dynamic_brake, shown.throttle[0]), (None, 0));
}

#[test]
fn the_panel_reads_the_vehicle() {
    let mut bench = Bench::new();
    bench.click(C::BatteryEnable);
    bench.run(0.2);
    bench.click(C::ReverserIncrease);
    bench.send(CabInput::with(C::MasterControllerSet, 5.0));
    bench.send(CabInput::with(C::IndependentBrakeSet, 0.2));
    let aid = bench.cab.driving_aid(&bench.rig.fleet).unwrap();
    assert_eq!((aid.throttle, aid.dynamic_brake), ([5, 0], None));
    assert!((aid.independent_brake.unwrap() - 2.0).abs() < 1e-6);
    let bench = Bench::changed(|_, mmd| remove(mmd, Control::LocalBrake));
    assert_eq!(
        bench.cab.driving_aid(&bench.rig.fleet).unwrap().independent_brake,
        None
    );
    let bench = Bench::changed(|_, mmd| {
        remove(mmd, Control::LocalBrake);
        add(mmd, Control::JointCtrl, Some(ControlType::Toggle));
    });
    assert_eq!(
        bench.cab.driving_aid(&bench.rig.fleet).unwrap().independent_brake,
        Some(0.0)
    );
}
