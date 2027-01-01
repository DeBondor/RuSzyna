// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_traction_cut.cpp
//! The traction of an induction drive cut off over a speed, its shunting mode and the driver of several of them: the Dragon 2 of
//! the installation with low thresholds, so that a run gets to them in a few seconds.

use rsz_physics::VehicleCommand as C;
use rsz_physics::traction::cut;
use rsz_physics::types::Scope;
use rsz_vehicle_def::fiz::Couplings;

use crate::common::{Change, attend, closed, dragon, main_switch, notch_up, ready, speed, state, to_zero};
use crate::driven::Driven;
use crate::train::{FULL_LEVER, HOOK_AND_BRAKE_HOSE, assert_near, changed};

/// The fall of the line in the tests \[m of height in a m\].
const DOWN: f64 = 0.03;

const SHUNTING: [Change<'static>; 2] = [
    ("Engine:", "ShuntVmax", "10"),
    ("Engine:", "ShuntForceRatio", "0.2"),
];
/// It can join the control cable.
const JOINS: Change<'static> = ("BuffCoupl.", "AllowedFlag", "255");

fn force(driven: &Driven) -> f64 {
    state(driven).traction.force
}

/// Runs until the speed is over or under one \[km/h\], two minutes at most.
#[track_caller]
fn run_to(driven: &mut Driven, wanted: f64, over: bool, slope: f64) {
    driven.train.rig.shape.slope = slope;
    for step in 0..1200 {
        if (speed(driven) > wanted) == over {
            return;
        }
        if step % 10 == 0 {
            attend(driven);
        }
        driven.train.run(0.1);
    }
    panic!("it doesn't get to {wanted} km/h: {}", speed(driven));
}

fn go_on(driven: &mut Driven, seconds: u32, slope: f64) {
    driven.train.rig.shape.slope = slope;
    driven.drive(seconds);
}

/// The most force of the next ten seconds: the drive takes a moment to follow the controller.
fn most_force(driven: &mut Driven, slope: f64) -> f64 {
    driven.train.rig.shape.slope = slope;
    let mut most = 0.0_f64;
    for step in 0..1000 {
        if step % 100 == 0 {
            attend(driven);
        }
        driven.train.step();
        most = most.max(force(driven));
    }
    most
}

fn starting_force(driven: &Driven) -> f64 {
    driven
        .train
        .vehicle(0)
        .definition()
        .fiz
        .induction
        .traction
        .starting_force
}

