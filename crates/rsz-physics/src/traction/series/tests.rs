// SPDX-License-Identifier: MPL-2.0
//! The motors of [`series_motors`], by the balance of the voltages of their circuit.

use rsz_vehicle_def::fiz::FizDef;

use super::*;
use crate::traction::tests::bench::{Bench, asking_distributor};

const DT: f64 = 0.01;

/// The voltage a current needs through a resistance and so many motors in series, at their revolutions, on the full field.
fn balance(current: f64, resistance: f64, motors: f64, revolutions: f64) -> f64 {
    let flux = current.abs() / (current.abs() + 200.0) - 0.04;
    current * (resistance + motors * 0.1) + motors * 160.0 * flux * revolutions
}

/// The motors on a position of the camshaft.
fn on_position(position: i32, change: impl FnOnce(&mut FizDef)) -> Bench {
    let mut bench = Bench::running(change);
    bench.state_mut().controllers.main_actual = position;
    bench
}

fn current_at(bench: &mut Bench, revolutions: f64, voltage: f64) -> f64 {
    bench.turn(|turn| current(turn, revolutions, voltage))
}

#[track_caller]
fn near(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-9 * expected.abs().max(1.0),
        "{actual} is not {expected}"
    );
}

#[test]
fn the_current_balances_the_voltages_of_the_circuit() {
    // the resistors of the position, 0.2 ohm of the circuit; four motors in series, or two of them in each of two branches
    for (position, resistance, motors) in [(1, 10.2, 4.0), (2, 0.2, 4.0), (3, 0.2, 2.0)] {
        let mut bench = on_position(position, |_| {});
        for revolutions in [0.0, 2.0, 10.0, 25.0] {
            for voltage in [3000.0_f64, -3000.0] {
                // the revolutions go with the voltage, which has the direction in it
                let turning = revolutions * voltage.signum();
                let current = current_at(&mut bench, turning, voltage);
                near(balance(current, resistance, motors, turning), voltage);
                assert_eq!(bench.state().traction.motor_current, current);
            }
        }
        assert_eq!(bench.state().traction.resistors_on, position == 1);
    }
    let mut bench = on_position(1, |_| {});
    near(current_at(&mut bench, 0.0, 3000.0), 3000.0 / 10.6);
}

#[test]
fn without_a_closed_circuit_there_is_no_current() {
    let mut bench = on_position(2, |_| {});
    bench.state_mut().traction.main.contactors.closed = false;
    assert_eq!(current_at(&mut bench, 5.0, 3000.0), 0.0);
    bench.state_mut().traction.main.contactors.closed = true;
    bench.state_mut().traction.main.line_breaker.closed = false;
    assert_eq!(current_at(&mut bench, 5.0, 3000.0), 0.0);
    bench.state_mut().traction.main.line_breaker.closed = true;
    // the motors taken off by the second camshaft
    bench.state_mut().controllers.second_actual = 255;
    assert_eq!(current_at(&mut bench, 5.0, 3000.0), 0.0);
    bench.state_mut().controllers.second_actual = 0;
    assert!(current_at(&mut bench, 5.0, 3000.0) > 100.0);
    // a position without branches
    bench.state_mut().controllers.main_actual = 0;
    assert_eq!(current_at(&mut bench, 5.0, 3000.0), 0.0);
}

#[test]
fn the_power_goes_by_the_current_of_the_step_before_and_one_motor_too_many() {
    let mut bench = on_position(1, |_| {});
    bench.state_mut().traction.total_current = -100.0;
    current_at(&mut bench, 5.0, -3000.0);
    assert_eq!(bench.state().traction.engine_power, 100.0 * 5.0 * 3000.0 / 1000.0);
}

#[test]
fn an_emu_on_its_low_setting_shunts_the_field_with_the_motors_in_series() {
    let mut bench = on_position(3, |fiz| {
        fiz.body.kind = TrainKind::Emu;
        fiz.control.shunt_in_series = true;
        fiz.series.resistors[3].resistance = 5.0;
    });
    for (setting, resistance, motors, branches) in [(200, 0.2, 4.0, 1.0), (300, 5.2, 2.0, 2.0)] {
        let traction = &mut bench.state_mut().traction;
        traction.min_current = setting;
        traction.revolutions = 10.0;
        traction.engine_voltage = 3000.0;
        bench.turn(|turn| traction_force(turn, DT));
        let traction = &bench.state().traction;
        near(balance(traction.motor_current, resistance, motors, 10.0), 3000.0);
        assert_eq!(traction.total_current, traction.motor_current * branches);
    }
}

