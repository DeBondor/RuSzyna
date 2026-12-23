// SPDX-License-Identifier: MPL-2.0
//! What the vehicle asks of its induction motors. The motors themselves are tested in `rsz_dynamics`.

use rsz_vehicle_def::fiz::{EngineKind, FizDef};

use super::*;
use crate::traction::tests::bench::{Bench, asking_distributor};

const DT: f64 = 0.01;

/// Four motors with two inverters, their brake full from 10 km/h on.
fn motors(fiz: &mut FizDef) {
    fiz.engine.kind = EngineKind::ElectricInductionMotor;
    fiz.body.power = 5600.0;
    fiz.body.max_speed = 140.0;
    fiz.brakes.max_cylinder_pressure.local = 3.8;
    let induction = &mut fiz.induction;
    let motor = &mut induction.motor;
    (motor.current_per_slip, motor.max_slip, motor.pole_pairs) = (300.0, 1.6, 2.0);
    (
        motor.volts_per_hertz,
        motor.torque_per_current,
        motor.field_current_ratio,
    ) = (31.0, 22.0, 0.35);
    let inverter = &mut induction.inverter;
    (inverter.count, inverter.max_voltage, inverter.max_braking_voltage) = (2, 2200.0, 2200.0);
    (inverter.volts_per_hertz, inverter.braking_volts_per_hertz) = (31.0, 31.0);
    let traction = &mut induction.traction;
    (traction.starting_force, traction.force_drop) = (300.0, 0.2);
    (traction.max_power, traction.max_current) = (5600.0, 400.0);
    let braking = &mut induction.braking;
    (braking.max_force, braking.max_power) = (150.0, 2600.0);
    (
        braking.off_speed,
        braking.full_speed,
        braking.cylinder_pressure_gain,
    ) = (5.0, 10.0, 1.0);
}

/// The motors ready to give a force at a speed \[km/h\].
fn drive_at(speed: f64, change: impl FnOnce(&mut FizDef)) -> Bench {
    let mut bench = Bench::running(|fiz| {
        motors(fiz);
        change(fiz);
    });
    let state = bench.state_mut();
    state.controllers.direction = 1;
    state.controllers.direction_absolute = 1;
    state.traction.engine_voltage = 3000.0;
    set_speed(&mut bench, speed);
    bench
}

fn set_speed(bench: &mut Bench, speed: f64) {
    let around = std::f64::consts::PI * bench.definition().wheel_diameter();
    let state = bench.state_mut();
    state.body.speed = speed.abs();
    state.body.velocity = speed / 3.6;
    state.traction.revolutions = 4.0 * state.body.velocity / around;
}

fn steps(bench: &mut Bench, count: usize) {
    for _ in 0..count {
        bench.turn(|turn| traction_force(turn, DT));
    }
}

fn force_share(bench: &Bench) -> f64 {
    bench
        .state()
        .traction
        .induction
        .as_ref()
        .expect("the motors")
        .force_share
}

#[test]
fn the_force_follows_the_controller_by_steps() {
    let mut bench = drive_at(40.0, |_| {});
    bench.state_mut().controllers.integrated.effective = 1.0;
    steps(&mut bench, 1);
    // a fiftieth twelve times a second, four times faster driving
    let step = 0.02 * 12.0 * 4.0 * DT;
    assert!((force_share(&bench) - step).abs() < 1e-15);
    steps(&mut bench, 299);
    let state = bench.state();
    let traction = &state.traction;
    assert!((force_share(&bench) - 1.0).abs() < 0.01);
    assert!(traction.force > 100_000.0 && traction.motor_current > 0.0 && traction.total_current > 0.0);
    assert!(!state.air.brakes.electrodynamic.on);
    // slipping it goes off more than twice as fast, whatever is asked
    let share = force_share(&bench);
    bench.state_mut().body.wheels.slipping = true;
    steps(&mut bench, 1);
    assert!((share - force_share(&bench) - 0.02 * 12.0 * 10.0 * DT).abs() < 1e-12);
}

#[test]
fn without_power_the_drive_gives_nothing() {
    let mut bench = drive_at(40.0, |_| {});
    bench.state_mut().controllers.integrated.effective = 1.0;
    steps(&mut bench, 100);
    bench.state_mut().traction.main.line_breaker.closed = false;
    steps(&mut bench, 1);
    let traction = &bench.state().traction;
    for value in [
        traction.force,
        traction.motor_current,
        traction.total_current,
        traction.engine_power,
        traction.motor_moment,
        traction.wheel_moment,
        traction.wheel_force,
        force_share(&bench),
    ] {
        assert_eq!(value, 0.0);
    }
}

