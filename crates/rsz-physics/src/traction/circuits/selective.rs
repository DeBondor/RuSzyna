// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/st44/maincircuit.h, physics/components/st44/maincircuit.cpp, physics/components/st44/selectiveexcitation.h, physics/components/st44/selectiveexcitation.cpp
//! The selective excitation with a magnetic amplifier, as the ST44 has it (E. Domański, Z. Ożóg, "Lokomotywy spalinowe serii
//! ST44", WKiŁ 1984, ch. 6, 7 and 11).
//!
//! The amplistat compares the setting of its winding fed from the tachometric block, which goes with the speed of the engine
//! (and from position 4 on, less what the winding fed from the inductive transmitter of the load regulator takes), with the
//! greater of the signals of its voltage and current transformers (the selective node, `max(U, r I, c (U + r I))`). Its
//! output feeds the magnetising winding of the exciter against its demagnetising one; the exciter, driven by the engine,
//! feeds the field of the generator, whose electromotive force goes with the field and the speed of the engine. The
//! stabilising transformer feeds the rate of the voltage of the exciter back.
//!
//! Held steady, the amplistat gives the generator three pieces of its characteristic. The hyperbola of the power comes from
//! the load regulator: the governor's plunger moves the core of the transmitter in when its rack is over the rack set for
//! the position, out when under, so the excitation holds the engine at its set load.
//!
//! This circuit takes part in the vehicle's own drive: the protections of the engine and the relays of the field shunting by
//! the voltage and the current of the generator (`RelayType=4`) stay the vehicle's.

use rsz_core::math;
use rsz_vehicle_def::fiz;

use super::branches::{BranchInputs, TractionCircuitState};
use super::{CircuitInputs, EngineView, MAX_MOTORS};
use crate::traction::num::{clamp, max, min};
use crate::types::TWO_PI;
use crate::types::state_macro::state;

/// The longest step of the integration \[s\].
const MAX_STEP: f64 = 0.002;

state! {
    /// The excitation (`SelectiveExcitation::State` and what it shows).
    pub struct SelectiveExcitationState {
        /// The output of the amplistat \[A\].
        pub output: f64,
        /// The current of the field of the generator \[A\].
        pub field_current: f64,
        /// The voltage of the exciter \[V\].
        pub exciter_voltage: f64,
        /// The rate of the voltage of the exciter through the stabilising transformer \[V/s\].
        pub stabilising: f64,
        /// The core of the inductive transmitter: 1 out, the most excitation, 0 in.
        pub core: f64 = 1.0,
        /// The setting of the amplistat now \[V\].
        pub setting: f64,
        /// The signal of the selective node \[V\].
        pub signal: f64,
        /// The electromotive force of the generator \[V\].
        pub emf: f64,
    }

    /// The whole circuit (`st44::MainCircuit`).
    pub struct SelectiveState {
        /// The excitation.
        pub excitation: SelectiveExcitationState,
        /// The motors.
        pub motors: TractionCircuitState,
        /// The stage of field shunting as the relays of the vehicle set it.
        pub stage: i32,
        /// The revolutions of the engine at the last step \[1/s\].
        pub revolutions: f64,
    }
}

/// What a step of the excitation goes by.
#[derive(Clone, Copy)]
pub(super) struct ExcitationInputs {
    /// Of the controller; 0, no setting.
    pub position: i32,
    /// \[1/min\]
    pub engine_rpm: f64,
    /// The revolutions set at the position, which the settings of the first positions go by \[1/min\].
    pub position_rpm: f64,
    /// Of the generator \[V\].
    pub voltage: f64,
    /// Of the generator \[A\].
    pub current: f64,
    /// The contactors of the excitation closed, nothing taking it away.
    pub excited: bool,
    /// The emergency excitation switched on: the amplistat left out.
    pub emergency: bool,
    /// Of the field of the generator \[degrees C\].
    pub field_temperature: f64,
    /// The rack of the governor now, 0 to 1.
    pub rack: f64,
    /// That set for the position; none, the load regulator doesn't work.
    pub set_rack: Option<f64>,
    /// \[s\]
    pub dt: f64,
}

/// The setting of the amplistat \[V\] at the position, the revolutions, those of the position and the core of the
/// transmitter.
pub(super) fn setting(
    circuit: &fiz::SelectiveCircuit,
    position: i32,
    engine_rpm: f64,
    position_rpm: f64,
    core: f64,
) -> f64 {
    let config = &circuit.excitation;
    let Some(row) = row_of(position) else {
        return 0.0;
    };
    if position < config.setting_from_position {
        // the first positions have no regulating winding: their setting goes with the speed of the engine alone
        let low = circuit
            .settings
            .get(row)
            .map_or(0.0, |setting| setting.low_setting);
        return if position_rpm > 0.0 {
            low * engine_rpm / position_rpm
        } else {
            0.0
        };
    }
    let tachometric = max(0.0, config.setting_a + config.setting_b * engine_rpm);
    let regulated = if position >= config.regulator_from_position {
        1.0 - config.regulating_share * (1.0 - core)
    } else {
        1.0
    };
    tachometric * regulated
}

