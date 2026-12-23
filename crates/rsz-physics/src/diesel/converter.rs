// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/diesel.cpp (hydro_TCFillCheck, hydro_TCTorque)
//! The hydraulic torque converter between a diesel engine and its gearbox, with its lock-up clutch.

use rsz_vehicle_def::fiz::TorqueConverter;

use super::engine::is_digital;
use super::numbers::{clamp, interpolate, max, min, square};
use super::state::TorqueConverterState;
use crate::controllers::positions;
use crate::definition::VehicleDefinition;
use crate::state::VehicleState;

/// The converter fills and empties, and its lock-up clutch goes in and out, by the power and the speed
/// (`hydro_TCFillCheck`).
pub(super) fn check_fill(definition: &VehicleDefinition, state: &mut VehicleState, dt: f64) {
    let limits = &definition.fiz.diesel;
    let Some(config) = &limits.torque_converter else {
        state.diesel.converter.fill = 0.0;
        state.diesel.converter.lockup_rate = 0.0;
        return;
    };
    let power = if is_digital(definition) {
        state.controllers.integrated.effective > 0.005
    } else {
        positions::power_position(definition, state) > 0
    };
    let running = state.traction.main.line_breaker.closed;
    let revolutions = state.traction.revolutions;
    let speed = state.body.speed;
    let least = limits.min_revolutions;

    let converter = &mut state.diesel.converter;
    if power && running && revolutions > least * 0.9 {
        converter.fill += config.fill_rate_increase * dt;
    }
    if (!power && speed < limits.converter_release_velocity) || !running || revolutions < least * 0.8 {
        converter.fill -= config.fill_rate_decrease * dt;
    }
    converter.fill = clamp(converter.fill, 0.0, 1.0);

    // the lock-up clutch goes at the speed the converter fills and empties at, whatever TC_LR and TC_ULR say
    if speed > config.lockup_speed && running && revolutions > 0.9 * least && power {
        converter.locked_up = true;
        converter.lockup_rate += config.fill_rate_increase * dt;
    }
    let release = if power {
        config.lockup_speed
    } else {
        config.unlock_speed
    };
    if speed < release || !running || revolutions < 0.8 * least {
        converter.locked_up = false;
        converter.lockup_rate -= config.fill_rate_decrease * dt;
    }
    converter.lockup_rate = clamp(converter.lockup_rate, 0.0, 1.0);
}

/// The torques on the two shafts of the converter, by their revolutions and its fill (`hydro_TCTorque`).
pub(super) fn torques(config: &TorqueConverter, curve: &[(f64, f64)], state: &mut TorqueConverterState) {
    let (input, output) = (state.revolutions_in, state.revolutions_out);
    let hydraulic = input * input * config.torque_in_in
        + (input - output) * config.torque_in_out
        + output * output * config.torque_out_out;
    let slip = output / max(0.01, input);
    if curve.len() > 1 {
        state.torque_ratio = interpolate(curve, slip);
        state.torque_out = hydraulic * state.fill * state.torque_ratio;
        state.torque_in = hydraulic * state.fill * min(1.0, state.torque_ratio);
    } else if slip < config.coupling_point {
        state.torque_ratio =
            1.0 + (config.max_torque_ratio - 1.0) * square(1.0 - slip / config.coupling_point);
        state.torque_in = hydraulic * state.fill;
        state.torque_out = hydraulic * state.fill * state.torque_ratio;
    } else {
        // it works as a coupling, both torques fall to nothing as the shafts meet
        state.torque_ratio = (1.0 - slip) / (1.0 - config.coupling_point);
        state.torque_in = hydraulic * state.fill * state.torque_ratio;
        state.torque_out = hydraulic * state.fill * state.torque_ratio;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shafts(input: f64, output: f64) -> TorqueConverterState {
        TorqueConverterState {
            fill: 1.0,
            revolutions_in: input,
            revolutions_out: output,
            ..TorqueConverterState::default()
        }
    }

    #[test]
    fn without_a_table_it_gains_torque_below_its_coupling_point() {
        let config = TorqueConverter {
            max_torque_ratio: 3.0,
            coupling_point: 0.8,
            torque_in_in: 2.0,
            ..TorqueConverter::default()
        };
        let mut state = shafts(20.0, 0.0);
        torques(&config, &[], &mut state);
        assert_eq!(state.torque_ratio, 3.0);
        assert_eq!((state.torque_in, state.torque_out), (800.0, 2400.0));

        // half way to the coupling point: 1 + 2 * 0.5^2
        let mut state = shafts(20.0, 8.0);
        torques(&config, &[], &mut state);
        assert!((state.torque_ratio - 1.5).abs() < 1e-12);

        // over it the ratio falls from 1 to 0 and the engine is let go as much
        let mut state = shafts(20.0, 18.0);
        torques(&config, &[], &mut state);
        assert!((state.torque_ratio - 0.5).abs() < 1e-12);
        assert_eq!(state.torque_in, state.torque_out);
    }

    #[test]
    fn a_table_never_takes_more_than_the_hydraulic_torque() {
        let config = TorqueConverter {
            torque_in_in: 1.0,
            ..TorqueConverter::default()
        };
        let curve = [(0.0, 2.5), (0.5, 1.5), (1.0, 0.5)];
        let mut state = shafts(10.0, 2.5);
        state.fill = 0.5;
        torques(&config, &curve, &mut state);
        assert_eq!(state.torque_ratio, 2.0);
        assert_eq!((state.torque_in, state.torque_out), (50.0, 100.0));
        let mut state = shafts(10.0, 10.0);
        torques(&config, &curve, &mut state);
        assert_eq!((state.torque_in, state.torque_out), (50.0, 50.0));
    }

    #[test]
    fn a_standing_engine_is_no_division_by_zero() {
        let mut state = shafts(0.0, 0.0);
        torques(&TorqueConverter::default(), &[], &mut state);
        assert_eq!((state.torque_in, state.torque_out), (0.0, 0.0));
    }
}