#[test]
fn an_et22_changing_the_connection_of_its_motors_has_a_branch_out() {
    let mut bench = on_position(3, |fiz| {
        fiz.body.kind = TrainKind::Et22;
        fiz.series.resistors[3].resistance = 5.0;
    });
    let mut moment = |waits: bool| {
        let state = bench.state_mut();
        state.controllers.waits_on_first = waits;
        state.traction.engine_voltage = 3000.0;
        bench.turn(|turn| traction_force(turn, DT));
        let state = bench.state();
        near(
            balance(
                state.traction.motor_current,
                if waits { 2.7 } else { 5.2 },
                2.0,
                0.0,
            ),
            3000.0,
        );
        let whole = momentum(bench.definition(), state, state.traction.motor_current);
        state.traction.motor_moment / whole
    };
    assert_eq!(moment(false), 1.0);
    near(moment(true), 2.0 / 3.0);
}

#[test]
fn the_force_goes_through_the_gears_to_the_rims() {
    let mut bench = on_position(3, |_| {});
    bench.state_mut().traction.revolutions = 15.0;
    bench.state_mut().traction.engine_voltage = 3000.0;
    bench.turn(|turn| traction_force(turn, DT));
    let diameter = bench.definition().wheel_diameter();
    let traction = &bench.state().traction;
    let current = traction.motor_current;
    let moment = 24.0 * current * (current / (current + 250.0) - 0.05);
    near(traction.motor_moment, moment);
    near(traction.wheel_moment, moment * 4.0 * 0.98);
    near(traction.wheel_force, moment * 4.0 * 0.98 * 2.0 / diameter);
    near(traction.force, 4.0 * traction.wheel_force);
    assert_eq!(traction.total_current, 2.0 * current);
    assert!(traction.force > 10_000.0);
    // with half of the motors out half the force
    let force = traction.force;
    let state = bench.state_mut();
    state.controllers.disconnector.powered_axles = 2;
    state.traction.engine_voltage = 3000.0;
    bench.turn(|turn| traction_force(turn, DT));
    near(bench.state().traction.force, 0.5 * force);
}

#[test]
fn the_stage_of_the_field_comes_from_the_camshaft_where_that_has_a_say() {
    let mut bench = on_position(3, |fiz| fiz.control.second_in_main = true);
    let moment = |bench: &Bench| momentum(bench.definition(), bench.state(), 250.0);
    // 255 leaves it to the second controller
    assert_eq!(moment(&bench), 24.0 * 250.0 * 0.45);
    bench.state_mut().controllers.second_actual = 1;
    assert_eq!(moment(&bench), 18.0 * 250.0 * 0.45);
    let mut bench = on_position(3, |fiz| {
        fiz.control.second_in_main = true;
        fiz.series.resistors[3].shunt_stage = 1;
    });
    assert_eq!(moment(&bench), 18.0 * 250.0 * 0.45);
    bench.state_mut().controllers.main_actual = 2;
    assert_eq!(moment(&bench), 24.0 * 250.0 * 0.45);
    let definition = bench.definition();
    assert_eq!(
        momentum_excited(definition, -100.0, 250.0, 0),
        -24.0 * 100.0 * 0.45
    );
    // no field left by the residual flux of the curve
    assert_eq!(momentum_excited(definition, -100.0, 1.0, 0), 0.0);
}

#[test]
fn the_halves_of_an_et42_share_the_voltage_on_the_high_setting() {
    let mut bench = on_position(1, |fiz| fiz.body.kind = TrainKind::Et42);
    for (threshold, voltage) in [(400, 3000.0), (600, 1500.0)] {
        let traction = &mut bench.state_mut().traction;
        traction.max_current = threshold;
        traction.engine_voltage = 3000.0;
        bench.turn(|turn| traction_force(turn, DT));
        near(bench.state().traction.motor_current, voltage / 10.6);
        assert_eq!(bench.state().traction.engine_voltage, 3000.0);
    }
}

