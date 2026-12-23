// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::num::testing::{approx, approx_eps};

/// A four-axle electric locomotive of 5.6 MW, 300 kN, 160 km/h; the figures are made up.
fn config() -> InductionMotorConfig {
    InductionMotorConfig {
        winding: Winding {
            current_per_slip: 120.0,
            max_slip_frequency: 3.0,
            pole_pairs: 2.0,
            volts_per_hertz: 25.0,
            torque_per_current: 45.0,
            field_current_ratio: 1.8,
        },
        converter: Converter {
            max_link_voltage: 2200.0,
            braking_link_voltage: 2400.0,
            voltage_drop: 20.0,
            no_load_current: 15.0,
            volts_per_hertz: 25.0,
            braking_volts_per_hertz: 25.0,
        },
        traction: Traction {
            starting_force: 300.0,
            force_drop_per_speed: 0.3,
            max_power: 5600.0,
            max_current: 4000.0,
        },
        braking: Braking {
            max_force: 180.0,
            max_power: 5000.0,
            off_speed: 4.0,
            full_speed: 12.0,
            ..Braking::default()
        },
        inverter_count: 4,
        ..InductionMotorConfig::default()
    }
}

const RATIO: f64 = 5.0;
const DIAMETER: f64 = 1.2;

fn at(speed: f64) -> DriveInput {
    DriveInput {
        voltage: 3300.0,
        braking: false,
        velocity: speed / 3.6,
        speed: speed.abs(),
        direction: 1.0,
        direction_active: 1.0,
        turns: speed / 3.6 / (PI * DIAMETER) * RATIO,
        gear_ratio: RATIO,
        transmission_efficiency: 0.98,
        powered_axles: 4,
        wheel_diameter: DIAMETER,
        genset_power_limit: None,
    }
}

/// The drive settled at the share, at the speed \[km/h\].
fn settled(config: &InductionMotorConfig, share: f64, input: &DriveInput) -> (InductionMotor, DriveOutput) {
    let mut motor = InductionMotor::new(config);
    let mut output = DriveOutput::default();
    for _ in 0..1000 {
        motor.follow(config, share, share < 0.0, false, 0.01);
        output = motor.update(config, input);
    }
    (motor, output)
}

#[test]
fn at_a_low_speed_the_starting_force_at_a_high_one_the_power() {
    let config = config();
    let (motor, output) = settled(&config, 1.0, &at(20.0));
    approx_eps(motor.force_share, 1.0, 1e-6);
    // 300 kN less 0.3 for each km/h, times the efficiency of the gear
    approx_eps(output.force, 0.98 * 294.0e3, 1e-3);
    assert!(output.engine_power > 0.0 && motor.state.line_current > 15.0);
    let (motor, output) = settled(&config, 1.0, &at(140.0));
    approx_eps(output.force, 0.98 * 5600.0e3 * 3.6 / 140.0, 1e-3);
    approx_eps(motor.state.mechanical_power, 5600.0, 1e-2);
    // on the genset no more than it gives
    let genset = DriveInput {
        genset_power_limit: Some(1000.0),
        ..at(140.0)
    };
    approx_eps(
        settled(&config, 1.0, &genset).1.force,
        0.98 * 1000.0e3 * 3.6 / 140.0,
        1e-3,
    );
}

#[test]
fn braking_the_force_is_against_the_movement() {
    let config = config();
    let braking = |speed| DriveInput {
        braking: true,
        ..at(speed)
    };
    let (motor, output) = settled(&config, -1.0, &braking(80.0));
    approx_eps(output.force, -0.98 * 180.0e3, 1e-3);
    assert!(motor.state.line_current < 0.0);
    // the other way
    approx_eps(
        settled(&config, -1.0, &braking(-80.0)).1.force,
        0.98 * 180.0e3,
        1e-3,
    );
    approx(config.braking.fade(8.0), 0.5);
    assert_eq!((config.braking.fade(2.0), config.braking.fade(50.0)), (0.0, 1.0));
}

#[test]
fn half_the_share_gives_half_the_force_and_more_by_the_logarithm() {
    let mut config = config();
    let force = |config: &InductionMotorConfig, share| settled(config, share, &at(20.0)).1.force;
    let full = force(&config, 1.0);
    approx_eps(force(&config, 0.5), 0.5 * full, 1e-3);
    config.log_force = true;
    approx_eps(force(&config, 1.0), full, 1e-3);
    approx_eps(force(&config, 0.5), full * 3.0_f64.ln() / 5.0_f64.ln(), 1e-3);
    let braking = DriveInput {
        braking: true,
        ..at(80.0)
    };
    let half = settled(&config, -0.5, &braking).1.force;
    approx_eps(half, -0.98 * 180.0e3 * 3.0_f64.ln() / 5.0_f64.ln(), 1e-3);
}

