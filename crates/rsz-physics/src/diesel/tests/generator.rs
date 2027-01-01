// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_sm31.cpp, tests/unit/dieselelectric.h
//! The generator of a diesel-electric by its characteristic, against the model of the SM31.

use rsz_vehicle_def::fiz::MotorCurve;

use super::bench::{Bench, Fiz, SM31_BOOK, balance_points, generator_table, near, sm31_generator};
use crate::diesel::electric;
use crate::diesel::generator::{
    self, Balance, BalanceInput, GeneratorInput, balance_current, motor_moment, table_voltage,
};
use crate::diesel::rows;
use crate::diesel::state::GeneratorState;

const WHEEL: f64 = 1.1;
const RATIO: f64 = 75.0 / 16.0;

/// A motor of the SM31 at a stage of its field shunting.
fn motor(stage: usize) -> MotorCurve {
    let (mfi, m_isat, fi, isat) = [
        (16.568, 56.7, 939.0, 13.678),
        (15.887, 108.6, 1726.0, 27.348),
        (14.592, 147.2, 2149.0, 40.360),
    ][stage];
    MotorCurve {
        mfi,
        m_isat,
        fi,
        isat,
        ..MotorCurve::default()
    }
}

/// The angular speed of its motors at a speed \[km/h\].
fn omega(speed: f64) -> f64 {
    speed / 3.6 / (WHEEL / 2.0) * RATIO
}

fn balance(table: &[(f64, f64)], stage: usize, motor_omega: f64) -> Balance {
    balance_current(&BalanceInput {
        table,
        voltage_scale: 1.0,
        motor: &motor(stage),
        motors: 6,
        motor_resistance: 0.0275 * 6.0,
        brush_drop: generator::BRUSH_DROP,
        efficiency: 0.975,
        motor_omega,
        series_motor: None,
        field_share: 1.0,
    })
}

#[test]
fn the_moment_of_a_motor_is_the_inverse_of_its_current() {
    let bench = Bench::new(&Fiz::of(SM31_BOOK), 0.0);
    for moment in [50.0, 500.0, 900.0, 3000.0, 6000.0] {
        // all the motors at the stage of shunting 0
        let current = electric::motor_current(bench.definition(), bench.state(), moment) / 6.0;
        near(motor_moment(&motor(0), current), moment, 1e-9);
    }
}

#[test]
fn the_voltage_of_the_table_is_linear_between_its_points_and_held_past_its_ends() {
    let table = [(0.0, 100.0), (100.0, 80.0), (200.0, 40.0)];
    for (current, voltage) in [
        (-5.0, 100.0),
        (0.0, 100.0),
        (50.0, 90.0),
        (150.0, 60.0),
        (300.0, 40.0),
    ] {
        near(table_voltage(&table, current), voltage, 1e-12);
    }
    assert_eq!(table_voltage(&[], 50.0), 0.0);
}

#[test]
fn the_balance_of_the_circuit_gives_the_force_of_the_solver_of_the_model() {
    let points = balance_points();
    assert_eq!(points.len(), 220);
    for point in points {
        let table = generator_table(point[0] as i32);
        let result = balance(&table, point[2] as usize, omega(point[1]));
        let force = 6.0 * result.motor_moment * RATIO / (WHEEL / 2.0);
        near(force, point[4], 0.01);
        near(result.current, point[3], 0.01);
    }
}

#[test]
fn rolling_back_against_the_reverser_the_motors_take_no_less_current_than_standing() {
    let table = generator_table(6);
    let forward = balance(&table, 0, omega(5.0)).current;
    let standing = balance(&table, 0, 0.0).current;
    let back = balance(&table, 0, -omega(5.0)).current;
    assert!(
        forward < standing && standing <= back,
        "{forward} {standing} {back}"
    );
}

#[test]
fn there_is_no_balance_without_motors_voltage_or_a_table() {
    let table = generator_table(11);
    let input = BalanceInput {
        table: &table,
        voltage_scale: 1.0,
        motor: &motor(0),
        motors: 6,
        motor_resistance: 0.165,
        brush_drop: 2.0,
        efficiency: 0.975,
        motor_omega: 10.0,
        series_motor: None,
        field_share: 1.0,
    };
    assert!(balance_current(&input).current > 0.0);
    for none in [
        BalanceInput { motors: 0, ..input },
        BalanceInput {
            voltage_scale: 0.0,
            ..input
        },
        BalanceInput { table: &[], ..input },
    ] {
        assert_eq!(balance_current(&none), Balance::default());
    }
}

#[test]
fn the_table_reads_as_written_each_voltage_at_no_current_that_of_the_position() {
    let bench = Bench::new(&sm31_generator(), 0.0);
    let definition = bench.definition();
    let config = &definition.fiz.diesel_electric.generator;
    assert!(generator::has_tables(config));
    assert!(config.curves[0].is_empty() && config.curves[1].is_empty());
    for (position, table) in (0..).zip(&config.curves).take(12).skip(2) {
        assert_eq!(table[0].0, 0.0);
        near(table[0].1, rows::normal(definition, position).max_voltage, 0.01);
        assert!(table.is_sorted_by(|one, next| one.0 <= next.0));
    }
    // none of the keys: the winding resistance of the motors, no lag, no regulator
    assert_eq!(config.motor_circuit_resistance, 0.0);
    near(generator::motor_resistance(config, 6), 6.0 * 0.0275, 1e-12);
    assert_eq!(config.excitation_time, 0.0);
    assert_eq!(config.load_regulator_time, 0.0);
    let plain = Bench::new(&Fiz::of(SM31_BOOK), 0.0);
    assert!(!generator::has_tables(
        &plain.definition().fiz.diesel_electric.generator
    ));
}

