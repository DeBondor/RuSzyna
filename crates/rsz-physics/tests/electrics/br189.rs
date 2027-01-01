// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_br189.cpp
//! The BR 189 (ES64F4) the newer original proposes (`docs/br189_v1/es64f4.fiz`) against the curves of its instructions: S1,
//! 4)E44010-B0552-U990 2.0, and S2, A6Z00035888841 B. It has all the keys of an induction drive at once: four supply systems,
//! the limit of the line current, the resistors and their fans, the levels of the electrodynamic brake, its weight.

use rsz_brakes::{BrakeDelays, HandlePosition};
use rsz_physics::VehicleCommand as C;
use rsz_physics::body::resistance::friction_force;
use rsz_physics::traction::{self, gauges::show_current};

use crate::common::{attend, closed, dragon, hold, hold_alone, notch_up, ready, state, unblended};
use crate::driven::Driven;
use crate::support::proposed;
use crate::train::{FULL_LEVER, assert_near};

/// The speed \[km/h\] and the force \[kN\] read off a diagram.
type Point = (f64, f64);

/// The locomotive ready to run under a wire of a voltage \[V\].
fn br189(voltage: f64) -> Option<Driven> {
    let mut driven = Driven::alone(proposed("br189_v1/es64f4")?);
    driven.train.rig.track.friction = 0.4;
    driven.train.rig.voltage = voltage;
    ready(&mut driven);
    Some(driven)
}

/// At the wheels \[kN\].
fn force(driven: &Driven) -> f64 {
    state(driven).traction.force / 1000.0
}

fn set_limit(driven: &mut Driven, current: f64) {
    driven
        .train
        .turn(0, |turn| traction::set_line_current_limit(turn, current));
}

