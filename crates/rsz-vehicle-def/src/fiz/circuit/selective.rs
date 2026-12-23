// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/st44/selectiveexcitation.h, physics/components/st44/tractioncircuit.h, physics/components/st44/maincircuit.cpp
//! The excitation of a generator by an amplistat, and the circuit with a branch for each motor.

use rsz_text::leading_f64;

use super::super::line::{At, Line};
use super::super::tables::Row;
use super::Vehicle;
use crate::macros::data;

data! {
    /// `DEExcitation:`, `DEMotors:` and `DEExcitationSettings:`
    pub struct SelectiveCircuit {
        /// The excitation.
        pub excitation: SelectiveExcitation,
        /// The motors.
        pub motors: BranchedMotors,
        /// The rows of `DEExcitationSettings:` by the position of the controller, [`SelectiveCircuit::POSITIONS`] at the most.
        pub settings: Vec<ExcitationSetting>,
    }

    /// What the load regulator holds at a position of the controller.
    pub struct ExcitationSetting {
        /// The setting of the amplistat [V], where the position has none by the revolutions.
        pub low_setting: f64,
        /// The power on the shaft [kW].
        pub power: f64,
        /// The same running on part of the motors [kW]; 0, `power`.
        pub emergency_power: f64,
    }

    /// `DEExcitation:`: the amplistat with its selective node, the exciter and the field of the generator.
    pub struct SelectiveExcitation {
        /// `SelectiveExcitation=Yes`.
        pub enabled: bool,
        /// The ratio of the voltage to the current of the limits [V/A].
        pub current_ratio: f64 = 0.0926,
        /// The share of the sloping piece.
        pub slope: f64 = 0.717,
        /// The setting by the revolutions: `setting_a + setting_b * n` [V].
        pub setting_a: f64 = -182.9,
        /// See `setting_a` [V min].
        pub setting_b: f64 = 1.0095,
        /// The position from which it holds.
        pub setting_from_position: i32 = 4,
        /// The share of the setting the regulating winding takes.
        pub regulating_share: f64 = 0.187,
        /// The position from which the load regulator works.
        pub regulator_from_position: i32 = 4,
        /// The time of its whole stroke [s].
        pub regulator_time: f64 = 6.0,
        /// The share of the rack it doesn't move for.
        pub regulator_dead_band: f64 = 0.01,
        /// The least output of the amplistat [A].
        pub output_min: f64 = 0.5,
        /// The greatest output [A].
        pub output_max: f64 = 8.5,
        /// The bias [A].
        pub output_bias: f64 = 4.25,
        /// The gain [A/V].
        pub gain: f64 = 0.25,
        /// The time with the field of the exciter [s].
        pub time: f64 = 0.15,
        /// The gain of the stabilising transformer [A s/V].
        pub stabilising_gain: f64 = 0.12,
        /// Its time [s].
        pub stabilising_time: f64 = 0.3,
        /// The turns of the magnetising winding of the exciter.
        pub magnetising_turns: f64 = 188.0,
        /// The turns of the demagnetising one.
        pub demagnetising_turns: f64 = 140.0,
        /// The current of that one [A].
        pub demagnetising_current: f64 = 1.3,
        /// The electromotive force of the exciter: `exciter_emf * tanh(AT / exciter_at)` [V].
        pub exciter_emf: f64 = 240.0,
        /// See `exciter_emf` [A].
        pub exciter_at: f64 = 1200.0,
        /// The revolutions it is given at [1/min].
        pub exciter_rpm: f64 = 1800.0,
        /// The revolutions of the exciter to those of the engine.
        pub exciter_ratio: f64 = 2.408,
        /// The resistance of its armature [ohm].
        pub exciter_resistance: f64 = 0.08,
        /// The resistance of the field of the generator at 20 deg C [ohm].
        pub field_resistance: f64 = 1.2,
        /// The time of the field there [s].
        pub field_time: f64 = 0.9,
        /// The electromotive force of the generator: `emf_a * tanh(I / emf_b) + emf_c * I` [V].
        pub emf_a: f64 = 687.5,
        /// See `emf_a` [A].
        pub emf_b: f64 = 120.0,
        /// See `emf_a` [V/A].
        pub emf_c: f64 = 0.8,
        /// The revolutions it is given at [1/min].
        pub generator_rpm: f64 = 750.0,
        /// The current of the emergency excitation on the first positions [A].
        pub emergency_low: f64 = 1.0,
        /// The same on the others [A].
        pub emergency_high: f64 = 4.6,
        /// How many the first positions are.
        pub emergency_low_positions: i32 = 2,
    }

    /// `DEMotors:`: a branch for each motor on the generator.
    pub struct BranchedMotors {
        /// Whether the section is there.
        pub enabled: bool,
        /// The magnetisation at full field: `flux_a * tanh(I / flux_b) + flux_c * I`.
        pub flux_a: f64 = 4.4895,
        /// See `flux_a`.
        pub flux_b: f64 = 250.2,
        /// See `flux_a`.
        pub flux_c: f64 = 0.003474,
        /// The share of the field at each stage of shunting, the first is the full one.
        pub field_share: [f64; 3] = [1.0, 0.486, 0.281],
        /// The shunts of the stages [ohm]; 0, the share is as given.
        pub shunt_resistance: [f64; 3],
        /// The resistance of the armature at 15 deg C [ohm].
        pub armature_resistance: f64 = 0.02112,
        /// The resistance of the field there [ohm].
        pub field_resistance: f64 = 0.0105,
        /// The inductance of a branch [H].
        pub inductance: f64 = 0.0045,
        /// The drop on the brushes of a motor [V].
        pub brush_drop: f64 = 2.0,
        /// The losses of a motor which don't change [W].
        pub constant_loss: f64 = 7000.0,
        /// The revolutions from which they are whole [1/min].
        pub min_loss_rpm: f64 = 300.0,
        /// The resistance of the armature of the generator at 20 deg C [ohm].
        pub generator_resistance: f64 = 0.0019,
        /// The drop on its brushes [V].
        pub generator_brush_drop: f64 = 2.0,
        /// Its losses at `generator_rpm` and 500 V [W].
        pub generator_constant_loss: f64 = 30000.0,
        /// Its rated revolutions [1/min].
        pub generator_rpm: f64 = 750.0,
        /// The heat capacity of a motor [J/K].
        pub motor_capacity: f64 = 499_100.0,
        /// The time of its heating [s].
        pub motor_time: f64 = 3600.0,
        /// The heat capacity of the generator [J/K].
        pub generator_capacity: f64 = 1_021_200.0,
        /// What it gives off [W/K].
        pub generator_conductance: f64 = 1600.0,
        /// The voltage of the bridge of a pair of motors the slip relay picks up at [V]; 0, none.
        pub slip_relay_voltage: f64,
        /// The share of it the relay drops out at.
        pub slip_relay_return: f64 = 0.85,
    }
}

