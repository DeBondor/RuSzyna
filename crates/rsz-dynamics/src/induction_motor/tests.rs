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
            ..Traction::default()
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
        limits: DriveLimits::default(),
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

#[test]
fn the_power_is_that_of_the_inverters_which_work() {
    // the pull request 1347 of the original
    let config = config();
    let mut motor = InductionMotor::new(&config);
    let run = |motor: &mut InductionMotor| {
        let mut output = DriveOutput::default();
        for _ in 0..1000 {
            motor.follow(&config, 1.0, false, false, 0.01);
            output = motor.update(&config, &at(60.0));
        }
        output
    };
    let whole = run(&mut motor);
    motor.inverters[0].switched_on = false;
    let three = run(&mut motor);
    approx_eps(three.engine_power / whole.engine_power, 0.75, 1e-6);
    approx_eps(three.force / whole.force, 0.75, 1e-6);
}

/// The drive braking in full with the losses of its brake counted or not, with a gear of this efficiency.
fn braking(losses: bool, efficiency: f64, speed: f64) -> (InductionMotor, DriveOutput) {
    let mut config = config();
    config.braking.losses = losses;
    // the constants of a motor whose shaft gets 0.95 of what it takes, with the torque it had
    config.winding.torque_per_current = 0.95 * 2.0 * 25.0 / (2.0 * PI);
    config.winding.current_per_slip = 120.0 * 45.0 / config.winding.torque_per_current;
    let input = DriveInput {
        braking: true,
        transmission_efficiency: efficiency,
        ..at(speed)
    };
    settled(&config, -1.0, &input)
}

#[test]
fn with_the_losses_of_the_brake_counted_the_wheels_get_its_whole_force() {
    for speed in [40.0, 140.0] {
        // under the limit of the force and under that of the power
        let ((lossless, whole), (geared, same)) = (braking(true, 1.0, speed), braking(true, 0.9, speed));
        approx_eps(same.force, whole.force, 0.002);
        // what the wheels give and the gear loses doesn't come to the motors
        approx_eps(geared.state.torque, 0.9 * lossless.state.torque, 0.002);
        let wheels = (whole.force * speed / 3.6).abs() * 0.001;
        let returned = -(lossless.state.line_current - 15.0) * 3300.0 * 0.001;
        assert!(
            returned > 0.5 * wheels && returned < wheels,
            "{returned} of {wheels} kW"
        );
        assert!(-geared.state.line_current < -lossless.state.line_current);
        // without the key the gear takes its part off the brake, and the current is that of the formula of the driving
        let (plain, output) = braking(false, 0.9, speed);
        approx_eps(output.force, 0.9 * whole.force, 0.002);
        let (state, axles) = (&plain.state, 4.0);
        let current =
            state.torque_current * axles * plain.inverter_ratio * state.voltage / (3300.0 - 20.0) + 15.0;
        assert_eq!(state.line_current, current);
        assert_eq!(state.efficiency, state.mechanical_power / state.electrical_power);
    }
}

#[test]
fn driving_the_losses_of_the_brake_change_nothing() {
    let mut counted = config();
    counted.braking.losses = true;
    assert_eq!(
        settled(&counted, 1.0, &at(40.0)),
        settled(&config(), 1.0, &at(40.0))
    );
}

#[test]
fn the_limits_of_some_vehicles_hold_the_drive() {
    let mut config = config();
    let with = |limits: DriveLimits, speed: f64| DriveInput { limits, ..at(speed) };
    // by the line current, and not under zero where the auxiliaries take it all
    let limits = DriveLimits {
        line_current: Some(200.0),
        never_negative: true,
        ..DriveLimits::default()
    };
    let (motor, _) = settled(&config, 1.0, &with(limits, 100.0));
    let expected = 0.001 * 3300.0 * (200.0 - 15.0) * (2.0 * PI) * 45.0 / 2.0 / 25.0;
    approx(motor.state.power_limit, expected);
    let none = DriveLimits {
        line_current: Some(0.0),
        ..limits
    };
    assert_eq!(settled(&config, 1.0, &with(none, 100.0)).1.force, 0.0);
    // the brake by what its resistors take, and by its level under the curve of the logarithm too
    let brake = DriveLimits {
        brake_power: Some(1200.0),
        ..DriveLimits::default()
    };
    let input = DriveInput {
        braking: true,
        ..with(brake, 100.0)
    };
    approx_eps(
        settled(&config, -1.0, &input).1.force,
        -0.98 * 1200.0e3 * 3.6 / 100.0,
        1e-3,
    );
    config.log_force = true;
    let level = DriveLimits {
        brake_level: Some(0.5),
        ..DriveLimits::default()
    };
    let input = DriveInput {
        braking: true,
        ..with(level, 40.0)
    };
    approx_eps(settled(&config, -0.5, &input).1.force, -0.98 * 90.0e3, 1e-3);
    // the power of a supply system over the table of it
    config.max_power_table = vec![(0.0, 5600.0), (160.0, 5600.0)];
    config.traction.system_max_power = 2000.0;
    assert_eq!(config.max_power(80.0), 2000.0);
}