/// Its force under a wire \[V\] with a limit of the current from the line \[A\], 0 for none.
fn check_traction(voltage: f64, curve: &[Point], tolerance: f64, limit: f64) {
    let Some(mut driven) = br189(voltage) else { return };
    set_limit(&mut driven, limit);
    notch_up(&mut driven);
    for &(speed, wanted) in curve {
        hold(&mut driven, speed, 1200);
        assert!(closed(&driven), "{voltage} V, {speed} km/h");
        println!("{voltage} V, {limit} A, {speed} km/h: {} kN", force(&driven));
        assert_near(force(&driven), wanted, tolerance);
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_traction_under_each_of_its_wires() {
    // S1 p. 38
    let ac = [
        (10.0, 297.0),
        (40.0, 285.9),
        (80.0, 271.7),
        (100.0, 230.5),
        (120.0, 192.2),
        (139.0, 165.6),
    ];
    let dc3 = [
        (10.0, 297.0),
        (40.0, 285.9),
        (80.0, 270.1),
        (100.0, 216.2),
        (120.0, 179.9),
        (139.0, 155.2),
    ];
    let dc15 = [
        (10.0, 297.0),
        (40.0, 285.9),
        (60.0, 251.5),
        (80.0, 189.0),
        (100.0, 151.1),
        (139.0, 108.5),
    ];
    check_traction(15000.0, &ac, 0.02, 0.0);
    check_traction(25000.0, &ac, 0.02, 0.0);
    check_traction(3000.0, &dc3, 0.02, 0.0);
    check_traction(1500.0, &dc15, 0.02, 0.0);
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_traction_with_600_a_set() {
    // S1 p. 281
    let limited = [(20.0, 233.9), (30.0, 155.8), (40.0, 116.9)];
    check_traction(3000.0, &limited, 0.03, 600.0);
    // as the main diagram has it, where the one with 600 A has 273.3 kN: documented so
    check_traction(3000.0, &[(15.4, 294.3)], 0.005, 600.0);
}

/// Its electrodynamic brake at full service braking, made ready under one wire and braked under another \[V\].
fn check_braking(start: f64, voltage: f64, curve: &[Point], tolerance: f64) {
    let Some(mut driven) = br189(start) else { return };
    unblended(&mut driven);
    driven.cab(C::BrakeDelaySwitch {
        setting: BrakeDelays::R,
    });
    driven.train.handle_to(0, HandlePosition::FullService);
    driven.train.rig.voltage = voltage;
    for &(speed, wanted) in curve {
        hold_alone(&mut driven, speed, 1200);
        assert!(closed(&driven), "{voltage} V, {speed} km/h");
        println!("{voltage} V, {speed} km/h: {} kN", force(&driven));
        assert_near(-force(&driven), wanted, tolerance);
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_electrodynamic_brake_back_to_the_line_and_on_the_resistors() {
    // S1 p. 38-39
    let whole = [(10.0, 150.0), (60.0, 150.0), (100.0, 150.0), (139.0, 150.0)];
    let dc3 = [
        (10.0, 150.0),
        (60.0, 150.0),
        (80.0, 117.3),
        (100.0, 93.9),
        (120.0, 78.2),
        (139.0, 67.7),
    ];
    let dc15_line = [(40.0, 150.0), (100.0, 150.0), (120.0, 126.1), (139.0, 108.5)];
    let dc15 = [
        (40.0, 150.0),
        (60.0, 132.4),
        (80.0, 99.0),
        (100.0, 79.5),
        (139.0, 57.3),
    ];
    check_braking(15000.0, 15000.0, &whole, 0.02);
    check_braking(3000.0, 3000.0, &whole, 0.02);
    check_braking(3000.0, 3950.0, &dc3, 0.03);
    check_braking(1500.0, 1500.0, &dc15_line, 0.02);
    check_braking(1500.0, 1995.0, &dc15, 0.03);
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_electrodynamic_brake_by_the_setting_of_the_delays() {
    use HandlePosition::{Emergency, FullService};
    // S2 p. 95 and 99
    for (setting, handle, wanted) in [
        (BrakeDelays::G, FullService, 125.0),
        (BrakeDelays::P, FullService, 125.0),
        (BrakeDelays::R, FullService, 150.0),
        (BrakeDelays::G, Emergency, 125.0),
        (BrakeDelays::P, Emergency, 125.0),
        (BrakeDelays::R, Emergency, 150.0),
    ] {
        let Some(mut driven) = br189(3000.0) else { return };
        unblended(&mut driven);
        driven.cab(C::BrakeDelaySwitch { setting });
        driven.train.handle_to(0, handle);
        hold_alone(&mut driven, 60.0, 4000);
        println!("{setting:?}, {handle:?}: {} kN", force(&driven));
        assert_near(-force(&driven), wanted, 0.02);
        // the electrodynamic brake alone
        assert!(
            driven.cylinder(0) < 0.2,
            "{setting:?}: {} bar",
            driven.cylinder(0)
        );
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_lever_of_the_independent_brake_keeps_to_the_level_of_the_delays() {
    // the share of the lever of the 150 kN, up to the level
    for (setting, lever, wanted) in [
        (BrakeDelays::G, FULL_LEVER, 125.0),
        (BrakeDelays::P, FULL_LEVER, 125.0),
        (BrakeDelays::R, FULL_LEVER, 150.0),
        (BrakeDelays::P, 0.5 * FULL_LEVER, 75.0),
    ] {
        let Some(mut driven) = br189(3000.0) else { return };
        driven.cab(C::BrakeDelaySwitch { setting });
        driven.cab(C::IncLocalBrakeLevel { speed: lever });
        hold(&mut driven, 60.0, 4000);
        assert!(closed(&driven));
        println!("{setting:?}, lever {lever}: {} kN", force(&driven));
        assert_near(-force(&driven), wanted, 0.02);
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_electrodynamic_brake_holds_its_force_into_a_line_which_answers_its_current() {
    const P: BrakeDelays = BrakeDelays::P;
    const R: BrakeDelays = BrakeDelays::R;
    // the voltage of the substation, the resistance on the way, the voltage to start up at, the speed
    for (source, resistance, start, speed, setting) in [
        (3300.0, 0.3, 3000.0, 100.0, R),
        (3300.0, 0.3, 3000.0, 139.0, R),
        (3500.0, 0.1, 3000.0, 139.0, R),
        (3300.0, 0.3, 3000.0, 139.0, P),
        (3300.0, 0.4, 3000.0, 100.0, R),
        (3400.0, 0.2, 3000.0, 139.0, R),
        (1500.0, 0.2, 1500.0, 100.0, R),
        (1700.0, 0.05, 1500.0, 100.0, R),
        (17000.0, 0.5, 15000.0, 100.0, R),
        (15500.0, 3.0, 15000.0, 139.0, R),
    ] {
        let Some(mut driven) = br189(start) else { return };
        unblended(&mut driven);
        driven.cab(C::BrakeDelaySwitch { setting });
        driven.train.handle_to(0, HandlePosition::FullService);
        let (mut forces, mut pressures) = (Vec::new(), Vec::new());
        for step in 0..6000 {
            let current = state(&driven).traction.total_current;
            let lifted = if current < 0.0 { 1.083 } else { 1.0 };
            driven.train.rig.voltage = source * lifted - resistance * current;
            hold_alone(&mut driven, speed, 1);
            if step >= 4000 {
                forces.push(-force(&driven));
                pressures.push(driven.cylinder(0));
            }
        }
        let spread = |values: &[f64]| {
            let most = values.iter().copied().fold(f64::MIN, f64::max);
            (most, most - values.iter().copied().fold(f64::MAX, f64::min))
        };
        let (most, swing) = spread(&forces);
        let case = format!("{source} V over {resistance} ohm at {speed} km/h");
        println!("{case}: {most} kN within {swing}");
        assert!(closed(&driven), "{case}");
        assert!(most > 20.0, "{case}: {most} kN");
        assert!(swing < 0.1, "{case}: {swing} kN");
        assert!(spread(&pressures).1 < 0.02, "{case}");
    }
}

/// Whether what the drive works out, and the ammeters of the cab show, are numbers.
fn is_finite(driven: &mut Driven) -> bool {
    let shown = driven
        .train
        .turn(0, |turn| [0, 1, 2, 3].map(|ammeter| show_current(turn, ammeter)));
    let state = state(driven);
    let traction = &state.traction;
    let drive = traction.induction.as_ref().expect("induction motors").state;
    let values = [
        traction.force,
        traction.total_current,
        traction.motor_current,
        traction.engine_voltage,
        state.body.velocity,
        drive.slip_share,
        drive.force,
        drive.max_force,
        drive.line_current,
        drive.voltage,
        drive.field_current,
        drive.electrical_power,
        drive.mechanical_power,
    ];
    shown.iter().chain(&values).all(|value| value.is_finite())
}

/// So many steps at a speed \[km/h\] under a wire \[V\], all of them in numbers.
#[track_caller]
fn stays_finite(driven: &mut Driven, speed: f64, voltage: f64, steps: u32) {
    driven.train.rig.voltage = voltage;
    for step in 0..steps {
        hold_alone(driven, speed, 1);
        assert!(is_finite(driven), "{voltage} V, {speed} km/h, step {step}");
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_drive_and_its_ammeters_stay_numbers() {
    for voltage in [3000.0, 15000.0, 25000.0, 1500.0] {
        let Some(mut driven) = br189(voltage) else { return };
        unblended(&mut driven);
        stays_finite(&mut driven, 0.0, voltage, 1500);
        assert_eq!(state(&driven).traction.resistor_share, 0.0);
        let shown = driven.train.turn(0, |turn| show_current(turn, 1));
        assert_eq!(shown, 0.0);
        notch_up(&mut driven);
        stays_finite(&mut driven, 60.0, voltage, 1000);
        while driven.cab(C::DecMainCtrl { speed: 1 }) {}
        driven.train.handle_to(0, HandlePosition::FullService);
        stays_finite(&mut driven, 60.0, voltage, 1500);
        assert!(force(&driven) < -100.0, "{voltage} V: {} kN", force(&driven));
        stays_finite(&mut driven, 60.0, 0.0, 500);
        stays_finite(&mut driven, 60.0, voltage, 500);
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn its_running_resistance_and_its_weight() {
    let Some(definition) = proposed("br189_v1/es64f4") else {
        return;
    };
    let mut driven = Driven::alone(definition);
    // by the square of the speed that of the BR 285
    let mut resistance = |speed: f64| {
        driven.train.rig.push(speed / 3.6);
        driven.train.step();
        driven.train.rig.push(speed / 3.6);
        friction_force(state(&driven)) / 1000.0
    };
    let slope = (resistance(140.0) - resistance(40.0)) / (140.0 * 140.0 - 40.0 * 40.0);
    assert!((slope / 3.842e-4 - 1.0).abs() < 0.005, "{slope}");
    // the rotating masses are inertia alone
    let mass = &state(&driven).body.mass;
    assert!(
        (mass.weight / (87_000.0 * 9.81) - 1.0).abs() < 0.001,
        "{} N",
        mass.weight
    );
    assert_near(mass.total, 95_600.0, 1e-5);
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_fans_of_the_resistors_run_while_these_take_the_energy() {
    for (voltage, run) in [(3300.0, false), (3950.0, true)] {
        let Some(mut driven) = br189(3000.0) else { return };
        unblended(&mut driven);
        driven.train.handle_to(0, HandlePosition::FullService);
        driven.train.rig.voltage = voltage;
        hold_alone(&mut driven, 80.0, 1200);
        assert!(closed(&driven));
        assert!(force(&driven) < -50.0, "{} kN", force(&driven));
        let fans = state(&driven).air.brakes.electrodynamic.resistor_fans;
        assert_eq!(fans, run, "{voltage} V");
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn it_works_up_to_4200_v() {
    // S1 p. 26-30
    let Some(mut driven) = br189(3000.0) else { return };
    driven.train.rig.voltage = 4150.0;
    driven.train.run(1.0);
    assert!(closed(&driven));
    attend(&mut driven);
    driven.train.rig.voltage = 4250.0;
    driven.train.run(1.0);
    assert!(!closed(&driven));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_level_of_the_brake_with_the_logarithmic_setting_too() {
    for curve in ["No", "Yes"] {
        let keys = [("Engine:", "eimclf", curve), ("EimEDLevel:", "", "P=120")];
        let Some(mut driven) = dragon(&keys) else { return };
        ready(&mut driven);
        unblended(&mut driven);
        driven.cab(C::BrakeDelaySwitch {
            setting: BrakeDelays::P,
        });
        driven.train.handle_to(0, HandlePosition::FullService);
        hold_alone(&mut driven, 60.0, 3000);
        assert!(closed(&driven));
        assert_near(-force(&driven), 120.0, 0.02);
    }
}
