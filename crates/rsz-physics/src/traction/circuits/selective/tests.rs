// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_st44.cpp
//! The excitation and the motors by themselves, with the figures `DEExcitation:` and `DEMotors:` have when they give none:
//! those of the ST44.
use super::super::branches::{branch_resistance, field_resistance, flux};
use super::*;
use crate::traction::circuits::testing::approx;

/// The motors at the speed \[km/h\], on wheels of 1.05 m through 68:15.
fn motors_at(speed: f64) -> [f64; 6] {
    [speed / 3.6 / 0.525 * 68.0 / 15.0; 6]
}

/// 3 s of the motors at an electromotive force of the generator of 340 V.
fn run(
    config: &fiz::BranchedMotors,
    state: &mut TractionCircuitState,
    closed: [bool; 6],
    omega: [f64; 6],
    steps: usize,
) {
    for _ in 0..steps {
        let input = BranchInputs {
            emf: 340.0,
            closed: &closed,
            omega: &omega,
            stage: 0,
            ambient: 20.0,
            dt: 0.01,
        };
        state.update(config, &input);
    }
}

#[test]
fn held_steady_the_selective_node_gives_the_setting_of_its_position() {
    let mut circuit = fiz::SelectiveCircuit::default();
    let setting = |circuit: &fiz::SelectiveCircuit, position, rpm, position_rpm, core| {
        super::setting(circuit, position, rpm, position_rpm, core)
    };
    approx(setting(&circuit, 15, 750.0, 750.0, 1.0), 574.2, 0.002);
    // with the core of the transmitter all in the setting is that without the regulating winding: 470 V
    approx(setting(&circuit, 15, 750.0, 750.0, 0.0), 470.0, 0.01);
    // the first positions go with the speed of the engine alone
    circuit.settings = vec![fiz::ExcitationSetting::default(); 2];
    circuit.settings[1].low_setting = 147.5;
    approx(
        setting(&circuit, 1, 380.0, 400.0, 0.0),
        147.5 * 380.0 / 400.0,
        1e-12,
    );
    for position in [-1, 0, 2, 33] {
        assert_eq!(setting(&circuit, position, 400.0, 400.0, 1.0), 0.0);
    }
}

#[test]
fn the_slipping_motor_takes_less_current_and_the_relay_of_its_bridge_picks_up() {
    let config = fiz::BranchedMotors {
        slip_relay_voltage: 2.7,
        ..Default::default()
    };
    let mut state = TractionCircuitState::default();
    let mut omega = motors_at(20.0);
    omega[0] *= 1.35;
    run(&config, &mut state, [true; 6], omega, 300);
    assert!(state.currents[0] < 0.8 * state.currents[1]);
    assert!(state.slipping);
    // the slip over, the relay drops out as the currents meet
    run(&config, &mut state, [true; 6], motors_at(20.0), 300);
    assert!(!state.slipping);
}

#[test]
fn on_five_motors_the_relay_of_the_pair_with_the_sixth_left_out_stays_down() {
    let config = fiz::BranchedMotors {
        slip_relay_voltage: 2.7,
        ..Default::default()
    };
    let mut state = TractionCircuitState::default();
    run(
        &config,
        &mut state,
        [true, true, true, true, true, false],
        motors_at(20.0),
        300,
    );
    assert!(state.currents[4] > 500.0);
    assert_eq!(state.currents[5], 0.0);
    assert!(!state.slipping);
}

#[test]
fn a_motor_run_away_from_the_generator_is_left_out_of_its_voltage() {
    let config = fiz::BranchedMotors::default();
    let mut state = TractionCircuitState::default();
    let mut omega = motors_at(20.0);
    run(&config, &mut state, [true; 6], omega, 300);
    assert!(state.currents.len() == 6 && state.currents[0] > 500.0);
    // the first wheelset spun up five times as fast: its motor's electromotive force over the voltage, its current none
    omega[0] *= 5.0;
    run(&config, &mut state, [true; 6], omega, 1);
    assert_eq!(state.currents[0], 0.0);
    let resistance = config.generator_resistance * (235.0 + state.generator_temperature) / (235.0 + 20.0);
    let voltage = 340.0 - config.generator_brush_drop - resistance * state.current;
    approx(state.voltage, voltage, 0.0005);
}

