// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/st43/dieselcircuit.h, physics/components/st43/dieselcircuit.cpp, physics/components/st43/fieldregulator.h, physics/components/st43/fieldregulator.cpp, physics/components/st43/fieldweakeningrelays.h, physics/components/st43/maincircuit.cpp
//! The compound generator with a regulator of its field, as the ST43 has it (J. Gronowicz, H. Obremski, "Lokomotywy
//! spalinowe serii ST43", ch. 9).
//!
//! The regulator is a rheostat of 40 contacts in the circuit of the separate winding, turned by a servomotor of the governor.
//! The rack over the fill the revolutions set are meant to run at, it goes towards the least excitation; under it, towards
//! the most: so each position of the controller holds its power, whatever the speed of the train. The first positions keep it
//! at the least excitation, and so do the boost protection of the engine and the slip relay while they act. Cams on its shaft
//! close the switches which let the stages of the field shunting in.

use rsz_vehicle_def::fiz;

use super::generator::{CompoundGeneratorState, FieldInputs, GeneratorSource};
use super::grouped::{GroupedInputs, GroupedState};
use super::{CircuitInputs, EngineView, groups};
use crate::traction::num::{clamp, lerp, max};
use crate::types::state_macro::state;

/// The most stages of field shunting.
const MAX_STAGES: usize = 4;
/// How long the first stage takes to go out \[s\].
const FIRST_DROP_DELAY: f64 = 0.05;
/// The return current of the relays without `ReturnCurrent`, of `DropCurrent`: that of a usual current relay.
const RETURN_SHARE: f64 = 0.85;

state! {
    /// The relays weakening the fields (`FieldWeakeningRelays::State`).
    pub struct FieldWeakeningState {
        /// The stage they are at.
        pub stage: i32,
        /// How long the current of the generator has been over that which takes a stage out \[s\].
        pub timer: f64,
        /// No stage has gone out yet since then.
        pub first_drop: bool = true,
        /// A stage taken out by the current is held out until the current falls under the return current.
        pub held: bool,
    }

    /// The whole circuit (`st43::DieselElectricCircuit::State`).
    pub struct CompoundState {
        /// The generator.
        pub generator: CompoundGeneratorState,
        /// The contact the brush of the field regulator is on, between two on its way: 1 is the most excitation, the number
        /// of the contacts the least. 0: not moved yet, at the least excitation.
        pub regulator: f64,
        /// The relays weakening the fields.
        pub weakening: FieldWeakeningState,
        /// The motors.
        pub shared: GroupedState,
    }
}

/// What the field regulator goes by in a step.
struct RegulatorInputs {
    /// The fill of the fuel rack, 0 to 1.
    rack: f64,
    /// The fill the engine is meant to run at on the position.
    schedule: f64,
    /// The controller on a position the regulator holds the load at, the excitation on.
    regulating: bool,
    /// The boost protection of the engine acts.
    towards_minimum: bool,
    /// The slip relay picked up.
    slipping: bool,
    /// \[s\]
    dt: f64,
}

/// The contact the brush is on, from 1 (the most excitation) to the number of contacts (the least).
pub(super) fn contact(config: &fiz::FieldRegulator, saved: f64) -> f64 {
    if saved > 0.0 {
        saved
    } else {
        config.steps.len() as f64
    }
}

/// The contact after a step.
fn regulate(config: &fiz::FieldRegulator, saved: f64, input: &RegulatorInputs) -> f64 {
    let last = config.steps.len() as f64;
    let full_speed = (last - 1.0) / max(config.travel_time, 1e-3);
    let mut speed = 0.0;
    let error = input.rack - input.schedule;
    if !input.regulating || input.towards_minimum || input.slipping {
        // towards the least excitation
        speed = full_speed * if input.slipping { config.slip_speed } else { 1.0 };
    } else if error.abs() >= config.rack_dead_band {
        // the pilot valve opens with the rack off its schedule: over it, the engine is overloaded
        let opening = (error - config.rack_dead_band.copysign(error)) / max(config.rack_band, 1e-6);
        speed = full_speed * clamp(opening, -1.0, 1.0);
    }
    clamp(contact(config, saved) + speed * input.dt, 1.0, last)
}

/// The resistance of the rheostat at the contact \[ohm\].
fn rheostat(config: &fiz::FieldRegulator, saved: f64) -> f64 {
    let Some(last) = config.steps.last() else {
        return 0.0;
    };
    let position = clamp(contact(config, saved), 1.0, config.steps.len() as f64) - 1.0;
    let lower = position as usize;
    match (config.steps.get(lower), config.steps.get(lower + 1)) {
        (Some(from), Some(to)) => lerp(*from, *to, position - lower as f64),
        _ => *last,
    }
}

