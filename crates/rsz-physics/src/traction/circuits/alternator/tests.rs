// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_sp32.cpp
//! The circuit by itself. The numbers of the locomotive are read from the definition the original proposes for it.
use std::sync::Arc;

use super::*;
use crate::definition::VehicleDefinition;
use crate::traction::circuits::groups::{MotorGroupsInputs, MotorGroupsState, motor_of};
use crate::traction::circuits::testing::{approx, proposed};

fn circuit(definition: &Arc<VehicleDefinition>) -> &fiz::AlternatorCircuit {
    match &definition.fiz.diesel_electric.circuit {
        Some(fiz::Circuit::Alternator(circuit)) => circuit,
        other => panic!("{other:?}"),
    }
}

/// An alternator of three rows, of its rated speed 1500 rpm.
fn alternator() -> fiz::Alternator {
    fiz::Alternator {
        max_voltage: 900.0,
        limit: vec![(0.0, 900.0), (1000.0, 700.0), (2000.0, 300.0)],
        ..Default::default()
    }
}

#[test]
fn the_voltage_goes_by_the_limiting_characteristic_the_revolutions_and_the_excitation() {
    let config = alternator();
    let voltage = |rpm, excitation, current| {
        AlternatorSource {
            config: &config,
            rpm,
            excitation,
        }
        .voltage(current)
    };
    for (rpm, excitation, current, expected) in [
        (1500.0, 1.0, 1000.0, 700.0),
        (1500.0, 1.0, 1500.0, 500.0),
        // past the last row it stays
        (1500.0, 1.0, 2500.0, 300.0),
        (1000.0, 1.0, 1000.0, 700.0 * 1000.0 / 1500.0),
        (1500.0, 0.5, 1000.0, 350.0),
        (1500.0, 0.0, 1000.0, 0.0),
        // never over MaxVoltage, even faster than RatedSpeed
        (1650.0, 1.0, 0.0, 900.0),
        // the rectifier lets next to no current back
        (1500.0, 1.0, -1.0, 900.0 + BLOCKING_RESISTANCE),
    ] {
        approx(voltage(rpm, excitation, current), expected, 1e-9);
    }
    let source = AlternatorSource {
        config: &config,
        rpm: 1650.0,
        excitation: 1.0,
    };
    let slopes = [-1.0, 0.0, 1500.0, 2500.0].map(|current| source.slope(current));
    assert_eq!(slopes[..2], [-BLOCKING_RESISTANCE, 0.0]);
    approx(slopes[2], -0.4 * 1.1, 1e-12);
    assert_eq!(slopes[3], 0.0);
}

#[test]
#[ignore = "needs the C++ sources"]
fn the_groups_on_the_alternator_are_those_of_the_physics_model() {
    let Some(definition) = proposed("sp32_v1", "sp32") else {
        return;
    };
    let config = circuit(&definition);
    // the share of the excitation, the speed [km/h], the stage, the revolutions of the engine; then what the model gives,
    // steady: the current of a motor [A], the voltage of the alternator [V] and the moment of a motor [N m]
    for (excitation, speed, stage, rpm, current, voltage, moment) in [
        (1.0, 20.0, 0, 1500.0, 777.10, 479.30, 3520.4),
        (1.0, 45.0, 0, 1500.0, 504.04, 832.61, 1854.9),
        (0.6, 30.0, 0, 1500.0, 443.07, 525.04, 1516.4),
        (1.0, 60.0, 1, 1500.0, 524.06, 798.64, 1364.7),
        (1.0, 90.0, 2, 1500.0, 540.76, 771.90, 866.3),
        (0.8, 30.0, 0, 1000.0, 376.36, 472.72, 1152.2),
        (0.25, 2.0, 0, 1500.0, 916.72, 102.67, 4429.3),
        (1.0, 70.0, 2, 1200.0, 545.66, 611.15, 891.7),
    ] {
        // the windings at the temperature the file gives their resistance at, as the model has them
        let mut state = MotorGroupsState {
            temperatures: [135.0; 8],
            ..MotorGroupsState::default()
        };
        let input = MotorGroupsInputs {
            omega: [speed / 3.6 / (1.1 / 2.0) * 4.6; 8],
            closed: [true, true, false, false],
            stage,
            ambient: 135.0,
            dt: 1e9, // steady: no inductance
            ..MotorGroupsInputs::default()
        };
        let source = AlternatorSource {
            config: &config.alternator,
            rpm,
            excitation,
        };
        let result = state.update(
            &config.motors.groups,
            &motor_of(&config.motors.motor),
            &input,
            &source,
        );
        approx(state.currents[0], current, 0.005);
        approx(state.currents[1], state.currents[0], 1.2e-5);
        approx(result.current, 2.0 * current, 0.005);
        approx(result.voltage, voltage, 0.005);
        // the losses of the motor are the ST43's here: those of the model grow with the speed to the power of 1.5 whatever
        // the field, which at a shunted field and a high speed takes up to 7 % of the moment more
        assert!(result.moments[0] >= moment * 0.98);
        assert!(result.moments[0] <= moment * if stage == 0 { 1.02 } else { 1.08 });
    }
}