#[test]
fn an_open_branch_loses_its_current_through_its_arc_chute() {
    let config = fiz::BranchedMotors::default();
    let mut state = TractionCircuitState::default();
    run(&config, &mut state, [true; 6], motors_at(20.0), 300);
    let before = state.currents[0];
    run(&config, &mut state, [false; 6], motors_at(20.0), 1);
    approx(state.currents[0], before * (-0.5_f64).exp(), 1e-12);
    // nothing on it: the generator has the whole of its electromotive force
    assert_eq!(state.voltage, 340.0);
    run(&config, &mut state, [false; 6], motors_at(20.0), 20);
    assert_eq!((state.currents[0], state.current), (0.0, 0.0));
    // running light the motors only lose
    assert!(state.moments[0] < 0.0);
}

#[test]
fn a_shunt_given_by_its_resistance_goes_before_the_share_and_with_the_heat() {
    let mut config = fiz::BranchedMotors::default();
    approx(field_resistance(&config, 1, 15.0), 0.486 * 0.0105, 1e-12);
    config.shunt_resistance[1] = 0.01;
    approx(field_resistance(&config, 1, 15.0), 0.0105 * 0.01 / 0.0205, 1e-12);
    // the copper of the field warm, the shunt takes more of the current
    assert!(flux(&config, 500.0, 1, 100.0) < flux(&config, 500.0, 1, 15.0));
    assert!(branch_resistance(&config, 1, 100.0) > branch_resistance(&config, 1, 15.0));
    // past the last stage, that; the first one is the full field whatever the shunt
    assert_eq!(flux(&config, 500.0, 7, 15.0), flux(&config, 500.0, 2, 15.0));
    config.shunt_resistance[0] = 0.01;
    approx(field_resistance(&config, 0, 15.0), 0.0105, 1e-12);
}

/// The excitation on position 15 at 750 rpm with the generator at the voltage and the current.
fn excitation(voltage: f64, current: f64) -> ExcitationInputs {
    ExcitationInputs {
        position: 15,
        engine_rpm: 750.0,
        position_rpm: 750.0,
        voltage,
        current,
        excited: true,
        emergency: false,
        field_temperature: 20.0,
        rack: 0.0,
        set_rack: None,
        dt: 0.01,
    }
}

fn settle(circuit: &fiz::SelectiveCircuit, input: ExcitationInputs) -> SelectiveExcitationState {
    let mut state = SelectiveExcitationState::default();
    for _ in 0..12000 {
        state.update(circuit, &input);
    }
    state
}

#[test]
fn the_amplistat_goes_by_the_greatest_of_the_signals_of_its_node() {
    let circuit = fiz::SelectiveCircuit::default();
    let config = &circuit.excitation;
    let (r, c) = (config.current_ratio, config.slope);
    for (voltage, current, signal) in [
        (600.0, 100.0, 600.0),
        (100.0, 6500.0, r * 6500.0),
        (400.0, 4000.0, c * (400.0 + r * 4000.0)),
    ] {
        approx(
            settle(&circuit, excitation(voltage, current)).signal,
            signal,
            1e-12,
        );
    }
    // under the setting the output is at its most, over it at its least, in between by the gain
    let open = settle(&circuit, excitation(300.0, 0.0));
    approx(open.output, config.output_max, 1e-9);
    approx(
        settle(&circuit, excitation(700.0, 0.0)).output,
        config.output_min,
        1e-9,
    );
    let near = settle(&circuit, excitation(open.setting + 5.0, 0.0));
    approx(
        near.output,
        config.output_min + config.output_bias - 5.0 * config.gain,
        1e-6,
    );
    // the field settles at what the exciter gives over its resistances
    approx(
        open.exciter_voltage,
        config.field_resistance * open.field_current,
        1e-9,
    );
    approx(open.emf, generator_emf(config, open.field_current, 750.0), 1e-12);
    // with no excitation the demagnetising winding drives the field to nothing, not under it
    let off = settle(
        &circuit,
        ExcitationInputs {
            excited: false,
            ..excitation(0.0, 0.0)
        },
    );
    assert_eq!(off.field_current, 0.0);
    assert!(off.exciter_voltage < 0.0);
}