/// A brake switched by hand, on position 1, at some revolutions.
fn braked_by_hand(kind: TrainKind) -> Bench {
    let mut bench = on_position(1, |fiz| {
        fiz.body.kind = kind;
        fiz.brakes.dynamic.kind = DynamicBrakeKind::Switch;
    });
    bench.state_mut().air.brakes.electrodynamic.on = true;
    bench
}

#[test]
fn an_et42_brakes_on_its_starting_resistors_until_the_overload_relay_trips() {
    let mut bench = braked_by_hand(TrainKind::Et42);
    for (revolutions, trips) in [(10.0, false), (25.0, true)] {
        bench.state_mut().traction.revolutions = revolutions;
        bench.turn(|turn| traction_force(turn, DT));
        let traction = &bench.state().traction;
        near(traction.motor_current, -160.0 * revolutions / 10.3);
        assert_eq!(traction.total_current, 2.0 * traction.motor_current);
        assert!(traction.force < 0.0);
        assert_eq!(traction.fuse_blown, trips);
    }
}

#[test]
fn the_air_brake_takes_the_switched_one_off() {
    for (cylinder, pipe, brakes) in [(2.0, 3.6, true), (2.1, 5.0, false), (0.0, 3.5, false)] {
        let mut bench = braked_by_hand(TrainKind::Et42);
        let state = bench.state_mut();
        state.air.brakes.cylinder_pressure = cylinder;
        state.air.brake_pipe.pressure = pipe;
        state.traction.total_current = -10.0;
        assert_eq!(
            current_at(&mut bench, 10.0, 3000.0) < 0.0,
            brakes,
            "{cylinder} and {pipe} bar"
        );
        assert_eq!(bench.state().traction.total_current < 0.0, brakes);
    }
    // no other locomotive has the circuit for it: it only takes the current off
    let mut bench = braked_by_hand(TrainKind::default());
    assert_eq!(current_at(&mut bench, 10.0, 3000.0), 0.0);
}

#[test]
fn the_automatic_brake_comes_on_by_the_distributor_and_goes_off_by_the_cylinders() {
    let mut bench = on_position(1, |fiz| fiz.brakes.dynamic.kind = DynamicBrakeKind::Automatic);
    let mut after = |asks: bool, cylinder: f64, excitation: f64, powered: bool| {
        let state = bench.state_mut();
        state.air.brakes.distributor = asking_distributor(if asks { 3.5 } else { 5.0 });
        state.air.brakes.cylinder_pressure = cylinder;
        state.traction.brake_excitation = excitation;
        state.electrics.low_voltage.power_110v = powered;
        bench.turn(|turn| {
            let Own {
                definition, state, ..
            } = turn.own();
            update_dynamic_brake_flag(definition, state);
        });
        bench.state().air.brakes.electrodynamic.on
    };
    // it waits for some air in the cylinders
    assert!(!after(true, 0.2, 0.0, true));
    assert!(after(true, 0.3, 0.0, true));
    // the air let out again, it stays, also with the excitation not down yet
    assert!(after(true, 0.0, 100.0, true));
    assert!(after(false, 0.0, 1.0, true));
    assert!(!after(false, 0.0, 0.9, true));
    assert!(after(true, 0.3, 0.0, true));
    // the independent brake, or the low voltage gone
    assert!(!after(true, 2.2, 100.0, true));
    assert!(after(true, 0.3, 0.0, true));
    assert!(!after(true, 0.3, 0.0, false));
}

#[test]
fn a_unit_brakes_with_its_motors_as_long_as_they_are_excited() {
    let mut bench = on_position(1, |fiz| {
        fiz.body.kind = TrainKind::Emu;
        fiz.brakes.dynamic.kind = DynamicBrakeKind::Automatic;
    });
    for (excitation, active, works, on) in [
        (60.0, false, true, false),
        (61.0, false, true, true),
        (0.0, true, true, true),
        (61.0, true, false, false),
    ] {
        let state = bench.state_mut();
        state.traction.brake_excitation = excitation;
        state.traction.tuhex.active = active;
        state.air.brakes.electrodynamic.unit_works = works;
        current_at(&mut bench, 10.0, 3000.0);
        assert_eq!(bench.state().air.brakes.electrodynamic.on, on, "{excitation} A");
    }
}

