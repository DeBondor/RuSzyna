// SPDX-License-Identifier: MPL-2.0
//! The simple drives, the voltage, the power and the fans of each kind.

use rsz_core::math;
use rsz_vehicle_def::fiz::FizDef;

use super::*;
use crate::traction::tests::bench::{Bench, collectors, series_motors};

const DT: f64 = 0.01;

const KINDS: [EngineKind; 9] = [
    EngineKind::None,
    EngineKind::ElectricSeriesMotor,
    EngineKind::DieselEngine,
    EngineKind::SteamEngine,
    EngineKind::WheelsDriven,
    EngineKind::Dumb,
    EngineKind::DieselElectric,
    EngineKind::ElectricInductionMotor,
    EngineKind::Main,
];

/// An engine of no detail on the second of four positions, going forwards.
fn dumb() -> Bench {
    let mut bench = Bench::new(|fiz| {
        fiz.engine.kind = EngineKind::Dumb;
        fiz.engine.max_force = 100_000.0;
        fiz.body.power = 1000.0;
        fiz.control.main_positions = 4;
    });
    let state = bench.state_mut();
    state.traction.main.line_breaker.closed = true;
    state.cab.active = 1;
    state.controllers.direction = 1;
    state.controllers.direction_absolute = 1;
    state.controllers.main = 2;
    bench
}

#[test]
fn a_dumb_engine_gives_its_share_of_the_force_or_of_the_power() {
    let mut bench = dumb();
    let mut force = |speed: f64, change: fn(&mut VehicleState)| {
        let state = bench.state_mut();
        state.body.velocity = speed / 3.6;
        state.body.speed = speed.abs();
        change(state);
        bench.turn(|turn| traction_force(turn, DT))
    };
    let share = 2.0 / 4.01;
    assert_eq!(force(0.0, |_| {}), 100_000.0 * share);
    // the most of the force up to 36 km/h, then of the power
    assert_eq!(force(18.0, |_| {}), 100_000.0 * share);
    assert_eq!(force(72.0, |_| {}), 50_000.0 * share);
    assert_eq!(
        force(-72.0, |state| state.controllers.direction_absolute = -1),
        -50_000.0 * share
    );
    assert_eq!(force(0.0, |state| state.cab.active = 0), 0.0);
    assert_eq!(force(0.0, |state| state.cab.active = 1), -100_000.0 * share);
    assert_eq!(
        force(0.0, |state| state.traction.main.line_breaker.closed = false),
        0.0
    );
    // the power doesn't ask for the breaker
    assert_eq!(bench.state().traction.engine_power, 1000.0 * share);
    // with the reverser in neutral no force is reckoned
    let mut bench = dumb();
    bench.state_mut().controllers.direction = 0;
    assert_eq!(bench.turn(|turn| traction_force(turn, DT)), 0.0);
}

#[test]
fn the_computer_drives_a_road_vehicle_no_harder_than_a_driver_in_traffic() {
    // `test_car_following.cpp`: at full power for 5 s, held to so much \[m/s²\]; what is gained \[km/h\]
    let gain = |cap: f64, direction: i32| {
        let mut bench = dumb();
        let state = bench.state_mut();
        (state.controllers.direction, state.controllers.direction_absolute) = (direction, direction);
        state.body.mass.total = 18_000.0;
        state.security.acceleration_cap = cap;
        for _ in 0..500 {
            let force = bench.turn(|turn| traction_force(turn, DT));
            let body = &mut bench.state_mut().body;
            body.velocity += force / body.mass.total * DT;
            body.speed = (3.6 * body.velocity).abs();
        }
        3.6 * bench.state().body.velocity
    };
    assert!(gain(0.0, 1) > 15.0);
    for (direction, sign) in [(1, 1.0), (-1, -1.0)] {
        let held = sign * gain(0.5, direction);
        assert!((held - 9.0).abs() < 1e-9, "{held}");
    }
    // a limit it doesn't come to changes nothing, and the motors give what they gave
    assert_eq!(gain(100.0, 1), gain(0.0, 1));
    let mut bench = dumb();
    bench.state_mut().body.mass.total = 18_000.0;
    bench.state_mut().security.acceleration_cap = 0.5;
    assert_eq!(bench.turn(|turn| traction_force(turn, DT)), 9_000.0);
    assert!(bench.state().traction.force > 40_000.0);
}

