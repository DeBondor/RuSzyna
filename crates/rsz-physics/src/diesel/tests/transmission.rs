// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/diesel.cpp, tests/unit/test_diesel.cpp
//! What is between a diesel engine and the wheels: the clutch, the gearbox which shifts by itself, the torque converter
//! with its lock-up clutch and the retarder. The railbuses of the game themselves are in `tests/diesel.rs`.

use std::sync::Arc;

use rsz_vehicle_def::fiz::{AutoRelay, FizDef, MotorCurve, Retarder, TorqueConverter};

use super::bench::{Bench, DIESEL_SHUNTER, Fiz, STEP, near};
use crate::definition::VehicleDefinition;
use crate::diesel::{converter, gearbox, retarder};
use crate::settings::Settings;
use crate::state::VehicleState;

/// The ratio, the speeds to go up and down at \[km/h\], those of the shunt mode, 0 for none.
const GEARS: [(f64, f64, f64, f64, f64); 4] = [
    (0.0, 0.0, -1.0, 0.0, 0.0),
    (6.0, 20.0, -1.0, 10.0, 0.0),
    (3.0, 40.0, 15.0, 25.0, 6.0),
    (1.5, 200.0, 32.0, 0.0, 0.0),
];

/// A railbus of the shunter: three gears it shifts by itself, a converter and a retarder behind it.
fn railbus(fiz: &mut FizDef) {
    fiz.control.second_positions = 3;
    fiz.control.auto_relay = AutoRelay::Always;
    fiz.series.motor = GEARS
        .iter()
        .map(|(ratio, up, down, shunt_up, shunt_down)| MotorCurve {
            m_isat: *ratio,
            mfi: *up,
            fi: *down,
            mfi0: *shunt_up,
            fi0: *shunt_down,
            auto_switch: true,
            ..MotorCurve::default()
        })
        .collect();
    fiz.diesel.converter_release_velocity = 5.0;
    fiz.diesel.torque_converter = Some(TorqueConverter {
        torque_in_in: 1.2,
        max_torque_ratio: 2.7,
        lockup_torque: 3000.0,
        lockup_speed: 30.0,
        unlock_speed: 25.0,
        fill_rate_increase: 0.5,
        fill_rate_decrease: 1.0,
        retarder: Some(brake()),
        ..TorqueConverter::default()
    });
}

fn brake() -> Retarder {
    Retarder {
        placement: 1,
        torque_in_in: 5.0,
        max_torque: 1000.0,
        max_power: 100.0,
        fill_rate_increase: 0.5,
        fill_rate_decrease: 2.0,
        min_velocity: 5.0,
        ..Retarder::default()
    }
}

fn made(change: impl FnOnce(&mut FizDef)) -> Arc<VehicleDefinition> {
    Fiz::of(DIESEL_SHUNTER).build_with(|fiz| {
        railbus(fiz);
        change(fiz);
    })
}

/// The definition and a running vehicle of it at a speed \[km/h\] on a position.
fn running(change: impl FnOnce(&mut FizDef), speed: f64, position: i32) -> (Arc<VehicleDefinition>, VehicleState) {
    let definition = made(change);
    let mut state = Bench::put(Settings::default(), definition.clone(), 0.0)
        .state()
        .clone();
    state.traction.main.line_breaker.closed = true;
    state.traction.revolutions = 20.0;
    state.diesel.engine.clutch_pressure = 1.0;
    state.body.speed = speed;
    state.controllers.auto_relay = true;
    state.controllers.main = position;
    (definition, state)
}

/// The clutch and the gearbox for a time \[s\].
fn go(definition: &VehicleDefinition, state: &mut VehicleState, seconds: f64) {
    for _ in 0..(seconds / STEP).round() as usize {
        gearbox::check_gears(definition, state);
        gearbox::press_clutch(definition, state, STEP);
    }
}

fn gear(state: &VehicleState) -> i32 {
    state.controllers.second_actual
}

