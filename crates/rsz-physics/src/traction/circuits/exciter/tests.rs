// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_sm41.cpp
//! The circuit by itself. The numbers of the locomotive are read from the definition the original proposes for it.
use super::super::shunting::standing_current;
use super::*;
use crate::traction::circuits::groups::MAX_GROUPS;
use crate::traction::circuits::testing::{approx, proposed};

const STEP: f64 = 0.01;
/// The positions of the controller are 0, S, X, 1a-1d, 2-6 and 7a-7i.
const POSITION_X: i32 = 2;
const POSITION_1A: i32 = 3;
const POSITION_1D: i32 = 6;
const POSITION_7G: i32 = 18;
const POSITION_7I: i32 = 20;

fn circuit() -> Option<fiz::ExciterCircuit> {
    match &proposed("sm41_v1", "sm41")?.fiz.diesel_electric.circuit {
        Some(fiz::Circuit::Exciter(circuit)) => Some((**circuit).clone()),
        other => panic!("{other:?}"),
    }
}

/// A circuit after a run: the windings of the motors and of the generator warm. The books give their currents for a
/// locomotive warmed up.
fn warm(temperature: f64) -> ExciterState {
    let mut state = ExciterState::default();
    state.shared.groups.temperatures = [temperature; 8];
    state.shared.groups.field_temperatures = [temperature; 8];
    state.generator.temperature = temperature;
    state
}

/// The motors turning as at the speed \[km/h\], those of the first bogie so much faster.
fn motors(speed: f64, faster: f64) -> [f64; 8] {
    std::array::from_fn(|motor| match motor {
        0..2 => (speed + faster) / 3.6 / 0.52 * 77.0 / 17.0,
        2..4 => speed / 3.6 / 0.52 * 77.0 / 17.0,
        _ => 0.0,
    })
}

/// The circuit alone on a position, the engine and the motors held at their speeds.
fn run(
    config: &fiz::ExciterCircuit,
    state: &mut ExciterState,
    position: i32,
    rpm: f64,
    omega: [f64; 8],
    seconds: f64,
) {
    run_without(config, state, position, rpm, omega, seconds, [false; MAX_GROUPS]);
}

