// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_supply_systems.cpp, tests/unit/test_line_current_limit.cpp, tests/unit/test_br189.cpp, tests/unit/test_induction_characterisation.cpp
//! A locomotive for more than one supply system, its overvoltage trip and the limit of its current from the line: the Dragon 2
//! of the installation with the keys of the newer original.

use glam::DVec3;
use rsz_brakes::HandlePosition;
use rsz_physics::VehicleCommand as C;
use rsz_physics::commands::relay::put_command;

use crate::common::{Change, closed, dragon, hold, notch_up, ready, start_up, state};
use crate::driven::Driven;
use crate::train::{FULL_COUPLING, HOOK_AND_BRAKE_HOSE, assert_near, changed};

/// Four systems, as a BR 189 has them.
const SYSTEMS: [Change<'static>; 4] = [
    (
        "SupplySystem1:",
        "",
        "Volt=15000 MinV=10500 MaxVoltage=18500 Imax=480 I0=12 PhRes=0",
    ),
    (
        "SupplySystem2:",
        "",
        "Volt=25000 MinV=17500 MaxVoltage=29500 Imax=290 I0=7 PhRes=0",
    ),
    ("SupplySystem3:", "", "Volt=3000 MinV=2000 MaxVoltage=4600"),
    (
        "SupplySystem4:",
        "",
        "Volt=1500 MinV=1000 MaxVoltage=1950 Pmax=2000 Imax=3000 Uzmax=1241 Uzh=1241 Delta=Yes",
    ),
];

/// The force at full power at a speed held \[kN\], under a wire of a voltage.
fn pull(driven: &mut Driven, speed: f64, voltage: f64) -> f64 {
    driven.train.rig.voltage = voltage;
    start_up(driven);
    driven.release_brakes();
    for _ in 0..120 {
        if driven.cylinder(0) <= 0.05 {
            break;
        }
        driven.drive(1);
    }
    notch_up(driven);
    hold(driven, speed, 2000);
    assert!(closed(driven), "the line breaker opened at {voltage} V");
    state(driven).traction.force / 1000.0
}

/// The nominal voltage of the system it is set to \[V\], 0 without one.
fn system(driven: &Driven) -> f64 {
    let number = state(driven).traction.supply_system;
    let definition = driven.train.vehicle(0).definition();
    definition
        .supply_system(number)
        .map_or(0.0, |system| system.nominal_voltage)
}