/// The generator of the SM31 with its exciter and load regulator, at a position with its motors standing.
fn input(position: i32, motor: &MotorCurve) -> GeneratorInput<'_> {
    GeneratorInput {
        position,
        circuit_closed: true,
        engine_speed_ratio: 1.0,
        excited: true,
        towards_minimum: false,
        emergency: false,
        shunted: false,
        field_share: 1.0,
        at_set_speed: true,
        speed_shortfall: 0.0,
        set_power: 811.0,
        motor,
        motors: 6,
        motor_resistance: 0.165,
        efficiency: 0.975,
        motor_omega: 0.0,
        dt: 0.01,
    }
}

#[test]
fn the_field_lags_behind_the_exciter_and_dies_out_without_it() {
    let bench = Bench::new(&super::bench::sm31_regulated(), 0.0);
    let config = &bench.definition().fiz.diesel_electric.generator;
    let motor = motor(0);
    let mut state = GeneratorState::default();
    let mut currents = Vec::new();
    for _ in 0..600 {
        currents.push(state.update(config, &input(11, &motor)).current);
    }
    // it hasn't built up a tenth of a second after the exciter is switched on
    assert!(
        currents[0] < 1000.0 && currents[10] < 2700.0,
        "{} {}",
        currents[0],
        currents[10]
    );
    assert!(currents[599] > 3000.0);
    assert!(currents.is_sorted());
    // the excitation taken away: the current dies out in a few seconds
    let cut = GeneratorInput {
        excited: false,
        ..input(11, &motor)
    };
    for _ in 0..500 {
        state.update(config, &cut);
    }
    assert!(state.current < 100.0, "{}", state.current);
}

#[test]
fn shunting_the_motors_keeps_the_voltage_of_the_generator() {
    let lagging = super::bench::sm31_regulated().engine(&[("GenFieldTime", "0.8")]);
    let bench = Bench::new(&lagging, 0.0);
    let config = &bench.definition().fiz.diesel_electric.generator;
    let motor = motor(0);
    let mut state = GeneratorState::default();
    for _ in 0..600 {
        state.update(config, &input(11, &motor));
    }
    let shunted = GeneratorInput {
        shunted: true,
        ..input(11, &motor)
    };
    // the same table before and after: the field goes on as it would have
    let mut other = state.clone();
    other.update(config, &input(11, &motor));
    state.update(config, &shunted);
    assert!(state.shunted);
    assert_eq!(state.field, other.field);
    // at a position without a table it has nothing to go on from
    let none = |shunted| GeneratorInput {
        shunted,
        excited: false,
        ..input(0, &motor)
    };
    state.field = 0.5;
    state.update(config, &none(true));
    assert!(state.field < 0.1, "{}", state.field);
    state.field = 0.5;
    state.update(config, &none(true));
    assert!(state.field > 0.4, "{}", state.field);
    state.update(config, &none(false));
    assert!(state.field < 0.1, "{}", state.field);
}

#[test]
fn no_position_of_the_controller_breaks_the_generator() {
    let bench = Bench::new(&super::bench::sm31_regulated(), 0.0);
    let config = &bench.definition().fiz.diesel_electric.generator;
    let motor = motor(0);
    let mut state = GeneratorState::default();
    for position in [-1, 33, i32::MIN, i32::MAX] {
        assert_eq!(state.update(config, &input(position, &motor)), Balance::default());
    }
}

#[test]
fn rows_of_the_tables_out_of_range_are_left_out() {
    let mut rows: Vec<String> = super::bench::generator_points()
        .iter()
        .map(|point| format!("{} {} {}", point.0, point.1, point.2))
        .collect();
    rows.push("40 100.0 500.0".to_owned());
    rows.push("-1 100.0 500.0".to_owned());
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    let fiz = super::bench::sm31_driven()
        .table("DEGenUI", "END-DGU", &rows)
        .table(
            "DEGenUIEmergency",
            "END-DGUE",
            &["2 0.0 113.0", "2 400.0 33.0", "99 10.0 10.0"],
        )
        .table(
            "DieselFullLoad",
            "END-DFL",
            &[
                "496 9405 6970 666",
                "1000 8934 6490 1146",
                "0 9000 6000 0",
                "700 -1 6000 0",
            ],
        );
    let definition = fiz.build();
    let config = &definition.fiz.diesel_electric;
    assert_eq!(config.generator.curves[11].len(), generator_table(11).len());
    assert!(generator::has_emergency_tables(&config.generator));
    assert_eq!(config.generator.emergency_curves[2].len(), 2);
    assert_eq!(config.governor.full_load.len(), 2);
}