#[test]
fn the_hands_push_the_crank_until_the_push_is_over() {
    let mut bench = Bench::new(|fiz| {
        fiz.engine.kind = EngineKind::WheelsDriven;
        fiz.engine.transmission.ratio = 4.0;
        fiz.body.power = 0.5;
        fiz.power.engine.kind = SourceKind::Internal;
        fiz.power.engine.details = SourceDetails::Internal(PowerKind::Bio);
        fiz.control.delay = 0.25;
    });
    let state = bench.state_mut();
    state.controllers.direction = 1;
    state.traction.pulse.force = 150.0;
    state.traction.pulse.count = 3;
    state.body.speed = 5.0;
    // the crank starts upright, and is pushed the way it goes down; over the dead centre the other way
    assert_eq!(bench.turn(|turn| traction_force(turn, 0.1)), 600.0);
    assert_eq!(bench.state().traction.engine_power, 600.0 * 6.0);
    bench.state_mut().traction.crank_angle = 4.0;
    assert!(math::sin(4.0) < 0.0);
    assert_eq!(bench.turn(|turn| traction_force(turn, 0.1)), -600.0);
    assert_eq!(bench.state().traction.pulse.force, 150.0);
    // the delay of the controller is over in the third step
    bench.turn(|turn| traction_force(turn, 0.1));
    let pulse = &bench.state().traction.pulse;
    assert_eq!((pulse.force, pulse.count), (0.0, 2));
    // and from then on every push lasts a step
    bench.state_mut().traction.pulse.force = 150.0;
    assert_eq!(bench.turn(|turn| traction_force(turn, 0.1)).abs(), 600.0);
    assert_eq!(bench.turn(|turn| traction_force(turn, 0.1)), 0.0);
}

#[test]
fn the_crank_goes_round() {
    let mut bench = dumb();
    bench.state_mut().body.wheels.revolutions = 10.0;
    bench.turn(|turn| traction_force(turn, DT));
    let revolutions = bench.state().traction.revolutions;
    assert_eq!(
        revolutions,
        10.0 * bench.definition().fiz.engine.transmission.ratio
    );
    bench.state_mut().traction.crank_angle = TWO_PI;
    bench.state_mut().body.wheels.revolutions = 10.0;
    bench.turn(|turn| traction_force(turn, DT));
    let angle = bench.state().traction.crank_angle;
    assert!((angle - (TWO_PI + revolutions * DT) % TWO_PI).abs() < 1e-12);
}

#[test]
fn the_direction_is_in_the_voltage_of_series_motors_only() {
    let mut bench = Bench::running(|_| {});
    let mut voltage = |cab: i32, direction: i32, absolute: i32, closed: bool| {
        let state = bench.state_mut();
        state.electrics.pantograph_circuit.supply_voltage = 3000.0;
        state.cab.active = cab;
        state.controllers.direction = direction;
        state.controllers.direction_absolute = absolute;
        state.traction.main.line_breaker.closed = closed;
        bench.turn(|turn| update_engine_voltage(turn, DT));
        bench.state().traction.engine_voltage
    };
    assert_eq!(voltage(1, 1, 1, true), 3000.0);
    // from the rear cab forwards is backwards
    assert_eq!(voltage(-1, 1, -1, true), -3000.0);
    // without a cab the reverser is that of the vehicle, set by the train
    assert_eq!(voltage(0, 1, -1, true), 3000.0);
    assert_eq!(voltage(1, 0, 0, true), 0.0);
    assert_eq!(voltage(1, 1, 1, false), 0.0);
    assert!((bench.state().traction.main.contactors.since_switch - 5.0 * DT).abs() < 1e-12);
    for (power, voltage) in [(1.0, 0.0), (1.1, 3000.0)] {
        let mut bench = Bench::running(|fiz| {
            fiz.engine.kind = EngineKind::ElectricInductionMotor;
            fiz.body.power = power;
        });
        bench.state_mut().electrics.pantograph_circuit.supply_voltage = 3000.0;
        bench.state_mut().controllers.direction = -1;
        bench.turn(|turn| update_engine_voltage(turn, DT));
        assert_eq!(bench.state().traction.engine_voltage, voltage);
    }
}