#[test]
fn the_gearbox_goes_up_and_down_by_the_speed_with_the_clutch_out() {
    let (definition, mut state) = running(|_| {}, 5.0, 5);
    go(&definition, &mut state, 20.0);
    // from the neutral gear into the first one, over no speed at all
    assert_eq!(gear(&state), 1);
    assert!(state.diesel.engine.clutch_pressure > 0.9);

    // with no demand of the integrated controller the first gear is left at the speed of its shunt mode
    state.body.speed = 9.0;
    go(&definition, &mut state, 20.0);
    assert_eq!(gear(&state), 1);
    state.body.speed = 11.0;
    gearbox::check_gears(&definition, &mut state);
    assert_eq!(state.diesel.engine.gear_shift, 1.0);
    // asked for, but the clutch is still in
    assert_eq!((gear(&state), state.diesel.engine.clutch), (1, 0.0));
    go(&definition, &mut state, 0.5);
    assert_eq!(gear(&state), 1);
    go(&definition, &mut state, 20.0);
    assert_eq!((gear(&state), state.diesel.engine.gear_shift), (2, 0.0));

    // down from the second one under 6 km/h without power
    state.body.speed = 7.0;
    go(&definition, &mut state, 20.0);
    assert_eq!(gear(&state), 2);
    state.body.speed = 5.0;
    go(&definition, &mut state, 20.0);
    assert_eq!(gear(&state), 1);
}

#[test]
fn with_power_the_gears_go_up_later() {
    let (definition, mut state) = running(|_| {}, 15.0, 5);
    state.controllers.second_actual = 1;
    state.controllers.integrated.effective = 0.7;
    // 10 + 0.7 * (20 - 10) km/h
    state.body.speed = 16.9;
    gearbox::check_gears(&definition, &mut state);
    assert_eq!(state.diesel.engine.gear_shift, 0.0);
    state.body.speed = 17.1;
    gearbox::check_gears(&definition, &mut state);
    assert_eq!(state.diesel.engine.gear_shift, 1.0);

    // and down at the speed of the gear
    let (definition, mut state) = running(|_| {}, 14.0, 5);
    state.controllers.second_actual = 2;
    state.controllers.integrated.effective = 0.7;
    gearbox::check_gears(&definition, &mut state);
    assert_eq!(state.diesel.engine.gear_shift, -1.0);
}

#[test]
fn the_highest_gear_and_a_stopped_engine_shift_no_more() {
    let (definition, mut state) = running(|_| {}, 300.0, 5);
    state.controllers.second_actual = 3;
    assert!(!gearbox::check_gears(&definition, &mut state));
    assert_eq!(state.diesel.engine.gear_shift, 0.0);
    state.body.speed = 5.0;
    state.traction.main.line_breaker.closed = false;
    assert!(!gearbox::check_gears(&definition, &mut state));
    assert_eq!(state.diesel.engine.gear_shift, 0.0);
}

#[test]
fn the_clutch_goes_in_and_out_at_its_own_speeds() {
    let (definition, mut state) = running(|_| {}, 5.0, 5);
    let (up, down) = (
        definition.fiz.engine.engage_up_speed,
        definition.fiz.engine.engage_down_speed,
    );
    let engine = |state: &mut VehicleState, asked: f64, pressure: f64, dt: f64| {
        state.diesel.engine.clutch = asked;
        state.diesel.engine.clutch_pressure = pressure;
        gearbox::press_clutch(&definition, state, dt);
        state.diesel.engine.clutch_pressure
    };
    near(engine(&mut state, 1.0, 0.0, 0.1), up * 0.1, 1e-12);
    near(engine(&mut state, 0.0, 1.0, 0.1), 1.0 - down * 0.1, 1e-12);
    // the last tenth at once
    assert_eq!(engine(&mut state, 1.0, 0.9, 0.001), 1.0);
    // a long step counts for 0.1 s
    near(engine(&mut state, 1.0, 0.0, 5.0), up * 0.1, 1e-12);
}