/// A locomotive with the automatic brake on at 100 A of excitation, on resistors of 5 ohm.
fn excited(change: impl FnOnce(&mut FizDef)) -> Bench {
    let mut bench = on_position(1, |fiz| {
        fiz.brakes.dynamic.kind = DynamicBrakeKind::Automatic;
        fiz.brakes.dynamic.resistance1 = 5.0;
        fiz.brakes.dynamic.resistance2 = 3.0;
        change(fiz);
    });
    let state = bench.state_mut();
    state.air.brakes.distributor = asking_distributor(3.5);
    state.air.brakes.cylinder_pressure = 0.5;
    state.air.brakes.electrodynamic.on = true;
    state.air.brakes.electrodynamic.resistance = 5.0;
    state.traction.brake_excitation = 100.0;
    state.traction.tuhex.sum = 300.0;
    bench
}

#[test]
fn the_motors_with_an_excitation_of_their_own_are_generators_on_the_braking_resistor() {
    let mut bench = excited(|_| {});
    bench.state_mut().traction.revolutions = 10.0;
    bench.turn(|turn| traction_force(turn, DT));
    let traction = &bench.state().traction;
    let current = -160.0 * (100.0 / 300.0 - 0.04) * 10.0 * 2.0 / 5.0;
    near(traction.motor_current, current);
    assert!(traction.resistors_on);
    // the excitation up in the step already, and the moment by it
    near(traction.brake_excitation, 100.7);
    near(traction.motor_moment, 24.0 * current * (100.7 / 350.7 - 0.05));
    assert_eq!(traction.total_current, 2.0 * current);
    // not without the line breaker, which feeds the excitation
    bench.state_mut().traction.main.line_breaker.closed = false;
    assert_eq!(current_at(&mut bench, 10.0, 3000.0), 0.0);
}

/// The excitation after a step of the regulator, from an excitation and a current of the motors.
fn regulated(bench: &mut Bench, excitation: f64, current: f64) -> f64 {
    let state = bench.state_mut();
    state.traction.brake_excitation = excitation;
    state.traction.motor_current = current;
    state.air.brakes.electrodynamic.on = true;
    bench.turn(|turn| {
        let Own {
            definition, state, ..
        } = turn.own();
        regulate_dynamic_brake(definition, state, DT);
    });
    bench.state().traction.brake_excitation
}

#[test]
fn the_regulator_holds_the_sum_of_the_excitation_and_the_current() {
    let mut bench = excited(|_| {});
    near(regulated(&mut bench, 100.0, -50.0), 100.7);
    near(regulated(&mut bench, 300.0, -50.0), 295.0);
    // between the two it stays
    assert_eq!(regulated(&mut bench, 240.0, -50.0), 240.0);
    assert_eq!(regulated(&mut bench, 260.0, -50.0), 260.0);
    // from nothing to the least of it, and from the least to nothing
    assert_eq!(regulated(&mut bench, 0.0, -50.0), 60.0);
    assert!(bench.state().air.brakes.electrodynamic.on);
    assert_eq!(regulated(&mut bench, 64.0, -400.0), 0.0);
    assert!(!bench.state().air.brakes.electrodynamic.on);
    bench.state_mut().traction.tuhex.sum = 1000.0;
    assert_eq!(regulated(&mut bench, 399.9, -50.0), 400.0);
    // the train brake released
    bench.state_mut().air.brakes.distributor = asking_distributor(5.0);
    near(regulated(&mut bench, 200.0, -50.0), 195.0);
}