#[test]
fn the_share_goes_to_what_is_asked_faster_braking_and_at_once_slipping() {
    let config = config();
    let mut motor = InductionMotor::new(&config);
    motor.follow(&config, 1.0, false, false, 0.01);
    approx(motor.force_share, 0.02 * 12.0 * 4.0 * 0.01);
    motor.force_share = 0.0;
    motor.follow(&config, -1.0, true, false, 0.01);
    approx(motor.force_share, -0.02 * 12.0 * 5.0 * 0.01);
    motor.force_share = 1.0;
    motor.follow(&config, 1.0, false, true, 0.01);
    approx(motor.force_share, 1.0 - 0.02 * 12.0 * 10.0 * 0.01);
}

#[test]
fn an_inverter_that_fails_takes_its_part_of_the_force() {
    let config = config();
    let input = at(20.0);
    let (mut motor, output) = settled(&config, 1.0, &input);
    motor.inverters[0].fails_driving = true;
    motor.update(&config, &input);
    assert!(motor.inverters[0].error && !motor.inverters[0].active);
    assert_eq!(motor.active_inverters(), 3);
    motor.follow(&config, 1.0, false, false, 0.01);
    approx(motor.inverter_ratio, 0.75);
    approx_eps(motor.update(&config, &input).force, 0.75 * output.force, 1e-3);
    // none left: no force at once
    for inverter in &mut motor.inverters {
        inverter.switched_on = false;
    }
    motor.update(&config, &input);
    motor.follow(&config, 1.0, false, false, 0.01);
    assert_eq!(motor.force_share, 0.0);
    assert_eq!(motor.update(&config, &input).force, 0.0);
    motor.switch_off();
    assert_eq!(motor.state, DriveState::default());
}

#[test]
fn a_drive_without_inverters_gives_nothing_and_stays_a_number() {
    let config = InductionMotorConfig {
        inverter_count: 0,
        ..config()
    };
    let (motor, output) = settled(&config, 1.0, &at(20.0));
    assert_eq!((motor.inverter_ratio, output.force), (0.0, 0.0));
    let many = InductionMotorConfig {
        inverter_count: u32::MAX,
        ..config
    };
    assert_eq!(InductionMotor::new(&many).inverters.len(), 255);
}

#[test]
fn the_tables() {
    assert_eq!(interpolate(&[], 3.0), 0.0);
    assert_eq!(interpolate(&[(1.0, 5.0)], 3.0), 5.0);
    let table = [(0.0, 0.0), (10.0, 100.0), (20.0, 150.0)];
    for (at, value) in [
        (5.0, 50.0),
        (10.0, 100.0),
        (15.0, 125.0),
        (30.0, 200.0),
        (-1.0, -10.0),
    ] {
        approx(interpolate(&table, at), value);
    }
    let powered = InductionMotorConfig {
        max_power_table: table.to_vec(),
        ..config()
    };
    approx(powered.max_power(15.0), 125.0);
    approx(config().max_power(15.0), 5600.0);

    let rows = [
        SwitchingRow {
            supply: 0.0,
            switching: 400.0,
        },
        SwitchingRow {
            supply: 10.0,
            switching: 800.0,
        },
        SwitchingRow::default(),
    ];
    approx(switching_at(&rows[..2], 5.0), 600.0);
    approx(switching_at(&rows[..2], 10.0), 800.0);
    // past the last two rows their line goes on
    approx(switching_at(&rows[..2], 12.0), 880.0);
    // to an empty row, as the original has behind a full table, it falls
    approx(switching_at(&rows, 10.5), 800.0 - 0.5 * 800.0);
    approx(switching_at(&rows[..0], 10.5), 0.0);
}

#[test]
fn the_inverters_sound_at_the_supply_frequency_of_the_traction_or_of_the_brake() {
    let row = |switching| SwitchingRow {
        supply: 0.0,
        switching,
    };
    let far = |switching| SwitchingRow {
        supply: 1000.0,
        switching,
    };
    let config = InductionMotorConfig {
        switching: vec![row(500.0), far(500.0)],
        braking_switching: vec![row(900.0), far(900.0)],
        ..config()
    };
    approx(settled(&config, 1.0, &at(50.0)).0.switching_frequency, 500.0);
    let braking = DriveInput {
        braking: true,
        ..at(50.0)
    };
    approx(settled(&config, -1.0, &braking).0.switching_frequency, 900.0);
    // no current, no sound
    assert_eq!(settled(&config, 0.0, &at(50.0)).0.switching_frequency, 0.0);
}