fn run_without(
    config: &fiz::ExciterCircuit,
    state: &mut ExciterState,
    position: i32,
    rpm: f64,
    motor_omega: [f64; 8],
    seconds: f64,
    groups_out: [bool; MAX_GROUPS],
) {
    let input = ExciterCircuitInputs {
        shared: GroupedInputs {
            position,
            contactors: position > 0,
            engine_revolutions: rpm / 60.0,
            motor_omega,
            groups_out,
            dt: STEP,
            ..GroupedInputs::default()
        },
        battery_voltage: 26.0,
        manual_shunting: false,
        regulator_out: false,
    };
    for _ in 0..(seconds / STEP).round() as usize {
        state.step(config, &input);
    }
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_steps_of_the_positions_and_the_limits_are_those_of_the_file() {
    let Some(config) = circuit() else { return };
    assert_eq!(ExciterState::contactors_position(&config), POSITION_X);
    assert!(!step_of(&config.exciter, POSITION_X).excited);
    assert!(step_of(&config.exciter, POSITION_1A).excited);
    approx(standing_current(&config.shunting, false), 1441.3, 0.001);
    let mut state = ExciterState::default();
    assert_eq!(
        (state.engine_position(&config, 20), state.rack_limit(&config)),
        (20, 1.0)
    );
    state.shunting.running = true;
    state.one_group = true;
    assert_eq!(state.engine_position(&config, 20), POSITION_1D);
    assert_eq!(state.engine_position(&config, 4), 4);
    approx(state.rack_limit(&config), 0.6437, 1e-9);
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_top_of_the_voltage_is_510_v_at_760_a_with_13_a_in_the_separate_winding() {
    let Some(config) = circuit() else { return };
    // the test of the book at the continuous rating: the windings at 105 degrees. The piles let loose, as with the engine
    // too little loaded to fall to the revolutions of its position; at the 1100 rpm of 7i the tachogenerator gives the coil
    // its 4 A, so they stay
    let mut state = warm(105.0);
    state.excitation.stroke = 1.0;
    // the motors at the speed at which they take 760 A at the top of the voltage
    let mut speed = 20.0;
    for _ in 0..40 {
        run(&config, &mut state, POSITION_7I, 1100.0, motors(speed, 0.0), 4.0);
        speed *= state.shared.last.current / 760.0;
    }
    approx(state.shared.last.current, 760.0, 0.02);
    assert!(state.excitation.effective_stroke > 0.95);
    approx(state.shared.last.voltage, 510.0, 0.04);
    approx(state.generator.field_current, 13.2, 0.05);
    approx(state.generator.shunt_current, 8.0, 0.06);
}

#[test]
#[ignore = "needs the C++ sources"]
fn a_bogie_spinning_drives_a_current_through_the_bridge_and_picks_the_slip_relay_up() {
    let Some(config) = circuit() else { return };
    let mut state = warm(60.0);
    // standing on 7g, as the book's test of the current the relay leaves
    run(&config, &mut state, POSITION_7G, 1180.0, motors(0.0, 0.0), 15.0);
    let before = state.shared.last.current;
    // running: the bogies alike, no current in the bridge
    run(&config, &mut state, POSITION_7G, 1100.0, motors(10.0, 0.0), 15.0);
    let groups = &state.shared.groups;
    assert!(!groups.slipping && groups.bridge_current.abs() < 1.0);
    approx(groups.currents[0], groups.currents[1], 0.001);
    // the first bogie runs away, 2 km/h faster than the other: its armatures lose the current the bridge hands those of the
    // other
    run(&config, &mut state, POSITION_7G, 1100.0, motors(10.0, 2.0), 0.2);
    let groups = &state.shared.groups;
    assert!(groups.bridge_current > 265.0 && !groups.slipping);
    assert!(groups.armature_currents[0] < groups.armature_currents[1]);
    assert!(state.shared.last.moments[0] < state.shared.last.moments[2]);
    run(&config, &mut state, POSITION_7G, 1100.0, motors(10.0, 2.0), 0.3);
    assert!(state.shared.groups.slipping && state.slip_latched);
    // the relay holds its resistor in the circuit of the exciter after the slip is over: standing again, the current is about
    // two thirds of what it was (the book: 1000-1350 A against 2000-2200 A; the physics model 1480 A)
    for step in (1..=40).rev() {
        run(
            &config,
            &mut state,
            POSITION_7G,
            1100.0,
            motors(0.25 * f64::from(step), 0.0),
            0.25,
        );
    }
    run(&config, &mut state, POSITION_7G, 1180.0, motors(0.0, 0.0), 15.0);
    assert!(!state.shared.groups.slipping && state.slip_latched);
    let current = state.shared.last.current;
    assert!(
        current < 0.8 * before && current > 0.5 * before,
        "{current} A after {before} A"
    );
    // until the controller is back under position 2
    run(&config, &mut state, POSITION_1D, 860.0, motors(10.0, 0.0), 0.1);
    assert!(!state.slip_latched);
}

#[test]
#[ignore = "needs the C++ sources"]
fn without_a_delay_the_slip_relay_picks_up_with_the_current_of_the_bridge_only() {
    let Some(mut config) = circuit() else { return };
    config.motors.groups.bridge_delay = 0.0;
    let mut state = warm(60.0);
    // the bogies alike: no current in the bridge, the relay stays down and puts no resistor in
    run(&config, &mut state, POSITION_7G, 1100.0, motors(10.0, 0.0), 15.0);
    assert!(state.shared.groups.bridge_current.abs() < 1.0);
    assert!(!state.shared.groups.slipping && !state.slip_latched);
    // a bogie spinning: the relay picks up as soon as the bridge carries BridgeCurrent
    let relay = config.motors.groups.bridge_current;
    for _ in 0..100 {
        if state.shared.groups.bridge_current.abs() >= relay {
            break;
        }
        run(&config, &mut state, POSITION_7G, 1100.0, motors(10.0, 2.0), STEP);
    }
    assert!(state.shared.groups.bridge_current.abs() >= relay && state.shared.groups.slipping);
}

#[test]
#[ignore = "needs the C++ sources"]
fn with_a_group_out_the_other_one_carries_the_resistor_of_the_slip_relay() {
    let Some(config) = circuit() else { return };
    let mut both = warm(60.0);
    run(&config, &mut both, POSITION_7G, 1100.0, motors(10.0, 0.0), 15.0);
    let mut state = warm(60.0);
    let out = [false, true, false, false];
    run_without(
        &config,
        &mut state,
        POSITION_7G,
        1100.0,
        motors(10.0, 0.0),
        15.0,
        out,
    );
    assert!(state.one_group && !state.slip_latched);
    assert_eq!(state.shared.groups.currents[1], 0.0);
    assert_eq!(state.shared.groups.bridge_current, 0.0);
    assert!(state.excitation.separate_current < both.excitation.separate_current);
}

/// The relays of the SM41.
fn shunting() -> fiz::FieldShunting {
    fiz::FieldShunting {
        pickup_current: 16.0,
        trip_current: 1550.0,
        trip_current_one_group: 900.0,
        ..Default::default()
    }
}

fn excited(field_current: f64, generator_current: f64) -> ShuntingInputs {
    ShuntingInputs {
        field_current,
        generator_current,
        excited: true,
        one_group: false,
        manual: false,
        dt: STEP,
    }
}

/// How long the relays take until it is so \[s\], in so many steps at the most.
fn until(
    config: &fiz::FieldShunting,
    state: &mut FieldShuntState,
    input: &ShuntingInputs,
    steps: usize,
    so: impl Fn(&FieldShuntState) -> bool,
) -> Option<f64> {
    (1..=steps).find_map(|step| {
        state.update(config, input);
        so(state).then_some(step as f64 * STEP)
    })
}

#[test]
fn the_shunting_comes_in_after_its_delay_and_the_thermal_relay_takes_it_out() {
    let config = shunting();
    let mut state = FieldShuntState::default();
    // the relay Sr picks up: its valve cut at once, the first contactor 1.25 s later, the second 0.2 s after it
    let input = excited(16.5, 700.0);
    state.update(&config, &input);
    assert!(state.is_valve_cut());
    let first =
        until(&config, &mut state, &input, 300, |state| state.closed[0]).expect("the first contactor");
    approx(first + STEP, 1.25, 0.02);
    let second =
        until(&config, &mut state, &input, 300, |state| state.closed[1]).expect("the second contactor");
    approx(second, 0.2, 0.1);
    // the current of the field falls with the shunting in: Sr drops out, the valve gets its air back, the contactors stay
    state.update(&config, &excited(5.0, 700.0));
    assert!(!state.is_valve_cut() && state.is_any_closed());
    // 1441 A it stands for good
    assert_eq!(
        until(&config, &mut state, &excited(5.0, 1430.0), 6000, |state| !state
            .is_any_closed()),
        None
    );
    // 1550 A take it out in 10 s
    let closed = FieldShuntState {
        closed: [true; 2],
        ..FieldShuntState::default()
    };
    state = closed.clone();
    let tripped = until(&config, &mut state, &excited(5.0, 1550.0), 2000, |state| {
        state.tripped
    });
    approx(tripped.expect("a trip"), 10.0, 0.02);
    assert!(!state.is_any_closed());
    // and it doesn't let the shunting in again while it is hot
    state.update(&config, &excited(17.0, 1300.0));
    assert!(!state.is_valve_cut());
    // with a group of motors out, 900 A in 10 s
    state = closed;
    let input = ShuntingInputs {
        one_group: true,
        ..excited(5.0, 900.0)
    };
    let tripped = until(&config, &mut state, &input, 2000, |state| state.tripped);
    approx(tripped.expect("a trip"), 10.0, 0.02);
}

#[test]
fn the_thermal_relay_heats_no_further_than_its_load_leads_to() {
    let config = fiz::FieldShunting {
        thermal_time: 0.01,
        ..shunting()
    };
    let mut state = FieldShuntState::default();
    // half the current it stands for ever: the heat goes to a quarter of what trips it, however long the step
    let input = ShuntingInputs {
        dt: 0.1,
        ..excited(0.0, 0.5 * standing_current(&config, false))
    };
    for _ in 0..10 {
        state.update(&config, &input);
        approx(state.heat, 0.25, 1.2e-5);
    }
    assert!(!state.tripped);
}

#[test]
fn once_the_thermal_relay_lets_go_the_time_relay_starts_anew() {
    let config = shunting();
    let mut state = FieldShuntState::default();
    // Sr picks up and stays up with the shunting in, the current trips the thermal relay
    let hot = excited(17.0, 1600.0);
    assert!(until(&config, &mut state, &hot, 4000, |state| state.tripped).is_some());
    assert!(!state.is_any_closed());
    // it cools down with Sr still up: the first contactor 1.25 s after it lets the shunting in, not at once
    let input = excited(17.0, 700.0);
    assert!(until(&config, &mut state, &input, 6000, |state| !state.tripped).is_some());
    let first = until(&config, &mut state, &input, 6000, |state| state.closed[0]);
    approx(first.expect("the first contactor"), 1.25, 0.02);
}

#[test]
fn the_button_of_the_driver_closes_both_contactors_with_the_excitation_on() {
    let config = shunting();
    let mut state = FieldShuntState::default();
    let pressed = ShuntingInputs {
        manual: true,
        ..excited(5.0, 700.0)
    };
    state.update(&config, &pressed);
    assert_eq!(state.closed, [true; 2]);
    state.update(
        &config,
        &ShuntingInputs {
            excited: false,
            ..pressed
        },
    );
    assert_eq!(state.closed, [false; 2]);
}

#[test]
fn the_blowers_the_engine_drives_cool_by_its_revolutions() {
    assert_eq!(engine_blown(700.0, 0.0), 1.0);
    approx(engine_blown(1100.0, 1100.0), 1.0, 1e-12);
    approx(engine_blown(550.0, 1100.0), 0.5_f64.powf(0.8), 1e-12);
    assert_eq!(engine_blown(10.0, 1100.0), LEAST_COOLING);
}