#[test]
fn a_unit_brakes_by_stages_with_its_resistors_changed_at_the_top() {
    let mut bench = excited(|fiz| {
        let tuhex = &mut fiz.series.tuhex;
        (tuhex.stages, tuhex.sum1, tuhex.sum2, tuhex.sum3) = (3, 300.0, 500.0, 700.0);
    });
    let mut at = |stage: i32, speed: f64, excitation: f64| {
        bench.state_mut().traction.tuhex.stage = stage;
        bench.state_mut().body.speed = speed;
        let excitation = regulated(&mut bench, excitation, -50.0);
        let state = bench.state();
        (
            state.traction.tuhex.sum,
            state.air.brakes.electrodynamic.resistance,
            excitation,
        )
    };
    assert_eq!(
        (at(1, 50.0, 100.0).0, at(2, 100.0, 100.0).0, at(3, 100.0, 100.0).0),
        (300.0, 500.0, 700.0)
    );
    // too fast for the higher stages
    assert_eq!(at(3, 100.1, 100.0).0, 300.0);
    // no stage, no brake
    near(at(0, 50.0, 100.0).2, 95.0);
    // at the top of the third one the field goes down to half before the other resistor comes in
    let (_, resistance, mut excitation) = at(3, 50.0, 397.0);
    assert_eq!((resistance, excitation), (5.0, 392.0));
    let mut steps = 1;
    loop {
        let (_, resistance, next) = at(3, 50.0, excitation);
        steps += 1;
        assert_eq!(resistance == 3.0, excitation < 200.0);
        if resistance == 3.0 {
            assert!(next > excitation);
            break;
        }
        near(next, excitation - 5.0);
        excitation = next;
        assert!(steps < 100);
    }
    assert_eq!(steps, 41);
}

#[test]
fn the_overload_relay_trips_after_half_the_delay_of_the_controller() {
    let mut bench = on_position(2, |fiz| fiz.control.delay = 0.5);
    let mut trips_after = |time: f64| {
        let traction = &mut bench.state_mut().traction;
        traction.overload_time = time;
        traction.fuse_blown = false;
        (1..100)
            .find(|_| {
                bench.state_mut().traction.engine_voltage = 3000.0;
                bench.turn(|turn| traction_force(turn, 0.1));
                bench.state().traction.fuse_blown
            })
            .expect("the relay trips")
    };
    assert_eq!(trips_after(0.0), 3);
    // the first overload of all: the time of the original starts from 1 s
    assert_eq!(
        trips_after(crate::traction::state::TractionState::default().overload_time),
        1
    );
    // under the threshold the time starts anew
    bench.state_mut().controllers.main_actual = 1;
    bench.state_mut().traction.overload_time = 0.2;
    bench.turn(|turn| traction_force(turn, 0.1));
    assert_eq!(bench.state().traction.overload_time, 0.0);
}

/// How the motors end which run so for a while: the breaker opened, the motors damaged.
fn end_of(bench: &mut Bench, revolutions: f64, steps: usize) -> (bool, bool) {
    for _ in 0..steps {
        current_at(bench, revolutions, 3000.0);
        let opened = !bench.state().traction.main.line_breaker.closed;
        let damaged = bench.state().body.damage.has(Damage::ENGINE);
        if opened || damaged {
            return (opened, damaged);
        }
    }
    (false, false)
}

#[test]
fn too_fast_or_with_too_much_current_the_motors_break_in_the_end() {
    // 10 % over the highest revolutions nothing happens yet, whatever the time
    let mut bench = on_position(1, |_| {});
    assert_eq!(end_of(&mut bench, 33.0, 5000), (false, false));
    assert!(bench.happened().is_empty());
    let ends = end_of(&mut bench, 60.0, 5000);
    assert!(ends.0 || ends.1);
    assert!(bench.happened().contains(&Event::OutOfTheOrdinary));
    // 5000 A at a standstill, over twice the threshold of the overload relay
    let mut bench = on_position(2, |_| {});
    assert_eq!(end_of(&mut bench, 0.0, 20_000), (false, true));
    // and a damaged motor opens the breaker soon, over a tenth of the threshold
    let mut bench = on_position(1, |_| {});
    bench.state_mut().body.damage.insert(Damage::ENGINE);
    for _ in 0..20_000 {
        current_at(&mut bench, 0.0, 3000.0);
    }
    assert!(!bench.state().traction.main.line_breaker.closed);
}
