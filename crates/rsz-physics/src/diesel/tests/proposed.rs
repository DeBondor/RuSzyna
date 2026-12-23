// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_sm31.cpp, tests/unit/test_sm31_v1.cpp, tests/unit/test_sm41.cpp
//! The SM31 and the SM41 as the original proposes them for the game, with every part of its physics, read from its sources
//! in `RSZ_CPP_DIR`; without them these tests have nothing to do.

use rsz_vehicle_def::fiz::Circuit;

use super::bench::{Bench, Fiz, near};
use crate::commands::VehicleCommand;
use crate::diesel::governor::{EngineMap, has_fill_steps};
use crate::diesel::state::GovernorState;
use crate::types::Scope;

/// Kept from slipping.
const RIG: f64 = 0.6;
const HORSEPOWER: f64 = 735.49875;
const KILOGRAM_FORCE: f64 = 9.80665;

fn sm31() -> Option<Fiz> {
    Fiz::proposed("sm31_v1/411d.fiz")
}

fn sm41() -> Option<Fiz> {
    Fiz::proposed("sm41_v1/sm41.fiz")
}

/// Started, standing or held at a speed on the rig.
fn on_rig(fiz: &Fiz, speed: f64) -> Bench {
    let mut bench = Bench::new(fiz, speed);
    assert!(bench.start_up(300));
    bench.release_brakes();
    bench.forward();
    bench.rig.track.friction = RIG;
    bench.hold(speed, 40.0);
    bench
}

fn power(bench: &Bench) -> f64 {
    let traction = &bench.state().traction;
    traction.engine_voltage * traction.motor_current / 1000.0
}

#[test]
fn the_starter_turns_the_engine_it_fires_overshoots_and_idles_as_the_model() {
    let Some(fiz) = sm31() else { return };
    let mut bench = Bench::new(&fiz, 0.0);
    bench.prepare();
    let least = bench.definition().fiz.diesel.min_oil_pressure;
    for _ in 0..60 {
        if bench.state().diesel.oil_pump.pressure >= least {
            break;
        }
        bench.drive(1);
    }
    bench.main_switch(true);
    for _ in 0..1000 {
        if bench.rpm() > 0.0 {
            break;
        }
        bench.step();
    }
    let rpm: Vec<f64> = (0..2000)
        .map(|_| {
            bench.step();
            bench.rpm()
        })
        .collect();
    let at = |seconds: f64| rpm[(seconds * 100.0).round() as usize - 1];
    near(at(0.5), 85.0, 0.25);
    near(at(1.5), 192.0, 0.15);
    near(at(4.5), 292.0, 0.05);
    near(rpm.iter().copied().fold(0.0, f64::max), 520.0, 0.03);
    near(at(15.0), 496.0, 0.01);
    assert!(bench.state().diesel.governor.engaged);
}

#[test]
fn standing_notched_up_the_engine_sags_and_the_current_follows_as_the_model() {
    let Some(fiz) = sm31() else { return };
    let mut bench = on_rig(&fiz, 0.5);
    let mut currents = Vec::new();
    let (mut lowest, mut highest) = (1000.0, 0.0);
    for second in 0..17 {
        if second < 11 {
            bench.notch(1);
        }
        bench.hold_with(0.5, 1.0, |bench, _| {
            if (1..=3).contains(&second) {
                lowest = f64::min(lowest, bench.rpm());
            }
            if second >= 10 {
                highest = f64::max(highest, bench.rpm());
            }
        });
        currents.push(bench.state().traction.motor_current);
    }
    assert!(bench.is_max_power());
    near(lowest, 466.0, 0.03);
    near(highest, 1018.0, 0.025);
    near(currents[11], 3124.0, 0.05);
    near(currents[13], 3150.0, 0.02);
    assert!(!bench.state().traction.fuse_blown);
}

#[test]
fn from_full_power_to_position_6_the_power_drops_and_settles_as_the_model() {
    let Some(fiz) = sm31() else { return };
    let mut bench = on_rig(&fiz, 40.0);
    bench.rig.track.friction = 0.15;
    bench.notch_up_held(40.0);
    bench.hold(40.0, 45.0);
    assert!(bench.is_max_power());
    while bench.state().controllers.main > 6 {
        bench.notch(-1);
    }
    let mut powers = Vec::new();
    bench.hold_with(40.0, 30.0, |bench, time| powers.push((time, power(bench))));
    let last = powers.last().unwrap().1;
    let early = powers
        .iter()
        .filter(|(time, _)| *time <= 6.0)
        .fold(last, |lowest, (_, power)| lowest.min(*power));
    let settling = powers
        .iter()
        .rfind(|(_, power)| (power - last).abs() > 0.02 * last)
        .map_or(0.0, |(time, _)| *time);
    assert!(early < 0.6 * 261.0, "{early}");
    near(last, 261.0, 0.1);
    near(settling, 16.0, 0.25);
}