impl SelectiveCircuit {
    /// How many positions of the controller the settings hold.
    pub const POSITIONS: usize = 33;

    /// Reads `DEExcitation:`.
    pub(super) fn read_excitation(&mut self, line: &Line) {
        let config = &mut self.excitation;
        line.set(&mut config.enabled, "SelectiveExcitation");
        line.positive(&mut config.current_ratio, "CurrentRatio");
        line.positive(&mut config.slope, "Slope");
        line.set(&mut config.setting_a, "SettingA");
        line.not_negative(&mut config.setting_b, "SettingB");
        line.set(&mut config.setting_from_position, "SettingFromPosition");
        line.not_negative(&mut config.regulating_share, "RegulatingShare");
        line.set(&mut config.regulator_from_position, "RegulatorFromPosition");
        line.not_negative(&mut config.regulator_time, "RegulatorTime");
        line.not_negative(&mut config.regulator_dead_band, "RegulatorDeadBand");
        line.not_negative(&mut config.output_min, "AmplistatMin");
        line.positive(&mut config.output_max, "AmplistatMax");
        line.not_negative(&mut config.output_bias, "AmplistatBias");
        line.positive(&mut config.gain, "AmplistatGain");
        line.positive(&mut config.time, "AmplistatTime");
        line.not_negative(&mut config.stabilising_gain, "StabilisingGain");
        line.positive(&mut config.stabilising_time, "StabilisingTime");
        line.positive(&mut config.magnetising_turns, "MagnetisingTurns");
        line.not_negative(&mut config.demagnetising_turns, "DemagnetisingTurns");
        line.not_negative(&mut config.demagnetising_current, "DemagnetisingCurrent");
        line.positive(&mut config.exciter_emf, "ExciterEmf");
        line.positive(&mut config.exciter_at, "ExciterAT");
        line.positive(&mut config.exciter_rpm, "ExciterRpm");
        line.positive(&mut config.exciter_ratio, "ExciterRatio");
        line.not_negative(&mut config.exciter_resistance, "ExciterRes");
        line.positive(&mut config.field_resistance, "GenFieldRes");
        line.positive(&mut config.field_time, "GenFieldTimeConst");
        line.not_negative(&mut config.emf_a, "EmfA");
        line.positive(&mut config.emf_b, "EmfB");
        line.not_negative(&mut config.emf_c, "EmfC");
        line.positive(&mut config.generator_rpm, "GenRpm");
        line.not_negative(&mut config.emergency_low, "EmergencyLow");
        line.not_negative(&mut config.emergency_high, "EmergencyHigh");
        line.set(&mut config.emergency_low_positions, "EmergencyLowPositions");
    }