#[test]
fn each_kind_of_engine_closes_its_breaker_by_its_own_supply() {
    for kind in KINDS {
        let available = |ahead: bool, wire: f64, battery: bool| {
            let mut bench = Bench::new(|fiz| {
                series_motors(fiz);
                fiz.engine.kind = kind;
                fiz.control.starts.pantographs_require_line_breaker = ahead;
            });
            let electrics = &mut bench.state_mut().electrics;
            electrics.pantograph_circuit.supply_voltage = wire;
            electrics.low_voltage.power_24v = battery;
            electrics.low_voltage.power_110v = false;
            bench.turn(mains_power_available)
        };
        let expected = match kind {
            // half of the 3600 V of the source, or the low voltage where the breaker comes before the pantographs
            EngineKind::ElectricSeriesMotor | EngineKind::ElectricInductionMotor => {
                [true, false, true, false]
            }
            EngineKind::Dumb | EngineKind::DieselEngine | EngineKind::DieselElectric => {
                [false, true, true, false]
            }
            _ => [true; 4],
        };
        let found = [
            available(false, 1801.0, false),
            available(false, 1800.0, true),
            available(true, 0.0, true),
            available(true, 3000.0, false),
        ];
        assert_eq!(found, expected, "{kind:?}");
    }
}

/// The revolutions of the fans of the starting resistors after a step on the first position, from 10 a second.
fn fans(kind: ResistorFans, change: impl FnOnce(&mut VehicleState)) -> f64 {
    let mut bench = Bench::running(|fiz| {
        let series = &mut fiz.series;
        series.fans = kind;
        series.fan_max_revolutions = 20.0;
        series.fan_min_current = 60.0;
        series.fan_acceleration = 0.5;
        fiz.brakes.dynamic.kind = DynamicBrakeKind::Automatic;
    });
    let state = bench.state_mut();
    state.traction.resistor_fan_revolutions = 10.0;
    state.controllers.main_actual = 1;
    state.controllers.direction = 1;
    change(state);
    bench.turn(|turn| update_ventilators(turn, DT));
    bench.state().traction.resistor_fan_revolutions
}

#[test]
fn the_fans_of_the_resistors_run_by_hand_or_by_the_current() {
    let towards = |target: f64| 10.0 + (target - 10.0) * 0.5 * DT;
    let down = 10.0 * (1.0 - 0.5 * DT);
    assert_eq!(fans(ResistorFans::None, |_| {}), 10.0);
    assert_eq!(fans(ResistorFans::Manual, |_| {}), towards(20.0));
    assert_eq!(
        fans(ResistorFans::Manual, |state| state.controllers.main_actual = 2),
        down
    );
    assert_eq!(
        fans(ResistorFans::Manual, |state| state.controllers.direction = 0),
        down
    );
    let forced = |state: &mut VehicleState| {
        state.controllers.main_actual = 2;
        state.traction.resistor_fans_forced = true;
    };
    assert_eq!(fans(ResistorFans::Manual, forced), towards(20.0));
    assert_eq!(fans(ResistorFans::Automatic, forced), towards(20.0));
    // by the current against the lower threshold of 400 A, and under four times the least one also by that
    for (current, target) in [
        (300.0, 20.0 * 300.0 / 400.0),
        (120.0, 20.0 * 0.5 * 120.0 / 400.0),
        (900.0, 20.0 * 600.0 / 400.0),
    ] {
        let found = fans(ResistorFans::Automatic, |state: &mut VehicleState| {
            state.traction.motor_current = -current;
            state.traction.total_current = -current;
        });
        assert!((found - towards(target)).abs() < 1e-12, "{current} A: {found}");
    }
    assert_eq!(
        fans(ResistorFans::Automatic, |state| state.traction.total_current =
            60.0),
        down
    );
    // braking on them they go by the current alone
    let braking = |state: &mut VehicleState| {
        state.controllers.main_actual = 2;
        state.air.brakes.electrodynamic.on = true;
        state.traction.motor_current = -100.0;
    };
    assert_eq!(fans(ResistorFans::Automatic, braking), towards(5.0));
    // without the main circuit they run down
    assert_eq!(
        fans(ResistorFans::Manual, |state| state
            .traction
            .main
            .line_breaker
            .closed = false),
        down
    );
}