#[test]
fn a_flat_characteristic_asks_for_a_share_of_the_starting_force() {
    let mut bench = drive_at(100.0, |fiz| fiz.diesel_electric.flat = true);
    bench.state_mut().controllers.integrated.effective = 0.25;
    bench
        .state_mut()
        .traction
        .induction
        .as_mut()
        .expect("the motors")
        .state
        .full_force = 150.0;
    let mut share = || {
        bench.turn(|turn| {
            let Own {
                definition, state, ..
            } = turn.own();
            blend_brakes(definition, state)
        })
    };
    assert_eq!(share(), 0.5);
    bench.state_mut().controllers.integrated.effective = 0.75;
    let mut share = || {
        bench.turn(|turn| {
            let Own {
                definition, state, ..
            } = turn.own();
            blend_brakes(definition, state)
        })
    };
    assert_eq!(share(), 1.0);
}

#[test]
fn the_energy_of_the_brake_goes_to_the_resistors_as_the_wire_lets_it() {
    // driving, the share of the resistors runs down by 2 of itself a second, braking into the wire by 1
    let share_after = |effective: f64, brakes: bool, voltage: f64, share: f64| {
        let mut bench = drive_at(80.0, |_| {});
        let state = bench.state_mut();
        state.controllers.integrated.effective = effective;
        state.traction.engine_voltage = voltage;
        if brakes {
            state.air.brakes.distributor = asking_distributor(3.5);
            state.air.brakes.cylinder_pressure = 0.5;
        }
        for _ in 0..200 {
            bench.state_mut().traction.engine_voltage = voltage;
            steps(&mut bench, 1);
        }
        bench.state_mut().traction.resistor_share = share;
        steps(&mut bench, 1);
        let traction = &bench.state().traction;
        let line = traction
            .induction
            .as_ref()
            .expect("the motors")
            .state
            .line_current;
        let expected = line * (0.01 + min(0.99, 0.99 - traction.resistor_share));
        assert_eq!(traction.total_current, expected);
        assert_eq!(line < 0.0, brakes, "{line} A");
        traction.resistor_share
    };
    assert_eq!(share_after(1.0, false, 3000.0, 0.5), 0.5 * (1.0 - 2.0 * DT));
    assert_eq!(share_after(0.0, true, 3000.0, 0.5), 0.5 * (1.0 - DT));
    // over the highest voltage of the definition, 4000 V, by the voltage
    assert!((share_after(0.0, true, 4050.0, 0.5) - 0.007 * 150.0).abs() < 1e-12);
    assert_eq!(share_after(0.0, true, 4000.0, 0.9), 0.9 * (1.0 - 0.2 * DT));
}

#[test]
fn the_position_of_the_second_controller_sets_a_share_of_the_highest_speed() {
    let mut bench = Bench::running(|fiz| {
        motors(fiz);
        fiz.body.max_speed = 100.0;
        fiz.control.second_positions = 10;
        fiz.control.speed_control.delay = 0.45;
    });
    let mut hold = |position: i32, count: usize| {
        bench.state_mut().controllers.second = position;
        for _ in 0..count {
            bench.turn(|turn| {
                let Own {
                    definition, state, ..
                } = turn.own();
                speed_control(definition, state, 0.1);
            });
        }
        let control = &bench.state().controllers.speed_control;
        (control.speed, control.active)
    };
    // the step which sees the new position, and four before the delay is over
    assert_eq!(hold(5, 5), (0.0, false));
    assert_eq!(hold(5, 1), (50.0, true));
    // 7 of 10 in single precision is a little under 0.7
    assert_eq!(hold(7, 5), (50.0, true));
    assert_eq!(hold(7, 1), (69.0, true));
    assert_eq!(hold(0, 6), (0.0, false));
}

#[test]
fn a_controller_of_four_positions_sets_the_speed_by_the_time_it_is_held() {
    let mut bench = Bench::running(|fiz| {
        motors(fiz);
        fiz.control.second_positions = 4;
        fiz.control.speed_control.by_time = true;
        fiz.control.speed_control.delay = 0.45;
    });
    let mut hold = |position: i32, count: usize| {
        bench.state_mut().controllers.second = position;
        for _ in 0..count {
            bench.turn(|turn| {
                let Own {
                    definition, state, ..
                } = turn.own();
                speed_control(definition, state, 0.1);
            });
        }
        let control = &bench.state().controllers.speed_control;
        (control.new_speed, control.speed, control.active)
    };
    assert_eq!(hold(2, 1), (0.0, 0.0, false));
    // up by 10 at once, and then every six steps
    assert_eq!(hold(3, 1), (10.0, 0.0, false));
    assert_eq!(hold(3, 5), (10.0, 0.0, false));
    assert_eq!(hold(3, 1), (20.0, 0.0, false));
    // held from the middle position on; that it is on is told a step later
    assert_eq!(hold(2, 1), (20.0, 20.0, false));
    assert_eq!(hold(2, 1), (20.0, 20.0, true));
    assert_eq!(hold(1, 1), (10.0, 20.0, true));
    assert_eq!(hold(1, 60), (0.0, 20.0, true));
    assert_eq!(hold(4, 1), (140.0, 140.0, true));
    assert_eq!(hold(3, 1), (140.0, 140.0, true));
    assert_eq!(hold(0, 1), (0.0, 0.0, true));
    assert_eq!(hold(0, 1), (0.0, 0.0, false));
}