#[test]
fn the_converter_fills_with_power_and_locks_up_at_its_speed() {
    let (definition, mut state) = running(|_| {}, 10.0, 5);
    let fill = |state: &mut VehicleState, seconds: f64| {
        for _ in 0..(seconds / STEP).round() as usize {
            converter::check_fill(&definition, state, STEP);
        }
        let converter = &state.diesel.converter;
        (converter.fill, converter.lockup_rate, converter.locked_up)
    };
    state.diesel.converter.lockup_rate = 0.0;
    let (filled, _, locked) = fill(&mut state, 1.0);
    near(filled, 0.5, 1e-9);
    assert!(!locked);
    state.body.speed = 31.0;
    let (filled, lockup, locked) = fill(&mut state, 1.0);
    near(filled, 1.0, 1e-9);
    near(lockup, 0.5, 1e-9);
    assert!(locked);
    // held between its two speeds without power, let go under the lower one; the converter empties under its own
    state.controllers.main = 0;
    state.body.speed = 27.0;
    assert!(fill(&mut state, 1.0).2);
    state.body.speed = 24.0;
    let (filled, lockup, locked) = fill(&mut state, 1.0);
    assert_eq!((filled, lockup, locked), (1.0, 0.0, false));
    state.body.speed = 4.0;
    near(fill(&mut state, 0.5).0, 0.5, 1e-9);
    // a stopped engine lets it empty at any speed
    state.body.speed = 40.0;
    state.traction.main.line_breaker.closed = false;
    assert_eq!(fill(&mut state, 1.0).0, 0.0);
}

/// The retarder asked for by the integrated controller for a time: the moment it takes at the end \[N m\].
fn retard(config: Retarder, demand: f64, speed: f64, shaft: f64, seconds: f64) -> (f64, VehicleState) {
    let (definition, mut state) = running(
        |fiz| {
            if let Some(converter) = &mut fiz.diesel.torque_converter {
                converter.retarder = Some(config);
            }
        },
        speed,
        0,
    );
    state.controllers.integrated.effective = -demand;
    let placed = (0..3).find_map(|place| retarder::at(&definition, place)).unwrap();
    let mut moment = 0.0;
    for _ in 0..(seconds / STEP).round() as usize {
        moment = retarder::moment(&definition, placed, &mut state, shaft, STEP);
    }
    (moment, state)
}

#[test]
fn the_retarder_fills_as_asked_and_brakes_by_its_torque_and_its_power() {
    // 5 * 10^2 by its size
    near(retard(brake(), 1.0, 40.0, 10.0, 5.0).0, 500.0, 1e-9);
    // no more than its fill of the most it takes: half asked for, a second of filling
    near(retard(brake(), 0.5, 40.0, 15.0, 5.0).0, 500.0, 1e-9);
    near(retard(brake(), 1.0, 40.0, 15.0, 1.0).0, 500.0, 1e-9);
    // over 100 kW by the power
    let moment = retard(brake(), 1.0, 40.0, 30.0, 5.0).0;
    near(moment * 30.0 * std::f64::consts::TAU, 100_000.0, 1e-9);
    // not asked for, and not under its least speed
    assert_eq!(retard(brake(), 0.0, 40.0, 10.0, 5.0).0, 0.0);
    assert_eq!(retard(brake(), 1.0, 4.0, 10.0, 5.0).0, 0.0);
}

#[test]
fn a_retarder_with_a_clutch_is_brought_up_to_the_shaft() {
    let clutched = Retarder {
        has_clutch: true,
        clutch_speed: 100.0,
        ..brake()
    };
    let (_, state) = retard(clutched.clone(), 1.0, 40.0, 10.0, 1.0);
    near(state.diesel.retarder.revolutions, 100.0, 1e-9);
    assert!(state.diesel.retarder.clutch);
    let (_, state) = retard(clutched.clone(), 1.0, 40.0, 10.0, 10.0);
    near(state.diesel.retarder.revolutions, 600.0, 1e-9);
    let (moment, state) = retard(clutched, 0.0, 40.0, 10.0, 1.0);
    assert_eq!((moment, state.diesel.retarder.revolutions), (0.0, 0.0));
    assert!(!state.diesel.retarder.clutch);
}