#[test]
fn the_stages_come_and_go_by_the_voltage() {
    let config = fiz::VoltageWeakening {
        on_voltage: 870.0,
        off_voltage: 600.0,
        stage_delay: 10.0,
        off_delay: 3.0,
    };
    let mut relays = FieldVoltageState::default();
    // the voltage, how long, the stages allowed and the stage after it
    for (voltage, seconds, stages, stage) in [
        // under 870 V nothing
        (869.0, 30.0, 2, 0),
        // at 870 V the first stage at once; the second one only 10 s later, with the voltage at 870 V again
        (870.0, 0.01, 2, 1),
        (880.0, 9.9, 2, 1),
        (700.0, 20.0, 2, 1),
        (870.0, 0.01, 2, 2),
        // between the two voltages the stages stay
        (601.0, 60.0, 2, 2),
        // under 600 V for less than OffDelay they stay too
        (590.0, 2.9, 2, 2),
        (601.0, 0.01, 2, 2),
        // under 600 V for 3 s one stage goes out, and the other one only after 3 s more
        (590.0, 3.05, 2, 1),
        (590.0, 2.9, 2, 1),
        (590.0, 0.2, 2, 0),
        // only the stages allowed
        (900.0, 30.0, 1, 1),
    ] {
        for _ in 0..(seconds / 0.01_f64).round() as usize {
            relays.update(&config, voltage, true, stages, 0.01);
        }
        assert_eq!(relays.stage, stage, "{voltage} V for {seconds} s");
    }
    // with the excitation off they all go out at once
    relays.update(&config, 900.0, false, 2, 0.01);
    assert_eq!(relays.stage, 0);
}

#[test]
fn the_regulator_holds_the_current_at_its_limit() {
    let mut config = fiz::FieldRegulator {
        plates: 41,
        current_limit: 2351.0,
        ..Default::default()
    };
    let mut brush = 0.0;
    let mut run = |config: &fiz::FieldRegulator, steps: usize, input: RegulatorInputs| {
        for _ in 0..steps {
            brush = regulate(config, brush, &input);
        }
        excitation(config, brush)
    };
    let asking = |current| RegulatorInputs {
        rack: 0.2,
        schedule: 0.9,
        regulating: true,
        towards_minimum: false,
        slipping: false,
        current,
        revolutions_shortfall: 0.0,
        dt: 0.01,
    };
    // the rack far under its schedule: towards the most excitation, the whole way in TravelTime
    let held = run(&config, 300, asking(1000.0));
    approx(held, 0.5, 0.01);
    // at the limit it stops, whatever the rack asks for
    approx(run(&config, 300, asking(2351.0)), held, 1.2e-5);
    // over it the excitation goes down
    let before = run(&config, 100, asking(2500.0));
    assert!(before < held - 0.1);
    // the engine under its revolutions set takes the excitation down with the rack on its schedule (SpeedBand)
    config.speed_band = 0.0833;
    let after = run(
        &config,
        100,
        RegulatorInputs {
            rack: 1.0,
            schedule: 1.0,
            revolutions_shortfall: 0.05,
            ..asking(1000.0)
        },
    );
    assert!(after < before - 0.05);
}