fn three_motors(bench: &mut Bench) {
    assert!(bench.command(VehicleCommand::EmergencyMotorsSwitch { on: true }));
    assert_eq!(bench.state().controllers.disconnector.powered_axles, 3);
}

#[test]
fn standing_on_three_motors_their_overcurrent_relays_trip_on_position_6() {
    let Some(fiz) = sm31() else { return };
    let mut bench = on_rig(&fiz, 0.0);
    three_motors(&mut bench);
    bench.notch(1);
    for _ in 0..90 {
        if bench.state().traction.main.contactors.closed {
            break;
        }
        bench.hold(0.0, 1.0);
    }
    while bench.state().controllers.main < 5 {
        bench.notch(1);
        bench.hold(0.0, 1.0);
    }
    bench.hold(0.0, 20.0);
    near(bench.state().traction.motor_current, 1450.0, 0.05);
    assert!(!bench.state().traction.fuse_blown);
    // 3 x 550 A
    bench.notch(1);
    bench.hold(0.0, 10.0);
    assert!(bench.state().traction.fuse_blown);
}

#[test]
fn on_three_motors_the_circuit_of_each_keeps_its_resistance() {
    let Some(fiz) = sm31() else { return };
    let mut bench = on_rig(&fiz, 5.0);
    three_motors(&mut bench);
    while bench.state().controllers.main < 5 {
        bench.notch(1);
        bench.hold(5.0, 1.0);
    }
    bench.hold(5.0, 20.0);
    let traction = &bench.state().traction;
    assert!(traction.main.contactors.closed && !traction.fuse_blown);
    let current = traction.motor_current / 3.0;
    assert!(current > 100.0);
    let omega = bench.state().body.wheels.revolutions * 2.0 * std::f64::consts::PI * 75.0 / 16.0;
    let motor = crate::controllers::rows::motor(bench.definition(), 0);
    let flux = crate::diesel::generator::motor_moment(motor, current) / (current * 0.975);
    // what is left of the voltage past the electromotive force of the motors and the brushes
    let resistance = (traction.engine_voltage - flux * omega - 2.0) / current;
    near(resistance, 6.0 * 0.0275, 0.05);
}

#[test]
fn from_a_dark_cab_to_the_first_position_which_moves_it() {
    let Some(fiz) = sm31() else { return };
    let mut bench = Bench::new(&fiz, 0.0);
    bench.prepare();
    let least = bench.definition().fiz.diesel.min_oil_pressure;
    let until = |bench: &mut Bench, limit: u32, done: &dyn Fn(&Bench) -> bool| {
        let mut seconds = 0;
        while !done(bench) && seconds < limit {
            bench.drive(1);
            seconds += 1;
        }
        seconds
    };
    assert!(
        until(&mut bench, 60, &|bench| bench.state().diesel.oil_pump.pressure
            >= least)
            < 15
    );
    bench.main_switch(true);
    assert!(
        until(&mut bench, 60, &|bench| bench.is_running()
            && bench.rpm() >= 490.0)
            < 15
    );
    bench.drive(10);
    assert!(bench.state().diesel.governor.engaged);
    near(bench.rpm(), 496.0, 0.01);

    let scope = Scope::Consist;
    bench.command(VehicleCommand::ConverterSwitch { on: true, scope });
    bench.command(VehicleCommand::CompressorSwitch { on: true, scope });
    let air = until(&mut bench, 600, &|bench| {
        bench.state().air.supply.main_reservoir_pressure >= 7.5
    });
    assert!(bench.state().electrics.converter.running && air < 180, "{air} s");

    // the pressure switch keeps the line contactors open over 2 bar in the cylinders
    bench.release_brakes();
    assert!(
        until(&mut bench, 300, &|bench| bench
            .state()
            .air
            .brakes
            .cylinder_pressure
            < 2.0)
            < 60
    );
    bench.forward();
    bench.drive(30);

    // position 1: the contactors close, and there is no power yet
    bench.notch(1);
    assert!(
        until(&mut bench, 30, &|bench| bench
            .state()
            .traction
            .main
            .contactors
            .closed)
            <= 2
    );
    bench.drive(3);
    assert_eq!(bench.state().traction.force, 0.0);
    near(bench.speed(), 0.0, 1e-5);
    // position 2: it moves off at once, the engine still idling
    bench.notch(1);
    bench.drive(1);
    assert!(bench.state().traction.force > 15_000.0);
    bench.drive(9);
    assert!(bench.speed() > 2.0, "{}", bench.speed());
    near(bench.rpm(), 496.0, 0.02);
}