/// The row of a position of the controller in `DEExcitationSettings:`; none for 0 and for those past the last one there may
/// be.
fn row_of(position: i32) -> Option<usize> {
    usize::try_from(position)
        .ok()
        .filter(|row| (1..fiz::SelectiveCircuit::POSITIONS).contains(row))
}

/// The electromotive force of the generator \[V\] at the current of its field \[A\] and the revolutions.
pub(super) fn generator_emf(config: &fiz::SelectiveExcitation, field_current: f64, engine_rpm: f64) -> f64 {
    if config.generator_rpm <= 0.0 {
        return 0.0;
    }
    engine_rpm / config.generator_rpm
        * (config.emf_a * math::tanh(field_current / config.emf_b) + config.emf_c * field_current)
}

/// The magnetising current of the emergency excitation at the position \[A\].
fn emergency_output(config: &fiz::SelectiveExcitation, position: i32) -> f64 {
    if position <= 0 {
        0.0
    } else if position <= config.emergency_low_positions {
        config.emergency_low
    } else {
        config.emergency_high
    }
}

impl SelectiveExcitationState {
    /// The power the exciter takes from the shaft \[W\].
    fn exciter_power(&self) -> f64 {
        // the exciter at an efficiency of 0.85 and its losses running light
        max(self.exciter_voltage * self.field_current, 0.0) / 0.85 + 400.0
    }

    fn update_regulator(&mut self, config: &fiz::SelectiveExcitation, input: &ExcitationInputs) {
        let set_rack = input.set_rack.filter(|_| {
            input.position >= config.regulator_from_position
                && !input.emergency
                && config.regulator_time > 0.0
        });
        let Some(set_rack) = set_rack else {
            // with no regulation the core goes out, the excitation to the full of the setting
            self.core = if config.regulator_time > 0.0 {
                min(1.0, self.core + input.dt / config.regulator_time)
            } else {
                1.0
            };
            return;
        };
        if input.rack > set_rack * (1.0 + config.regulator_dead_band) {
            self.core = max(0.0, self.core - input.dt / config.regulator_time);
        } else if input.rack < set_rack * (1.0 - config.regulator_dead_band) {
            self.core = min(1.0, self.core + input.dt / config.regulator_time);
        }
    }

    /// A step: the electromotive force of the generator \[V\].
    pub(super) fn update(&mut self, circuit: &fiz::SelectiveCircuit, input: &ExcitationInputs) -> f64 {
        if input.dt <= 0.0 {
            return self.emf;
        }
        let config = &circuit.excitation;
        self.update_regulator(config, input);
        // at the most a million of them, for a length of the step which isn't one
        let steps = clamp((input.dt / MAX_STEP).ceil(), 1.0, 1e6);
        let h = input.dt / steps;
        // the resistance of copper from that at 20 degrees
        let field_resistance = config.field_resistance * (235.0 + input.field_temperature) / (235.0 + 20.0);
        let inductance = config.field_time * config.field_resistance;
        let exciter_rpm = input.engine_rpm * config.exciter_ratio;
        self.setting = if input.excited {
            setting(
                circuit,
                input.position,
                input.engine_rpm,
                input.position_rpm,
                self.core,
            )
        } else {
            0.0
        };
        let as_voltage = config.current_ratio * input.current;
        self.signal = max(
            max(input.voltage, as_voltage),
            config.slope * (input.voltage + as_voltage),
        );
        for _ in 0..steps as usize {
            let target = if input.excited && input.emergency {
                emergency_output(config, input.position)
            } else if input.excited && self.setting > 0.0 {
                let asked =
                    config.output_min + config.output_bias + config.gain * (self.setting - self.signal)
                        - config.stabilising_gain * self.stabilising;
                clamp(asked, config.output_min, config.output_max)
            } else {
                0.0
            };
            let previous = self.exciter_voltage;
            self.output += (target - self.output) * min(1.0, h / max(config.time, h));
            // the demagnetising winding is fed whenever the exciter turns
            let demagnetising = if exciter_rpm > 0.0 {
                config.demagnetising_turns * config.demagnetising_current
            } else {
                0.0
            };
            let turns = config.magnetising_turns * self.output - demagnetising;
            let exciter_emf = if config.exciter_rpm > 0.0 {
                exciter_rpm / config.exciter_rpm * config.exciter_emf * math::tanh(turns / config.exciter_at)
            } else {
                0.0
            };
            self.field_current += (exciter_emf
                - (field_resistance + config.exciter_resistance) * self.field_current)
                / inductance
                * h;
            // the field of the generator can't take its current back through the exciter
            self.field_current = max(self.field_current, 0.0);
            self.exciter_voltage = exciter_emf - config.exciter_resistance * self.field_current;
            let rate = (self.exciter_voltage - previous) / h;
            self.stabilising += (rate - self.stabilising) * min(1.0, h / max(config.stabilising_time, h));
        }
        self.emf = generator_emf(config, self.field_current, input.engine_rpm);
        self.emf
    }
}