/// Whether the brake is on after what `change` did, from off and from on.
fn brakes_by(split: bool, change: impl Fn(&mut VehicleState)) -> (bool, bool) {
    let mut bench = drive_at(40.0, |fiz| {
        fiz.brakes.dynamic.split_from_pneumatic = split;
        fiz.doors.permit_needed = true;
    });
    change(bench.state_mut());
    let mut from = |on: bool| {
        bench.state_mut().air.brakes.electrodynamic.on = on;
        brakes(bench.definition(), bench.state())
    };
    (from(false), from(true))
}

#[test]
fn the_brake_comes_on_by_the_doors_the_air_and_the_levers() {
    let (off, on, stays) = ((false, false), (true, true), (false, true));
    assert_eq!(brakes_by(false, |_| {}), off);
    assert_eq!(
        brakes_by(false, |state| state.doors.sides[Side::Left].closed = false),
        on
    );
    assert_eq!(
        brakes_by(false, |state| state.doors.sides[Side::Right].open_permit = true),
        on
    );
    // the train brake with some air in the cylinders already, and on from then on
    let train_brake = |state: &mut VehicleState| state.air.brakes.distributor = asking_distributor(3.5);
    assert_eq!(brakes_by(false, train_brake), stays);
    let with_air = |state: &mut VehicleState| {
        train_brake(state);
        state.air.brakes.cylinder_pressure = 0.3;
    };
    assert_eq!(brakes_by(false, with_air), on);
    // the lever of the shunt mode
    assert_eq!(brakes_by(false, |state| state.controllers.analog = 0.03), on);
    assert_eq!(brakes_by(false, |state| state.controllers.analog = 0.015), stays);
    let shunting = |state: &mut VehicleState| {
        state.controllers.analog = 0.03;
        state.controllers.shunt_mode_allowed = true;
    };
    assert_eq!(brakes_by(false, shunting), off);
    // its own lever, over the speed it works at, 5 km/h
    let lever = |state: &mut VehicleState| state.air.brakes.electrodynamic.controller = 0.1;
    assert_eq!((brakes_by(true, lever), brakes_by(false, lever)), (on, off));
    let slow = |state: &mut VehicleState| {
        lever(state);
        state.body.speed = 4.0;
    };
    assert_eq!(brakes_by(true, slow), off);
}

/// The share of the brake with the train brake fully on.
fn share_of_brake(bench: &mut Bench) -> (f64, f64) {
    bench.state_mut().air.brakes.distributor = asking_distributor(3.5);
    bench.state_mut().air.brakes.cylinder_pressure = 0.5;
    let share = bench.turn(|turn| {
        let Own {
            definition, state, ..
        } = turn.own();
        blend_brakes(definition, state)
    });
    let motor = bench.state().traction.induction.as_ref().expect("the motors");
    (share, motor.state.force_demand)
}

#[test]
fn the_share_of_the_brake_goes_by_the_pressure_the_distributor_would_give() {
    let asked = asking_distributor(3.5).electrodynamic_pressure();
    assert!(asked > 1.0);
    let part = (asked / 3.8).min(1.0);
    assert_eq!(share_of_brake(&mut drive_at(40.0, |_| {})), (-part, -part));
    // half gone half way between the speeds it works at
    let (share, demand) = share_of_brake(&mut drive_at(7.5, |_| {}));
    assert!((share + 0.5 * part).abs() < 1e-12 && demand == -part);
    // the air brakes alone: with no gain of the pressure, or with an inverter out
    let gainless = |fiz: &mut FizDef| fiz.induction.braking.cylinder_pressure_gain = 0.0;
    assert_eq!(share_of_brake(&mut drive_at(40.0, gainless)), (0.0, 0.0));
    let mut bench = drive_at(40.0, |_| {});
    bench
        .state_mut()
        .traction
        .induction
        .as_mut()
        .expect("the motors")
        .inverters[0]
        .active = false;
    assert_eq!(share_of_brake(&mut bench), (0.0, 0.0));
    // the lever of its own takes over where it asks for more
    let mut bench = drive_at(40.0, |fiz| fiz.brakes.dynamic.split_from_pneumatic = true);
    bench.state_mut().air.brakes.electrodynamic.controller = 1.0;
    assert_eq!(share_of_brake(&mut bench), (-1.0, -1.0));
}

#[test]
fn the_motors_brake_against_the_way_the_vehicle_goes() {
    for speed in [60.0, -60.0] {
        let mut bench = drive_at(speed, |_| {});
        bench.state_mut().air.brakes.distributor = asking_distributor(3.5);
        bench.state_mut().air.brakes.cylinder_pressure = 0.5;
        steps(&mut bench, 200);
        assert!(bench.state().air.brakes.electrodynamic.on);
        let force = bench.state().traction.force;
        assert!(
            force * speed < 0.0 && force.abs() > 50_000.0,
            "{force} N at {speed} km/h"
        );
    }
}