fn drive_state(driven: &Driven) -> rsz_dynamics::induction_motor::DriveState {
    state(driven)
        .traction
        .induction
        .as_ref()
        .expect("induction motors")
        .state
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn it_runs_under_each_of_its_wires() {
    let Some(mut plain) = dragon(&[]) else { return };
    let expected = pull(&mut plain, 80.0, 3000.0);
    assert!(expected > 100.0, "{expected} kN");
    assert_eq!(system(&plain), 0.0);
    let power = drive_state(&plain).line_current * 3000.0;
    for voltage in [3000.0, 15000.0, 25000.0] {
        let Some(mut driven) = dragon(&SYSTEMS) else {
            return;
        };
        assert_near(pull(&mut driven, 80.0, voltage), expected, 0.01);
        assert_eq!(system(&driven), voltage);
        assert_near(drive_state(&driven).line_current * voltage, power, 0.02);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn in_delta_the_motors_give_the_force_of_the_star() {
    let (Some(mut star), Some(mut delta)) = (dragon(&[]), dragon(&SYSTEMS)) else {
        return;
    };
    // at 1/sqrt(3) of the voltage
    let force = pull(&mut star, 10.0, 3000.0);
    assert_near(pull(&mut delta, 10.0, 1500.0), force, 0.01);
    let (star, delta) = (drive_state(&star), drive_state(&delta));
    assert_near(delta.absolute_max_force, star.absolute_max_force, 0.01);
    assert_near(delta.torque_current, 3.0_f64.sqrt() * star.torque_current, 0.02);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_power_of_the_system_holds_it_over_the_table_too() {
    let table = ("PmaxList:", "", "Size=2\n0 5100\n140 5100\nEND-PML");
    for more in [&[][..], &[table][..]] {
        let Some(mut driven) = dragon(&[&SYSTEMS[..], more].concat()) else {
            return;
        };
        let force = pull(&mut driven, 80.0, 1500.0);
        assert_near(force * 80.0 / 3.6, 2000.0, 0.02);
        let rows = driven
            .train
            .vehicle(0)
            .definition()
            .fiz
            .induction
            .max_power
            .points()
            .len();
        assert_eq!(rows > 0, !more.is_empty(), "{rows} rows of the table");
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_closed_line_breaker_keeps_the_system_and_a_wrong_voltage_opens_it() {
    let Some(mut driven) = dragon(&SYSTEMS) else {
        return;
    };
    start_up(&mut driven);
    assert_eq!(system(&driven), 3000.0);
    driven.train.rig.voltage = 15000.0;
    driven.train.step();
    driven.train.step();
    assert!(!closed(&driven));
    driven.train.run(1.0);
    assert_eq!(system(&driven), 15000.0);
    driven.train.rig.voltage = 3000.0;
    driven.train.run(1.0);
    assert_eq!(system(&driven), 3000.0);
    let drive = driven
        .train
        .vehicle(0)
        .definition()
        .drive(3)
        .expect("its drive")
        .clone();
    assert_eq!(
        (drive.converter.max_link_voltage, drive.traction.max_current),
        (2150.0, 1870.0)
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_system_takes_the_voltage_up_to_its_trip() {
    let mut systems = SYSTEMS;
    systems[3].2 = "Volt=1500 MinV=1000 MaxVoltage=1950 TripVoltage=2000 Uzmax=1241 Uzh=1241 Delta=Yes";
    let Some(mut driven) = dragon(&systems) else {
        return;
    };
    driven.train.rig.voltage = 1980.0;
    start_up(&mut driven);
    assert_eq!(system(&driven), 1500.0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_current_with_no_load_over_all_it_may_take_does_not_pull_backwards() {
    let weak = (
        "SupplySystem1:",
        "",
        "Volt=3000 MinV=2000 MaxVoltage=4600 Imax=50 I0=60",
    );
    let Some(mut driven) = dragon(&[weak]) else { return };
    assert_near(pull(&mut driven, 60.0, 3000.0), 0.0, 1e-5);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_overvoltage_trip_is_where_the_definition_has_it() {
    let holds = |changes: &[Change<'_>], voltage: f64| {
        let mut driven = dragon(changes)?;
        start_up(&mut driven);
        driven.train.rig.voltage = voltage;
        driven.train.run(1.0);
        Some(closed(&driven))
    };
    let tripping = [
        ("Power:", "MaxVoltage", "4000"),
        ("Power:", "TripVoltage", "4250"),
    ];
    // under the most voltage it is left out
    let below = [("Power:", "TripVoltage", "4200")];
    for (changes, voltage, wanted) in [
        (&[][..], 4750.0, true),
        (&[][..], 4850.0, false),
        (&tripping[..], 4230.0, true),
        (&tripping[..], 4300.0, false),
        (&below[..], 4750.0, true),
        (&below[..], 4850.0, false),
    ] {
        let Some(held) = holds(changes, voltage) else {
            return;
        };
        assert_eq!(held, wanted, "{changes:?} at {voltage} V");
    }
}

/// The command of a scenery for the limit, to a vehicle.
fn limit(driven: &mut Driven, car: usize, current: f64) {
    driven.train.turn(car, |turn| {
        put_command(turn, "LineCurrentLimit", current, 0.0, DVec3::ZERO);
    });
    driven.train.step();
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_limit_of_the_line_current_holds_the_traction() {
    let keys = [
        ("Engine:", "LineCurrentLimit", "1500"),
        ("Engine:", "LineCurrentLimitMin", "300"),
        ("Engine:", "LineCurrentReserve", "60"),
    ];
    let Some(mut driven) = dragon(&keys) else { return };
    let whole = pull(&mut driven, 80.0, 3000.0);
    limit(&mut driven, 0, 800.0);
    assert_eq!(state(&driven).traction.line_current_limit, 800.0);
    hold(&mut driven, 80.0, 1000);
    let held = state(&driven).traction.force / 1000.0;
    assert!(held < 0.6 * whole, "{held} of {whole} kN");
    // the drive has what the auxiliaries leave
    let current = drive_state(&driven).line_current;
    assert!(current < 740.0 * 1.02 && current > 740.0 * 0.9, "{current} A");
    for (asked, set) in [(5000.0, 1500.0), (10.0, 300.0), (0.0, 0.0), (-5.0, 0.0)] {
        limit(&mut driven, 0, asked);
        assert_eq!(state(&driven).traction.line_current_limit, set);
    }
    hold(&mut driven, 80.0, 1000);
    assert_near(state(&driven).traction.force / 1000.0, whole, 0.01);
    // one without the key has nothing to set
    let Some(mut plain) = dragon(&[]) else { return };
    limit(&mut plain, 0, 800.0);
    assert_eq!(state(&plain).traction.line_current_limit, 0.0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_limit_goes_to_all_the_locomotives_driven_together() {
    let keys = [
        ("Engine:", "LineCurrentLimit", "1500"),
        ("BuffCoupl.", "AllowedFlag", "255"),
    ];
    let Some(mut driven) = dragon(&keys) else { return };
    let another = changed("pkp/e6act_v2/e6acta", &keys).expect("the same again");
    for _ in 0..2 {
        driven.train.add(another.clone(), 0, FULL_COUPLING, 0.0);
    }
    driven.cab(C::CabActivisation { enforce: false });
    // given to the one in the middle it goes both ways
    // without the blending of a driver, whose commands would take its place
    driven.train.vehicle_mut(0).state.driver = None;
    limit(&mut driven, 1, 900.0);
    for car in 0..3 {
        assert_eq!(
            driven.train.state(car).traction.line_current_limit,
            900.0,
            "{car}"
        );
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_limit_stays_within_the_locomotives_driven_together_and_lets_the_brake_alone() {
    let keys = [
        ("Engine:", "LineCurrentLimit", "1500"),
        ("Engine:", "LineCurrentLimitMin", "400"),
        ("Engine:", "LineCurrentReserve", "60"),
    ];
    // joined without the control cable
    let Some(mut pair) = dragon(&keys) else { return };
    let another = changed("pkp/e6act_v2/e6acta", &keys).expect("the same again");
    pair.train.add(another, 0, HOOK_AND_BRAKE_HOSE, 0.0);
    for current in [600.0, 800.0] {
        limit(&mut pair, 0, current);
        pair.train.run(1.0);
        assert_eq!(pair.train.state(0).traction.line_current_limit, current);
        assert_eq!(pair.train.state(1).traction.line_current_limit, 0.0);
    }
    let braked = |current: f64| {
        let mut driven = dragon(&keys)?;
        ready(&mut driven);
        limit(&mut driven, 0, current);
        driven.train.handle_to(0, HandlePosition::FullService);
        hold(&mut driven, 80.0, 1500);
        Some(-state(&driven).traction.force)
    };
    let free = braked(0.0).unwrap();
    assert!(free > 100_000.0, "{free} N");
    assert_near(braked(400.0).unwrap(), free, 0.001);
}