#[test]
fn with_the_brakes_applied_position_1_closes_no_line_contactors() {
    let Some(fiz) = sm31() else { return };
    let mut bench = Bench::new(&fiz, 0.0);
    assert!(bench.start_up(300));
    bench.forward();
    bench.command(VehicleCommand::IncLocalBrakeLevel { speed: 10.0 });
    bench.drive(20);
    assert!(bench.state().air.brakes.cylinder_pressure > 2.0);
    bench.notch(2);
    bench.drive(5);
    assert!(!bench.state().traction.main.contactors.closed);
    assert_eq!(bench.state().traction.force, 0.0);
}

#[test]
fn started_cold_the_engine_waits_for_the_heater() {
    let Some(fiz) = sm31() else { return };
    let mut bench = Bench::new(&fiz, 0.0);
    bench.command(VehicleCommand::DieselHeatSet { value: 5.0 });
    bench.prepare();
    bench.drive(30);
    bench.main_switch(true);
    bench.drive(30);
    // the water under 40 degrees and the oil under 20 block the start
    assert!(!bench.is_running());
    bench.water_heater();
    let mut seconds = 0;
    while !bench.is_running() && seconds < 3600 {
        bench.main_switch(true);
        bench.drive(30);
        seconds += 30;
    }
    assert!(bench.is_running() && seconds < 20 * 60, "{seconds} s");
}

#[test]
fn the_engine_of_the_sm41_gives_the_map_of_its_book() {
    let Some(fiz) = sm41() else { return };
    let bench = Bench::new(&fiz, 0.0);
    let config = &bench.definition().fiz.diesel_electric;
    let state = GovernorState::default();
    let map = EngineMap::new(&config.governor, &state);
    let power = |rack: f64, rpm: f64| map.moment(rack, rpm) * rpm * std::f64::consts::PI / 30.0 / HORSEPOWER;
    // 397 kGm at the full fill, 293 at 75 % and 175 at 50 % at 1100 rpm, 323 at 75 % and 800 rpm
    for (rack, rpm, moment, share) in [
        (1.0, 1100.0, 397.0, 0.002),
        (0.75, 1100.0, 293.0, 0.002),
        (0.5, 1100.0, 175.0, 0.002),
        (0.75, 800.0, 323.0, 0.002),
        (0.625, 1100.0, 234.0, 0.002),
        (0.0, 1100.0, -133.3, 0.01),
    ] {
        near(map.moment(rack, rpm), moment * KILOGRAM_FORCE, share);
    }
    near(power(1.0, 1100.0), 600.0, 0.02);
    // 179.7 g/KMh at the full fill, 178.2 at 75 %, 207.6 at 50 %
    for (rack, consumption) in [(1.0, 179.7), (0.75, 178.2), (0.5, 207.6)] {
        near(
            1000.0 * map.fuel_rate(rack, 1100.0) / power(rack, 1100.0),
            consumption,
            0.01,
        );
    }
    near(map.moment(map.rack_for(2500.0, 900.0), 900.0), 2500.0, 0.001);
    // with a group of motors out a valve holds the engine to about 360 KM at 1000 rpm
    let Some(Circuit::Exciter(circuit)) = &config.circuit else {
        panic!("another circuit");
    };
    near(power(circuit.one_group_rack, 1000.0), 360.0, 0.01);
    assert!(has_fill_steps(&config.governor));
}

#[test]
fn without_the_model_of_the_torque_the_steps_of_the_fill_do_not_act() {
    let Some(fiz) = sm41() else { return };
    let definition = fiz.set("Engine", "DieselTorqueModel", "No").build();
    let governor = &definition.fiz.diesel_electric.governor;
    assert!(!governor.fill_steps.is_empty());
    assert!(!has_fill_steps(governor));
}