/// The power on the shaft the load regulator holds at the position \[kW\], on all the motors or on part of them.
pub fn set_power(circuit: &fiz::SelectiveCircuit, position: i32, part_motors: bool) -> f64 {
    row_of(position)
        .and_then(|row| circuit.settings.get(row))
        .map_or(0.0, |setting| {
            if part_motors && setting.emergency_power > 0.0 {
                setting.emergency_power
            } else {
                setting.power
            }
        })
}

impl SelectiveState {
    /// A step by what the vehicle gives, with a motor on each of so many wheelsets: the field of the generator after the
    /// amplistat and its exciter, the current of each motor on its own wheelset.
    pub fn update(
        &mut self,
        circuit: &fiz::SelectiveCircuit,
        motors: usize,
        input: &CircuitInputs,
        engine: &EngineView<'_>,
    ) {
        self.revolutions = input.engine_revolutions;
        let position = input.position;
        // the revolutions set for the position by WWList
        let position_rpm = usize::try_from(position)
            .ok()
            .and_then(|row| engine.position_revolutions.get(row))
            .copied()
            .unwrap_or(0.0);
        // what takes the excitation away: the overspeed relay or the security system, the slip relays, and what the vehicle
        // holds it off by: the pressure switch of the brake pipe (RDW), the oil pressure (RDM2), the load taken off by the
        // temperatures
        let excited =
            input.line_contactors && !input.excitation_cut && !self.motors.slipping && !input.excitation_held;
        // the rack the plunger of the load regulator is set to: that holding the set shaft power at the revolutions of the
        // position, the engine's own needs in it, with GeneratorEff=1 and AuxiliaryPower=0 as the ST44 takes them
        let set_rack = (engine.governor.engaged && position > 0 && position_rpm > 0.0).then(|| {
            engine.map.steady_rack(
                position_rpm / 60.0,
                set_power(circuit, position, input.part_motors)
                    * engine.map.definition().generator_efficiency,
            )
        });
        let emf = self.excitation.update(
            circuit,
            &ExcitationInputs {
                position: if excited { position } else { 0 },
                engine_rpm: 60.0 * input.engine_revolutions,
                position_rpm,
                voltage: self.motors.voltage,
                current: self.motors.current,
                excited,
                emergency: input.emergency_excitation,
                field_temperature: self.motors.generator_temperature,
                rack: engine.governor.rack,
                set_rack,
                dt: input.dt,
            },
        );
        // the line contactors of the motors, those running on part of the motors left out
        let closed: [bool; MAX_MOTORS] = std::array::from_fn(|motor| {
            input.line_contactors && i32::try_from(motor).is_ok_and(|motor| motor < input.powered_axles)
        });
        let motors = motors.min(MAX_MOTORS);
        self.motors.update(
            &circuit.motors,
            &BranchInputs {
                emf,
                closed: &closed[..motors],
                omega: &input.motor_omega[..motors],
                stage: input.stage,
                // the air which cools the machines comes warmer than that outside
                ambient: input.ambient + 5.0,
                dt: input.dt,
            },
        );
        self.stage = input.stage;
    }

    /// The generator by its electromagnetic power and its losses at the revolutions of the engine \[1/s\]: what it takes
    /// from the shaft, without the exciter \[W\].
    pub fn shaft_power_at(&self, circuit: &fiz::SelectiveCircuit, revolutions: f64) -> f64 {
        let omega = TWO_PI * revolutions;
        self.motors.generator_moment(&circuit.motors, omega) * omega
    }

    /// The exciter turns with the engine, and takes what it gives the field \[W\].
    pub fn exciter_power(&self) -> f64 {
        self.excitation.exciter_power()
    }

    /// What both take from the shaft at the revolutions of the last step \[W\].
    pub fn shaft_power(&self, circuit: &fiz::SelectiveCircuit) -> f64 {
        self.shaft_power_at(circuit, self.revolutions)
            + if self.revolutions > 0.0 {
                self.exciter_power()
            } else {
                0.0
            }
    }
}

#[cfg(test)]
mod tests;