/// A Dragon ready to run on rails of the friction the original tests it on.
fn on_the_line(changes: &[Change<'_>]) -> Option<Driven> {
    let mut driven = dragon(changes)?;
    driven.train.rig.track.friction = 0.15;
    ready(&mut driven);
    Some(driven)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn it_gives_no_force_over_the_speed_and_gives_it_again_as_its_keys_say() {
    for at_zero in [false, true] {
        let keys = [
            ("Engine:", "TractionCutSpeed", "30"),
            ("Engine:", "TractionCutReset", "25"),
            ("Engine:", "TractionCutZero", if at_zero { "Yes" } else { "No" }),
        ];
        let Some(mut loco) = on_the_line(&keys) else {
            return;
        };
        notch_up(&mut loco);
        run_to(&mut loco, 28.0, true, 0.0);
        assert!(force(&loco) > 100_000.0);
        run_to(&mut loco, 30.5, true, 0.0);
        go_on(&mut loco, 3, DOWN);
        assert!(state(&loco).traction.cut_by_speed);
        assert!(force(&loco).abs() < 1000.0);
        // slowing down with the controller still at full
        run_to(&mut loco, 26.0, false, -DOWN);
        assert!(force(&loco).abs() < 1000.0);
        if at_zero {
            // under the speed of the return, but with power asked for all the time
            run_to(&mut loco, 24.0, false, -DOWN);
            go_on(&mut loco, 2, -DOWN);
            assert!(force(&loco).abs() < 1000.0);
            to_zero(&mut loco);
            go_on(&mut loco, 1, -DOWN);
            assert!(!state(&loco).traction.cut_by_speed);
            notch_up(&mut loco);
            assert!(most_force(&mut loco, -DOWN) > 100_000.0);
        } else {
            // it comes back by itself at 25 km/h, so the train doesn't slow down further
            assert!(most_force(&mut loco, -DOWN) > 100_000.0);
            assert!(speed(&loco) > 24.0);
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn thresholds_it_never_gets_to_change_nothing() {
    let travelled = |keys: &[Change<'_>]| {
        let mut loco = on_the_line(keys)?;
        notch_up(&mut loco);
        loco.drive(20);
        Some((speed(&loco), force(&loco)))
    };
    let keys = [
        ("Engine:", "TractionCutSpeed", "300"),
        ("Engine:", "ShuntVmax", "5"),
        ("Power:", "GensetPower", "370"),
        ("Power:", "GensetVmax", "5"),
    ];
    let (Some(plain), Some(fitted)) = (travelled(&[]), travelled(&keys)) else {
        return;
    };
    assert!(plain.0 > 20.0);
    assert_eq!(plain, fitted);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_shunting_mode_gives_its_share_of_the_force_up_to_its_speed() {
    let logarithmic = [&SHUNTING[..], &[("Engine:", "eimclf", "Yes")]].concat();
    for keys in [&SHUNTING[..], &logarithmic] {
        let Some(mut loco) = on_the_line(keys) else { return };
        loco.cab(C::CurrentSwitch { on: true });
        notch_up(&mut loco);
        // a fifth, in N
        let most = most_force(&mut loco, 0.0);
        assert_near(most, 200.0 * starting_force(&loco), 0.1);
        go_on(&mut loco, 60, 0.0);
        assert_near(speed(&loco), 10.0, 0.03);
        loco.cab(C::CurrentSwitch { on: false });
        run_to(&mut loco, 20.0, true, 0.0);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_switch_of_the_shunting_mode_goes_along_the_train() {
    let keys = [&SHUNTING[..], &[JOINS]].concat();
    let Some(mut pair) = dragon(&keys) else { return };
    let another = changed("pkp/e6act_v2/e6acta", &keys).expect("the same again");
    pair.train
        .add(another, 0, HOOK_AND_BRAKE_HOSE.with(Couplings::CONTROL), 0.0);
    let on = |pair: &Driven, car: usize| {
        let vehicle = pair.train.vehicle(car);
        (
            cut::shunt_drive_on(vehicle.definition(), &vehicle.state),
            cut::current_switch_on(vehicle.definition(), &vehicle.state),
        )
    };
    assert_eq!(on(&pair, 0), (false, false));
    assert!(pair.cab(C::CurrentSwitch { on: true }));
    pair.train.run(0.5);
    assert_eq!((on(&pair, 0), on(&pair, 1)), ((true, true), (true, true)));
    assert!(pair.cab(C::CurrentSwitch { on: false }));
    assert_eq!(on(&pair, 0), (false, false));
    // without its keys there is no such mode
    let Some(mut plain) = dragon(&[]) else { return };
    plain.cab(C::CurrentSwitch { on: true });
    assert!(!on(&plain, 0).0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_brake_and_the_open_line_breaker_do_not_hide_the_speed() {
    let keys = [
        ("Engine:", "TractionCutSpeed", "30"),
        ("Engine:", "TractionCutReset", "25"),
        ("Engine:", "TractionCutZero", "Yes"),
    ];
    // no power asked for only while braking
    let Some(mut loco) = on_the_line(&keys) else {
        return;
    };
    notch_up(&mut loco);
    run_to(&mut loco, 31.0, true, DOWN);
    assert!(state(&loco).traction.cut_by_speed);
    loco.cab(C::IncLocalBrakeLevel { speed: FULL_LEVER });
    loco.train.rig.shape.slope = 0.0;
    loco.train.run(1.0);
    to_zero(&mut loco);
    assert!(state(&loco).air.brakes.electrodynamic.on);
    run_to(&mut loco, 15.0, false, 0.0);
    loco.train.run(1.0);
    assert!(state(&loco).air.brakes.electrodynamic.on);
    assert!(!state(&loco).traction.cut_by_speed);
    // power again at once, before the electrodynamic brake has let go
    loco.release_brakes();
    notch_up(&mut loco);
    run_to(&mut loco, 29.0, true, 0.0);

    // the speed passed with the line breaker open
    let Some(mut loco) = on_the_line(&keys) else {
        return;
    };
    notch_up(&mut loco);
    run_to(&mut loco, 20.0, true, 0.0);
    main_switch(&mut loco, false);
    run_to(&mut loco, 31.0, true, DOWN);
    assert!(!closed(&loco));
    assert!(state(&loco).traction.cut_by_speed);
    // and under the speed of the return the open breaker doesn't stand for a controller at zero
    run_to(&mut loco, 24.0, false, -DOWN);
    assert!(state(&loco).traction.cut_by_speed);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_driver_looks_after_the_drives_of_every_engine_in_multiple() {
    let Some(mut train) = dragon(&[JOINS]) else { return };
    let second = changed(
        "pkp/e6act_v2/e6acta",
        &[
            JOINS,
            ("Engine:", "TractionCutSpeed", "20"),
            ("Engine:", "TractionCutReset", "15"),
            ("Engine:", "TractionCutZero", "Yes"),
            ("Engine:", "ShuntVmax", "10"),
        ],
    )
    .expect("the same again");
    train
        .train
        .add(second, 0, HOOK_AND_BRAKE_HOSE.with(Couplings::CONTROL), 0.0);
    let waits = |train: &mut Driven| train.train.turn(0, cut::drives_wait_for_zero);
    // the shunting mode a player left on, on the one which has it alone
    for car in 0..2 {
        let (on, scope) = (true, Scope::Local);
        train.train.command(car, C::MaxCurrentSwitch { on, scope });
    }
    assert!(!waits(&mut train));
    let switched = |train: &Driven, car: usize| train.train.state(car).traction.high_overload_threshold;
    assert!(switched(&train, 0) && !switched(&train, 1));

    // the traction cut off, and slow enough for it to come back
    let set = |train: &mut Driven, speed: f64, closed: bool| {
        let state = &mut train.train.vehicle_mut(1).state;
        state.traction.cut_by_speed = true;
        state.body.speed = speed;
        state.traction.main.line_breaker.closed = closed;
    };
    for (speed, closed, wanted) in [(18.0, true, false), (14.0, true, true), (14.0, false, false)] {
        set(&mut train, speed, closed);
        // one with its line breaker open doesn't take the zero, and doesn't hold the train
        assert_eq!(waits(&mut train), wanted, "{speed} km/h, closed: {closed}");
    }
}
