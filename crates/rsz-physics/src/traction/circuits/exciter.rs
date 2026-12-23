// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/sm41/dieselcircuit.h, physics/components/sm41/dieselcircuit.cpp, physics/components/sm41/maincircuit.cpp
//! The generator with an exciter and a regulator of carbon piles, as the SM41 has it (S. Bolewski, "Lokomotywy spalinowe
//! serii SM40 i SM41", WKiL 1968).
//!
//! The positions of the controller close the line contactors and the relays of the excitation as `ExcitationSteps:` says; the
//! slip relay in the bridge between the two groups of motors puts a resistor into the circuit of the exciter until the
//! controller is back under `SlipResetPosition`, and with a group of motors out the same resistor stays in.

use rsz_core::math;
use rsz_vehicle_def::fiz;

use super::CircuitInputs;
use super::excitation::{ExciterInputs, ExciterRegulationState, step_of};
use super::generator::{CompoundGeneratorState, GeneratorSource};
use super::grouped::{GroupedInputs, GroupedState};
use super::groups::{MotorGroupsInputs, motor_of};
use super::shunting::{FieldShuntState, ShuntingInputs};
use crate::traction::num::max;
use crate::types::state_macro::state;

/// How the machines the engine blows cool at its revolutions, of their continuous rating: the heat taken goes with the flow
/// of the air to this power,
const COOLING_EXPONENT: f64 = 0.8;
/// the least what still air takes.
const LEAST_COOLING: f64 = 0.15;

state! {
    /// The whole circuit (`sm41::DieselElectricCircuit::State`).
    pub struct ExciterState {
        /// The generator.
        pub generator: CompoundGeneratorState,
        /// The exciter.
        pub excitation: ExciterRegulationState,
        /// The shunting of the fields.
        pub shunting: FieldShuntState,
        /// The slip relay has put its resistor into the circuit of the exciter.
        pub slip_latched: bool,
        /// A group of motors was out in the last step.
        pub one_group: bool,
        /// The motors.
        pub shared: GroupedState,
    }
}

fn engine_blown(engine_rpm: f64, rated_rpm: f64) -> f64 {
    if rated_rpm > 0.0 {
        max(
            math::pow(max(engine_rpm, 0.0) / rated_rpm, COOLING_EXPONENT),
            LEAST_COOLING,
        )
    } else {
        1.0
    }
}

/// What a step of this circuit goes by besides what the circuits have alike.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExciterCircuitInputs {
    /// What the circuits have alike.
    pub shared: GroupedInputs,
    /// \[V\]
    pub battery_voltage: f64,
    /// The driver's button of the field shunting is pressed. No vehicle has it; the original keeps it for its tests.
    pub manual_shunting: bool,
    /// The regulator of the exciter is disconnected (the manual control). No vehicle has it either.
    pub regulator_out: bool,
}

impl ExciterState {
    /// The first position of the controller which closes the line contactors; 1 without steps.
    pub fn contactors_position(config: &fiz::ExciterCircuit) -> i32 {
        let first = config.exciter.steps.iter().position(|step| step.contactors);
        first
            .and_then(|position| i32::try_from(position).ok())
            .unwrap_or(1)
    }

    /// The position of the controller the engine's governor goes by: under that of the controller while the field shunting
    /// holds the valve of its further steps cut.
    pub fn engine_position(&self, config: &fiz::ExciterCircuit, position: i32) -> i32 {
        if self.shunting.is_valve_cut() {
            position.min(config.shunting.engine_position)
        } else {
            position
        }
    }

    /// The stop of the rack of the engine the circuit sets: with a group of motors out.
    pub fn rack_limit(&self, config: &fiz::ExciterCircuit) -> f64 {
        if self.one_group {
            config.one_group_rack
        } else {
            1.0
        }
    }

    /// A step by what the vehicle gives.
    pub fn update(&mut self, config: &fiz::ExciterCircuit, input: &CircuitInputs) {
        let inputs = ExciterCircuitInputs {
            shared: GroupedInputs::shared(&config.motors, input),
            battery_voltage: config.exciter.battery_voltage,
            manual_shunting: false,
            regulator_out: false,
        };
        self.step(config, &inputs);
    }

    /// A step of the whole circuit.
    pub fn step(&mut self, config: &fiz::ExciterCircuit, inputs: &ExciterCircuitInputs) {
        let input = &inputs.shared;
        if input.dt <= 0.0 {
            return;
        }
        // the emergency contactor; the excitation by the step of the position rather than by the position itself
        self.shared.begin_step(&config.motors, input, 1);
        let step = step_of(&config.exciter, input.position);
        let all_groups = input.all_groups();
        self.one_group = !all_groups;
        let powered = input.contactors && step.contactors && !self.shared.is_idle_forced();
        let excited = powered && step.excited && !input.excitation_cut;
        self.shared.excited = excited;
        // the slip relay holds itself until the controller is back under SlipResetPosition
        if input.position < config.exciter.slip_reset_position {
            self.slip_latched = false;
        } else if self.shared.groups.slipping && excited {
            self.slip_latched = true;
        }
        let engine_rpm = 60.0 * input.engine_revolutions;
        let generator_rpm = engine_rpm * config.generator.gear_ratio;
        let before = &self.shared.last;

        // the relays go by what the step before left
        self.shunting.update(
            &config.shunting,
            &ShuntingInputs {
                field_current: self.generator.field_current,
                generator_current: before.current,
                excited,
                one_group: self.one_group,
                manual: inputs.manual_shunting,
                dt: input.dt,
            },
        );
        self.excitation.update(
            &config.exciter,
            &ExciterInputs {
                position: input.position,
                excited,
                engine_rpm,
                battery_voltage: inputs.battery_voltage,
                generator_field_current: self.generator.field_current,
                generator_current: before.current,
                series_winding_resistance: self.generator.series_winding_resistance(&config.generator),
                slip_resistor: self.slip_latched || self.one_group,
                regulator_out: inputs.regulator_out,
                dt: input.dt,
            },
        );
        let exciter_voltage = if excited { self.excitation.voltage } else { 0.0 };
        self.generator.update_field_from_exciter(
            &config.generator,
            exciter_voltage,
            excited,
            before.voltage,
            input.dt,
        );

        let cooling = engine_blown(engine_rpm, config.motors.groups.blowers_speed);
        let groups = &self.shared.groups;
        let circuit = MotorGroupsInputs {
            omega: input.motor_omega,
            closed: std::array::from_fn(|group| {
                powered && !groups.tripped[group] && !input.groups_out[group]
            }),
            stage: 0,
            ambient: input.ambient,
            blowers: input.blowers,
            dt: input.dt,
            shunted: std::array::from_fn(|group| self.shunting.closed.get(group) == Some(&true)),
            bridge_in: all_groups,
            cooling,
        };
        let source = GeneratorSource {
            config: &config.generator,
            generator: &self.generator,
            rpm: generator_rpm,
        };
        let last = self.shared.groups.update(
            &config.motors.groups,
            &motor_of(&config.motors.motor),
            &circuit,
            &source,
        );
        self.generator
            .heat(&config.generator, last.current, input.ambient, input.dt, cooling);
        self.shared.shaft_power = self
            .generator
            .shaft_power(&config.generator, generator_rpm, last.current)
            + self
                .excitation
                .shaft_power(&config.exciter, self.generator.field_current);
        self.shared.last = last;
    }
}

#[cfg(test)]
mod tests;