#[test]
fn the_emergency_excitation_leaves_the_amplistat_out() {
    let circuit = fiz::SelectiveCircuit::default();
    let emergency = |position| {
        let input = ExcitationInputs {
            position,
            emergency: true,
            ..excitation(900.0, 0.0)
        };
        settle(&circuit, input).output
    };
    for (position, output) in [(0, 0.0), (1, 1.0), (2, 1.0), (3, 4.6), (15, 4.6)] {
        approx(emergency(position), output, 1e-9);
    }
}

#[test]
fn the_load_regulator_moves_the_core_by_the_rack() {
    let circuit = fiz::SelectiveCircuit::default();
    let after_3_s = |rack, set_rack, position| {
        let mut state = SelectiveExcitationState {
            core: 0.5,
            ..SelectiveExcitationState::default()
        };
        let input = ExcitationInputs {
            position,
            rack,
            set_rack,
            ..excitation(400.0, 1000.0)
        };
        for _ in 0..150 {
            state.update(&circuit, &input);
        }
        state.core
    };
    // its whole stroke takes 6 s: over the rack set in, under it out, within its dead band still
    approx(after_3_s(0.9, Some(0.8), 8), 0.25, 1e-9);
    approx(after_3_s(0.7, Some(0.8), 8), 0.75, 1e-9);
    assert_eq!(after_3_s(0.805, Some(0.8), 8), 0.5);
    // with nothing to regulate by, or on the first positions, it goes out
    approx(after_3_s(0.9, None, 8), 0.75, 1e-9);
    approx(after_3_s(0.9, Some(0.8), 3), 0.75, 1e-9);
}

#[test]
fn the_power_of_a_position_is_its_own_on_part_of_the_motors() {
    let row = |power, emergency_power| fiz::ExcitationSetting {
        low_setting: 0.0,
        power,
        emergency_power,
    };
    let circuit = fiz::SelectiveCircuit {
        settings: vec![row(9.0, 9.0), row(100.0, 0.0), row(300.0, 200.0)],
        ..Default::default()
    };
    let power = |position| [false, true].map(|part| set_power(&circuit, position, part));
    assert_eq!(
        [0, 1, 2, 3].map(power),
        [[0.0; 2], [100.0; 2], [300.0, 200.0], [0.0; 2]]
    );
}

#[test]
fn the_shaft_carries_the_generator_its_losses_and_the_exciter() {
    let circuit = fiz::SelectiveCircuit::default();
    let mut state = SelectiveState::default();
    // standing still nothing turns
    assert_eq!(state.shaft_power(&circuit), 0.0);
    state.motors.emf = 500.0;
    state.motors.voltage = 480.0;
    state.motors.current = 2000.0;
    state.revolutions = 12.5;
    // 1 MW, the losses at 750 rpm and 500 V whole, 0.5 % of the power given
    approx(
        state.shaft_power_at(&circuit, 12.5),
        1e6 + 30000.0 + 0.005 * 960_000.0,
        1e-9,
    );
    state.excitation.exciter_voltage = 85.0;
    state.excitation.field_current = 100.0;
    approx(state.shaft_power(&circuit), 1_034_800.0 + 10_400.0, 1e-9);
}