/// What the relays of the field shunting go by in a step.
struct WeakeningInputs {
    /// \[A\]
    generator_current: f64,
    /// The switch of each stage closed.
    stage_contacts: [bool; MAX_STAGES],
    /// The switch which allows any stage closed.
    block_contact: bool,
    /// The excitation on, all the groups of motors in.
    allowed: bool,
    /// The stages it may let in.
    stages: i32,
    /// \[s\]
    dt: f64,
}

impl FieldWeakeningState {
    fn update(&mut self, config: &fiz::RheostatWeakening, input: &WeakeningInputs) {
        if !input.allowed {
            *self = Self::default();
            return;
        }
        let over_current = config.drop_current > 0.0 && input.generator_current >= config.drop_current;
        if over_current && self.stage > 0 {
            self.timer += input.dt;
            if self.timer
                >= if self.first_drop {
                    FIRST_DROP_DELAY
                } else {
                    config.drop_delay
                }
            {
                self.stage -= 1;
                self.timer = 0.0;
                self.first_drop = false;
                self.held = true;
            }
            return;
        }
        self.timer = 0.0;
        self.first_drop = true;
        let return_current = if config.return_current > 0.0 {
            config.return_current
        } else {
            RETURN_SHARE * config.drop_current
        };
        if self.held && input.generator_current < return_current {
            self.held = false;
        }
        let next_contact = usize::try_from(self.stage)
            .ok()
            .and_then(|stage| input.stage_contacts.get(stage));
        if !self.held
            && self.stage < input.stages
            && next_contact == Some(&true)
            && input.block_contact
            && !over_current
        {
            self.stage += 1;
        }
    }
}

impl CompoundState {
    /// The contact the brush of the field regulator is on, from 1, the most excitation.
    pub fn contact(&self, config: &fiz::CompoundCircuit) -> f64 {
        contact(&config.regulator, self.regulator)
    }

    /// A step by what the vehicle gives. Under the first position the regulator holds the load at, it holds that of this
    /// position.
    pub fn update(&mut self, config: &fiz::CompoundCircuit, input: &CircuitInputs, engine: &EngineView<'_>) {
        let scheduled = input.position.max(config.regulator.first_position);
        let inputs = GroupedInputs::regulated(&config.motors, input, engine, scheduled);
        self.step(config, &inputs);
    }

    /// A step of the whole circuit.
    pub fn step(&mut self, config: &fiz::CompoundCircuit, input: &GroupedInputs) {
        if input.dt <= 0.0 {
            return;
        }
        let first_position = config.regulator.first_position;
        self.shared.begin_step(&config.motors, input, first_position);
        let excited = self.shared.excited;
        let all_groups = input.all_groups();
        let generator_rpm = 60.0 * input.engine_revolutions * config.generator.gear_ratio;

        self.regulator = regulate(
            &config.regulator,
            self.regulator,
            &RegulatorInputs {
                rack: input.rack,
                schedule: input.rack_schedule,
                regulating: input.position >= first_position
                    && excited
                    && !self.shared.is_engine_held_idling(),
                towards_minimum: input.boost_limited,
                slipping: self.shared.groups.slipping,
                dt: input.dt,
            },
        );
        self.generator.update_field(
            &config.generator,
            &FieldInputs {
                supply_voltage: super::generator::supply_voltage(&config.generator, generator_rpm),
                excited,
                rheostat: rheostat(&config.regulator, self.regulator),
                position: input.position,
                all_groups,
                terminal_voltage: self.shared.last.voltage,
                dt: input.dt,
            },
        );

        let source = GeneratorSource {
            config: &config.generator,
            generator: &self.generator,
            rpm: generator_rpm,
        };
        self.shared
            .step_groups(&config.motors, input, self.weakening.stage, &source);
        let current = self.shared.last.current;
        self.generator
            .heat(&config.generator, current, input.ambient, input.dt, 1.0);
        self.shared.shaft_power = self
            .generator
            .shaft_power(&config.generator, generator_rpm, current);

        let closed = |plate: i32| contact(&config.regulator, self.regulator) <= f64::from(plate) + 0.5;
        let weakening = &config.weakening;
        let relays = WeakeningInputs {
            generator_current: current,
            stage_contacts: weakening.stage_plates.map(|plate| plate > 0 && closed(plate)),
            block_contact: weakening.block_plate <= 0 || closed(weakening.block_plate),
            // not with a group of motors out: the current of the others would trip their relays
            allowed: excited && all_groups,
            stages: input.stages.min(groups::stages(&config.motors.groups)),
            dt: input.dt,
        };
        self.weakening.update(weakening, &relays);
    }
}

#[cfg(test)]
mod tests;