#[test]
fn a_retarder_before_the_converter_needs_the_engine_at_its_least_speed() {
    let first = Retarder {
        placement: 2,
        ..brake()
    };
    // 20 1/s of the engine, which idles at 15
    assert!(retard(first.clone(), 1.0, 40.0, 10.0, 5.0).0 > 0.0);
    let slow = made(|fiz| {
        fiz.diesel.min_revolutions = 25.0;
        if let Some(converter) = &mut fiz.diesel.torque_converter {
            converter.retarder = Some(first.clone());
        }
    });
    let (_, mut state) = running(|_| {}, 40.0, 0);
    state.controllers.integrated.effective = -1.0;
    let placed = retarder::at(&slow, 2).unwrap();
    assert_eq!(retarder::moment(&slow, placed, &mut state, 10.0, STEP), 0.0);
    // there is one place for it, and none without a converter
    assert!(retarder::at(&slow, 1).is_none());
    let shunter = Fiz::of(DIESEL_SHUNTER).build();
    assert!((0..3).all(|place| retarder::at(&shunter, place).is_none()));
}

#[test]
fn the_shunter_drives_off_by_its_clutch_and_its_gears() {
    let mut bench = Bench::started(&Fiz::of(DIESEL_SHUNTER), 0.0);
    bench.drive(20);
    assert!(bench.is_running() && bench.rpm() > 800.0, "{}", bench.rpm());
    // it has no driver's valve (BCN=1), so its train brake is released from outside
    bench.brake_pipe = Some(5.0);
    for _ in 0..40 {
        if bench.state().air.brakes.cylinder_pressure < 0.05 {
            break;
        }
        bench.drive(5);
    }
    assert!(bench.state().air.brakes.cylinder_pressure < 0.05);
    let second = |bench: &mut Bench, up: i32| {
        bench.command(crate::VehicleCommand::IncScndCtrl { speed: up })
    };
    assert!(second(&mut bench, 1));
    for _ in 0..5 {
        bench.notch(1);
        bench.drive(1);eprintln!("DBG main {} gear {} rpm {} kmh {} cyl {} N {} clutch {} fill {}", bench.state().controllers.main, bench.state().controllers.second_actual, bench.rpm(), bench.speed(), bench.state().air.brakes.cylinder_pressure, bench.state().traction.force, bench.state().diesel.engine.clutch_pressure, bench.state().diesel.engine.fill);
        bench.drive(1);eprintln!("DBG main {} gear {} rpm {} kmh {} cyl {} N {} clutch {} fill {}", bench.state().controllers.main, bench.state().controllers.second_actual, bench.rpm(), bench.speed(), bench.state().air.brakes.cylinder_pressure, bench.state().traction.force, bench.state().diesel.engine.clutch_pressure, bench.state().diesel.engine.fill);
    }
    for _ in 0..10 { bench.drive(1);eprintln!("DBG main {} gear {} rpm {} kmh {} cyl {} N {} clutch {} fill {}", bench.state().controllers.main, bench.state().controllers.second_actual, bench.rpm(), bench.speed(), bench.state().air.brakes.cylinder_pressure, bench.state().traction.force, bench.state().diesel.engine.clutch_pressure, bench.state().diesel.engine.fill); }
    let first = bench.speed();
    assert!(first > 3.0 && bench.state().traction.force > 0.0, "{first} km/h");
    assert_eq!(gear(bench.state()), 1);
    // to the third gear by hand, with the power off
    while bench.state().controllers.main > 0 {
        bench.notch(-1);
    }
    bench.drive(2);
    assert!(second(&mut bench, 1) && second(&mut bench, 1));
    bench.drive(1);
    assert_eq!(gear(bench.state()), 3);
    for _ in 0..7 {
        bench.notch(1);
        bench.drive(2);
    }
    bench.drive(20);
    assert!(bench.speed() > first + 2.0, "{} km/h", bench.speed());
}
