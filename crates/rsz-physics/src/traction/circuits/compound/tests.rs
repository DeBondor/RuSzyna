// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_st43.cpp
//! The circuit by itself. The numbers of the locomotive are read from the definition the original proposes for it.
use std::sync::Arc;

use super::*;
use crate::definition::VehicleDefinition;
use crate::traction::circuits::groups::{MAX_GROUPS, MotorGroupsInputs, MotorGroupsState, motor_of};
use crate::traction::circuits::testing::{approx, proposed};

/// The angular speed of a motor at the speed \[km/h\].
fn omega(speed: f64) -> f64 {
    speed / 3.6 / (1.055 / 2.0) * 4.6
}

fn circuit(definition: &Arc<VehicleDefinition>) -> &fiz::CompoundCircuit {
    match &definition.fiz.diesel_electric.circuit {
        Some(fiz::Circuit::Compound(circuit)) => circuit,
        other => panic!("{other:?}"),
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_groups_on_the_generator_are_those_of_the_physics_model() {
    let Some(definition) = proposed("st43_v1", "st43") else {
        return;
    };
    let config = circuit(&definition);
    // the currents of the separate and the shunt winding, the speed, the stage; then what the model (its main circuit,
    // steady) gives: the current of the first group, the voltage and the moment of the first motor. The motors of the
    // wheelsets turn 1 % faster each than the one before. The file rounds the constants of the curves, so the tolerance is
    // that of the rounding
    for (field_current, shunt_current, speed, stage, current, voltage, moment) in [
        (18.4, 1.95, 20.0, 0, 890.58, 527.484, 4231.8),
        (23.0, 3.3, 45.0, 0, 502.47, 875.008, 1874.1),
        (20.0, 3.1, 60.0, 3, 724.11, 760.392, 1732.1),
        (26.0, 3.4, 100.0, 3, 501.38, 910.253, 870.7),
        (15.0, 2.5, 30.0, 1, 689.25, 600.195, 2579.7),
        (15.0, 2.5, 30.0, 2, 765.04, 540.881, 2553.6),
    ] {
        let generator = CompoundGeneratorState {
            field_current,
            shunt_current,
            temperature: 75.0,
        };
        let source = GeneratorSource {
            config: &config.generator,
            generator: &generator,
            rpm: 1080.0,
        };
        let mut state = MotorGroupsState {
            temperatures: [90.0; 8],
            ..MotorGroupsState::default()
        };
        let input = MotorGroupsInputs {
            omega: std::array::from_fn(|k| {
                if k < 6 {
                    omega(speed) * (1.0 + 0.01 * k as f64)
                } else {
                    0.0
                }
            }),
            closed: [true, true, true, false],
            stage,
            dt: 1e9, // steady: no inductance
            ..MotorGroupsInputs::default()
        };
        let motor = motor_of(&config.motors.motor);
        let result = state.update(&config.motors.groups, &motor, &input, &source);
        approx(state.currents[0], current, 0.001);
        approx(result.voltage, voltage, 0.001);
        approx(result.moments[0], moment, 0.002);
        // the second motor of the group turns faster, so it takes more of the voltage
        assert!(state.slip_voltages[0] > 0.0 && !state.slipping);
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn a_wheelset_spinning_picks_its_slip_relay_up() {
    let Some(definition) = proposed("st43_v1", "st43") else {
        return;
    };
    let config = circuit(&definition);
    let generator = CompoundGeneratorState {
        field_current: 20.0,
        shunt_current: 2.0,
        temperature: 75.0,
    };
    let source = GeneratorSource {
        config: &config.generator,
        generator: &generator,
        rpm: 1080.0,
    };
    let motor = motor_of(&config.motors.motor);
    let mut input = MotorGroupsInputs {
        omega: [omega(20.0); 8],
        closed: [true, true, true, false],
        dt: 0.01,
        ..MotorGroupsInputs::default()
    };
    let mut state = MotorGroupsState::default();
    for _ in 0..300 {
        state.update(&config.motors.groups, &motor, &input, &source);
    }
    assert!(!state.slipping);
    // the first wheelset runs away: its motor, in series with the fourth one, takes the voltage of the group
    input.omega[0] *= 1.6;
    for _ in 0..100 {
        state.update(&config.motors.groups, &motor, &input, &source);
    }
    assert!(state.slip_voltages[0] > 45.0 && state.slipping);
    assert!(state.slip_voltages[1] < 5.0);
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_generator_bends_its_voltage_down_to_the_short_circuit() {
    let Some(definition) = proposed("st43_v1", "st43") else {
        return;
    };
    let config = &circuit(&definition).generator;
    // the separate winding at its most when warm, 23.6 A, the shunt one at what the voltage gives it (book, fig. 3-7)
    let mut generator = CompoundGeneratorState {
        field_current: 23.6,
        shunt_current: 3.7,
        temperature: 75.0,
    };
    approx(generator.terminal_voltage(config, 1080.0, 0.0), 987.0, 0.03);
    let shorted = (0..150)
        .map(|step| 3000.0 + 10.0 * f64::from(step))
        .find(|current| {
            generator.shunt_current = max(generator.terminal_voltage(config, 1080.0, *current), 0.0) / 266.76;
            generator.terminal_voltage(config, 1080.0, *current) <= 0.0
        });
    approx(shorted.expect("a short circuit"), 3880.0, 0.02);
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_vehicles_own_protection_takes_the_excitation_off_as_long_as_it_acts() {
    let Some(definition) = proposed("st43_v1", "st43") else {
        return;
    };
    let config = circuit(&definition);
    let mut state = CompoundState::default();
    let mut input = GroupedInputs {
        position: 10,
        contactors: true,
        engine_revolutions: 452.0 / 60.0,
        dt: 0.01,
        ..GroupedInputs::default()
    };
    state.step(config, &input);
    assert!(state.shared.excited);
    input.excitation_cut = true;
    state.step(config, &input);
    // the protection holds the cut itself: the emergency contactor doesn't pick up for it
    assert!(!state.shared.excited && !state.shared.is_idle_forced());
    input.excitation_cut = false;
    state.step(config, &input);
    assert!(state.shared.excited);
}

/// The relays of the ST43.
fn relays() -> fiz::RheostatWeakening {
    fiz::RheostatWeakening {
        drop_current: 2500.0,
        drop_delay: 2.5,
        ..Default::default()
    }
}

#[test]
fn the_relays_take_the_first_stage_out_at_once_and_the_next_ones_after_their_delay() {
    const STEP: f64 = 0.01;
    let config = relays();
    let mut state = FieldWeakeningState::default();
    let mut input = WeakeningInputs {
        generator_current: 1000.0,
        stage_contacts: [true, true, true, false],
        block_contact: true,
        allowed: true,
        stages: 3,
        dt: STEP,
    };
    for _ in 0..3 {
        state.update(&config, &input);
    }
    assert_eq!(state.stage, 3);
    // the current of the generator over DropCurrent
    input.generator_current = 2600.0;
    let mut out = [0.0; 3];
    let mut time = 0.0;
    while state.stage > 0 && time < 10.0 {
        let before = state.stage;
        state.update(&config, &input);
        time += STEP;
        if state.stage < before {
            out[state.stage as usize] = time;
        }
    }
    approx(out[2], FIRST_DROP_DELAY, 0.25);
    approx(out[1] - out[2], 2.5, 0.01);
    approx(out[0] - out[1], 2.5, 0.01);
    // under DropCurrent but over the return current: the switch closed, a stage taken out stays out
    input.generator_current = 0.5 * (2500.0 + RETURN_SHARE * 2500.0);
    for _ in 0..100 {
        state.update(&config, &input);
    }
    assert!(state.stage == 0 && state.held);
    // back under the return current: they stay out until the switches of the regulator let them in again
    input.generator_current = 2000.0;
    input.stage_contacts = [false; MAX_STAGES];
    state.update(&config, &input);
    assert!(state.stage == 0 && !state.held);
    input.stage_contacts = [true, false, false, false];
    state.update(&config, &input);
    state.update(&config, &input);
    assert_eq!(state.stage, 1);
    // the excitation off, they all go out
    input.allowed = false;
    state.update(&config, &input);
    assert_eq!(state, FieldWeakeningState::default());
}

fn regulator() -> fiz::FieldRegulator {
    fiz::FieldRegulator {
        steps: vec![0.0, 1.0, 3.0, 7.0, 15.0],
        travel_time: 4.0,
        ..Default::default()
    }
}

#[test]
fn the_regulator_goes_by_the_rack_against_its_schedule() {
    let config = regulator();
    let still = RegulatorInputs {
        rack: 0.5,
        schedule: 0.5,
        regulating: true,
        towards_minimum: false,
        slipping: false,
        dt: 0.1,
    };
    let from = |saved, input: RegulatorInputs| regulate(&config, saved, &input);
    // not moved yet: at the least excitation
    assert_eq!(from(0.0, RegulatorInputs { ..still }), 5.0);
    // the engine underloaded by the whole band: a plate a second towards the most excitation
    approx(from(5.0, RegulatorInputs { rack: 0.2, ..still }), 4.9, 1e-12);
    // and only as far as the pilot valve opens
    let opening = (0.1 - config.rack_dead_band) / config.rack_band;
    approx(
        from(3.0, RegulatorInputs { rack: 0.6, ..still }),
        3.0 + 0.1 * opening,
        1e-12,
    );
    // within its dead band it stays
    assert_eq!(from(3.0, RegulatorInputs { rack: 0.507, ..still }), 3.0);
    // the boost protection, and faster the slip relay, drive it to the least excitation
    approx(
        from(
            3.0,
            RegulatorInputs {
                rack: 0.0,
                towards_minimum: true,
                ..still
            },
        ),
        3.1,
        1e-12,
    );
    approx(
        from(
            3.0,
            RegulatorInputs {
                rack: 0.0,
                slipping: true,
                ..still
            },
        ),
        3.16,
        1e-12,
    );
    approx(
        from(
            3.0,
            RegulatorInputs {
                rack: 0.0,
                regulating: false,
                ..still
            },
        ),
        3.1,
        1e-12,
    );
    // between two contacts the resistance goes from the one to the other
    for (contact, resistance) in [
        (0.0, 15.0),
        (1.0, 0.0),
        (2.5, 2.0),
        (4.25, 9.0),
        (5.0, 15.0),
        (9.0, 15.0),
    ] {
        assert_eq!(rheostat(&config, contact), resistance);
    }
}

#[test]
fn the_groups_without_blowers_or_out_of_the_circuit_keep_their_contactors_open() {
    assert_eq!(MAX_GROUPS, 4);
    let config = fiz::CompoundCircuit {
        generator: fiz::CompoundGenerator {
            emf_saturation: 900.0,
            emf_knee: 12.0,
            field_resistance: 5.0,
            field_time: 0.5,
            armature_resistance: 0.01,
            ..Default::default()
        },
        regulator: regulator(),
        weakening: relays(),
        motors: fiz::GroupedMotors {
            motor: fiz::SeriesMotor {
                flux_saturation: 5.0,
                flux_knee: 300.0,
                resistance: 0.05,
                rated_speed: 600.0,
                rated_current: 800.0,
                ..Default::default()
            },
            groups: fiz::MotorGroups {
                groups: 2,
                in_series: 2,
                ..Default::default()
            },
            ..Default::default()
        },
    };
    let mut state = CompoundState::default();
    let input = GroupedInputs {
        position: 3,
        contactors: true,
        engine_revolutions: 15.0,
        groups_out: [false, true, false, false],
        dt: 0.01,
        ..GroupedInputs::default()
    };
    for _ in 0..200 {
        state.step(&config, &input);
    }
    let currents = state.shared.groups.currents;
    assert!(currents[0] > 100.0 && currents[1] == 0.0, "{currents:?}");
    assert_eq!(state.shared.last.current, currents[0]);
    assert!(state.shared.last.moments[0] > 0.0 && state.shared.last.moments[1] <= 0.0);
    // the shaft carries what the generator gives and its losses
    assert!(state.shared.shaft_power > state.shared.last.current * state.shared.last.voltage);
}