#[test]
fn the_fans_of_the_radiators_stop_the_faster_the_faster_they_turn() {
    let mut bench = Bench::running(|fiz| fiz.engine.kind = EngineKind::DieselEngine);
    let mut after = |fan: f32, target: f32, running: bool| {
        let state = bench.state_mut();
        state.traction.main.line_breaker.closed = running;
        let heat = &mut state.diesel.heat;
        (heat.fan, heat.fan_target) = (fan, target);
        (heat.auxiliary_fan, heat.auxiliary_fan_target) = (target, fan);
        bench.turn(|turn| update_ventilators(turn, DT));
        let heat = &bench.state().diesel.heat;
        (heat.fan, heat.auxiliary_fan)
    };
    // 50 a second up and 100 down
    assert_eq!(after(0.0, 200.0, true), (0.5, 199.0));
    assert_eq!(after(10.0, 11.0, true), (10.01, 10.99));
    assert_eq!(after(100.0, 50.0, false), (0.0, 25.0));
    // of a diesel-electric the blowers of its motors run along
    let mut bench = Bench::running(|fiz| fiz.engine.kind = EngineKind::DieselElectric);
    bench.state_mut().traction.revolutions = 10.0;
    bench.turn(|turn| update_ventilators(turn, DT));
    assert_eq!(bench.state().traction.resistor_fan_revolutions, 0.1);
}

#[test]
fn a_diesel_electric_takes_a_share_of_its_power_for_itself() {
    let row = |rpm: f64, power: f64| rsz_vehicle_def::fiz::GeneratorPosition {
        rpm,
        power,
        ..Default::default()
    };
    let mut bench = Bench::running(|fiz| {
        fiz.engine.kind = EngineKind::DieselElectric;
        fiz.diesel_electric.positions = vec![
            row(600.0, 0.0),
            row(600.0, 100.0),
            row(800.0, 500.0),
            row(1000.0, 1000.0),
        ];
    });
    bench.state_mut().traction.revolutions = 1000.0 / 60.0;
    bench.state_mut().traction.engine_power = 200.0;
    let ratio = diesel::rows::engine_rpm_ratio(bench.definition(), bench.state());
    bench.turn(add_own_losses);
    assert_eq!(bench.state().traction.engine_power, 200.0 + ratio * 0.15 * 1000.0);
    assert!(ratio > 0.5);
}

#[test]
fn the_contactors_close_on_the_first_position_without_a_circuit_of_parts() {
    let bench = Bench::running(|fiz| fiz.engine.kind = EngineKind::DieselElectric);
    assert_eq!(line_contactors_position(bench.definition(), bench.state()), 1);
}

#[test]
fn a_vehicle_with_any_engine_and_nothing_but_the_kind_runs_on() {
    // a definition may leave everything out: no number which isn't one, whatever the driver does
    for kind in KINDS {
        for full in [false, true] {
            let mut bench = Bench::new(|fiz: &mut FizDef| {
                if full {
                    series_motors(fiz);
                } else {
                    collectors(fiz);
                    fiz.body.power = 100.0;
                }
                fiz.engine.kind = kind;
            });
            bench.rig.voltage = 3000.0;
            for main in 0..5 {
                let state = bench.state_mut();
                state.traction.main.line_breaker.closed = true;
                state.traction.main.contactors.closed = true;
                state.cab.active = 1;
                state.controllers.direction = 1;
                state.controllers.direction_absolute = 1;
                state.controllers.main = main;
                state.controllers.main_actual = main;
                state.controllers.second = main - 1;
                state.controllers.second_actual = main - 1;
                bench.rig.run(0.2);
                let traction = &bench.state().traction;
                for value in [
                    traction.force,
                    traction.motor_current,
                    traction.total_current,
                    traction.revolutions,
                ] {
                    assert!(value.is_finite(), "{kind:?} on {main}: {traction:?}");
                }
            }
        }
    }
}