#[test]
fn the_energy_goes_to_the_resistors_by_the_voltage() {
    let now = |voltage: f64| EnergyShare {
        voltage,
        max_voltage: 3600.0,
        on_genset: false,
        line_current: -500.0,
    };
    let settle = |braking: &Braking, now: EnergyShare| {
        (0..2000).fold(0.5, |share, _| braking.next_resistor_share(share, &now, 0.01))
    };
    let plain = Braking {
        max_power: 3000.0,
        ..Braking::default()
    };
    assert!(!plain.defines_energy_share());
    approx(plain.next_resistor_share(0.5, &now(3300.0), 0.01), 0.5 * 0.99);
    approx(plain.next_resistor_share(0.5, &now(3650.0), 0.01), 0.007 * 150.0);
    assert_eq!(plain.power_limit(1.0), 3000.0);

    let limited = Braking {
        resistor_max_power: Some(1200.0),
        ..plain
    };
    // all of it back under 96 % of the most voltage, half of it in the middle of the band, none at the most
    assert_eq!(settle(&limited, now(3400.0)), 0.0);
    approx_eps(settle(&limited, now(0.98 * 3600.0)), 0.5, 1e-6);
    assert_eq!(settle(&limited, now(3600.0)), 1.0);
    assert_eq!(
        (
            limited.power_limit(0.0),
            limited.power_limit(0.2),
            limited.power_limit(1.0)
        ),
        (3000.0, 3000.0, 1200.0)
    );
    assert_eq!(
        (
            limited.returned_current(-500.0, 1.0, false),
            limited.resistor_current(-500.0, 1.0, false)
        ),
        (0.0, 500.0)
    );
    assert_eq!(limited.resistor_current(-500.0, 0.0, false), 0.0);
    // on the genset nothing goes back, whatever the share was
    assert_eq!(
        limited.next_resistor_share(
            0.0,
            &EnergyShare {
                on_genset: true,
                ..now(3000.0)
            },
            0.01
        ),
        1.0
    );
    assert_eq!(limited.returned_current(-500.0, 0.0, true), 0.0);

    // no resistors: the brake gives way instead, and what it gives goes back
    let none = Braking {
        resistor_max_power: Some(0.0),
        ..plain
    };
    assert_eq!(
        (
            none.power_limit(0.0),
            none.power_limit(0.25),
            none.power_limit(1.0)
        ),
        (3000.0, 2250.0, 0.0)
    );
    assert_eq!(
        (
            none.returned_current(-500.0, 0.5, false),
            none.resistor_current(-500.0, 0.5, false)
        ),
        (-500.0, 0.0)
    );
}

#[test]
fn a_level_of_the_brake_is_a_share_of_its_most_force() {
    let levels = BrakeLevels {
        goods: 125.0,
        passenger: 0.0,
        rapid: 200.0,
    };
    assert!(levels.defined() && !BrakeLevels::default().defined());
    approx(levels.share(150.0, false, true), 125.0 / 150.0);
    assert_eq!(
        (
            levels.share(150.0, false, false),
            levels.share(150.0, true, false)
        ),
        (1.0, 1.0)
    );
}

#[test]
fn a_supply_system_is_picked_by_the_voltage() {
    let system = |number: i32, nominal: f64, least: f64, most: f64, trip: f64| SupplySystem {
        number,
        nominal_voltage: nominal,
        min_voltage: least,
        max_voltage: most,
        trip_voltage: trip,
        current_reserve: 0.0,
        drive: config(),
    };
    let systems = [
        system(1, 15000.0, 10500.0, 18500.0, 18700.0),
        system(2, 25000.0, 17500.0, 29500.0, 29700.0),
        system(3, 3000.0, 2000.0, 4200.0, 4400.0),
        system(4, 1500.0, 1000.0, 2000.0, 2200.0),
    ];
    let pick = |voltage| pick_supply_system(&systems, voltage);
    for (voltage, expected) in [
        (16500.0, Some(0)),
        (18000.0, Some(0)),
        (19000.0, Some(1)),
        (3300.0, Some(2)),
        (1700.0, Some(3)),
        (2000.0, Some(3)),
        (0.0, None),
        (8000.0, None),
        (29690.0, Some(1)),
        (29710.0, None),
    ] {
        assert_eq!(pick(voltage), expected, "{voltage} V");
    }
}

#[test]
fn the_motors_in_delta_give_the_force_of_the_star_at_less_voltage() {
    let star = config();
    let mut delta = config();
    delta.switch_to_delta();
    let root = 3.0_f64.sqrt();
    delta.converter.max_link_voltage /= root;
    let low = DriveInput {
        voltage: 3280.0 / root + 20.0,
        ..at(10.0)
    };
    let ((high, whole), (motor, same)) = (settled(&star, 1.0, &at(10.0)), settled(&delta, 1.0, &low));
    approx_eps(same.force, whole.force, 1e-9);
    approx_eps(
        motor.state.absolute_max_force,
        high.state.absolute_max_force,
        1e-9,
    );
    approx_eps(motor.state.torque_current, root * high.state.torque_current, 1e-9);
}