    /// Reads `DEMotors:`.
    pub(super) fn read_motors(&mut self, line: &Line) {
        let config = &mut self.motors;
        config.enabled = true;
        line.positive(&mut config.flux_a, "FluxA");
        line.positive(&mut config.flux_b, "FluxB");
        line.not_negative(&mut config.flux_c, "FluxC");
        for (slot, share) in config
            .field_share
            .iter_mut()
            .skip(1)
            .zip(numbers(line, "FieldShare"))
        {
            *slot = share.clamp(0.01, 1.0);
        }
        for (slot, shunt) in config
            .shunt_resistance
            .iter_mut()
            .skip(1)
            .zip(numbers(line, "ShuntRes"))
        {
            *slot = shunt.max(0.0);
        }
        line.positive(&mut config.armature_resistance, "ArmatureRes");
        line.not_negative(&mut config.field_resistance, "FieldRes");
        line.positive(&mut config.inductance, "Inductance");
        line.not_negative(&mut config.brush_drop, "BrushDrop");
        line.not_negative(&mut config.constant_loss, "ConstantLoss");
        line.positive(&mut config.min_loss_rpm, "MinLossRpm");
        line.not_negative(&mut config.generator_resistance, "GenArmatureRes");
        line.not_negative(&mut config.generator_brush_drop, "GenBrushDrop");
        line.not_negative(&mut config.generator_constant_loss, "GenConstantLoss");
        line.positive(&mut config.generator_rpm, "GenRatedRpm");
        line.not_negative(&mut config.motor_capacity, "MotorHeatCapacity");
        line.positive(&mut config.motor_time, "MotorHeatTime");
        line.not_negative(&mut config.generator_capacity, "GenHeatCapacity");
        line.not_negative(&mut config.generator_conductance, "GenHeatConductance");
        line.not_negative(&mut config.slip_relay_voltage, "SlipRelayVoltage");
        line.not_negative(&mut config.slip_relay_return, "SlipRelayReturn");
    }

    /// Reads a row of `DEExcitationSettings:`.
    pub(super) fn read_setting(&mut self, row: &mut Row) {
        if !row.has(3, "position, setting and power") {
            return;
        }
        let position: i32 = row.number();
        let (setting, power): (f64, f64) = (row.number(), row.number());
        let Some(index) = usize::try_from(position)
            .ok()
            .filter(|index| *index < Self::POSITIONS)
        else {
            row.at().warning(format!(
                "DEExcitationSettings: position {position} is out of the range 0-{}; the row is left out",
                Self::POSITIONS - 1
            ));
            return;
        };
        if self.settings.len() <= index {
            self.settings.resize(index + 1, ExcitationSetting::default());
        }
        if let Some(slot) = self.settings.get_mut(index) {
            slot.low_setting = setting.max(0.0);
            slot.power = power.max(0.0);
            if let Some(emergency) = row.number_if_any::<f64>() {
                slot.emergency_power = emergency.max(0.0);
            }
        }
    }

    /// Mends what can't work, and tells what is missing.
    pub(super) fn complete(&mut self, vehicle: &Vehicle, at: &At) -> Result<(), String> {
        let motors = &mut self.motors;
        if !(motors.slip_relay_return > 0.0 && motors.slip_relay_return <= 1.0) {
            at.warning(format!(
                "DEMotors: SlipRelayReturn={} is not over 0 and at most 1, 0.85 taken",
                motors.slip_relay_return
            ));
            motors.slip_relay_return = 0.85;
        }
        let excitation = &mut self.excitation;
        if excitation.output_min > excitation.output_max {
            let defaults = SelectiveExcitation::default();
            at.warning(format!(
                "DEExcitation: AmplistatMin={} is over AmplistatMax={}, the defaults {} and {} taken",
                excitation.output_min, excitation.output_max, defaults.output_min, defaults.output_max
            ));
            excitation.output_min = defaults.output_min;
            excitation.output_max = defaults.output_max;
        }
        let last = usize::try_from(vehicle.positions).ok().filter(|last| *last > 0);
        let settings = last
            .and_then(|last| self.settings.get(last))
            .is_some_and(|setting| setting.power > 0.0);
        let needed = [
            (
                self.excitation.enabled,
                "DEExcitation: with SelectiveExcitation=Yes",
            ),
            (self.motors.enabled, "DEMotors:"),
            (vehicle.governor, "DieselTorqueModel=Yes"),
            (settings, "DEExcitationSettings: up to the last position"),
        ];
        let missing: Vec<&str> = needed
            .iter()
            .filter(|(has, _)| !has)
            .map(|(_, what)| *what)
            .collect();
        if missing.is_empty() {
            Ok(())
        } else {
            Err(missing.join(", "))
        }
    }
}

/// The numbers of a key separated by `|`; what isn't a number is 0.
fn numbers(line: &Line, key: &str) -> Vec<f64> {
    let read = |text: &str| leading_f64(text).map_or(0.0, |(value, _)| value);
    line.list(key, '|').into_iter().map(read).collect()
}
