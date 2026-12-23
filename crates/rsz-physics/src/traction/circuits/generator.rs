// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/st43/compoundgenerator.h, physics/components/st43/compoundgenerator.cpp
//! The main generator by its windings, as the ST43 and, excited by an exciter, the SM41 have it.
//!
//! A separately excited winding fed from the auxiliary network through the rheostat of the field regulator and the resistors
//! the first positions leave in, with a damping resistor across it; a shunt winding on the generator's own voltage; and a
//! series winding against them, which bends the voltage down with the current up to the short circuit. The electromotive
//! force goes by their ampere-turns together along the magnetisation curve, and with the revolutions.

use rsz_core::math;
use rsz_vehicle_def::fiz::CompoundGenerator;

use super::groups::VoltageSource;
use crate::traction::num::{clamp, curve_slope, curve_value, max, min};
use crate::types::state_macro::state;

/// The temperature coefficient of copper: the resistance goes with 235 + t.
const COPPER_ZERO: f64 = 235.0;
/// The exponent of the constant losses by the revolutions.
const CONSTANT_LOSS_EXPONENT: f64 = 1.5;
/// The temperature the resistance of a winding is given at \[degrees C\].
const REFERENCE_TEMPERATURE: f64 = 20.0;

state! {
    /// The generator (`CompoundGenerator::State`).
    pub struct CompoundGeneratorState {
        /// The current of the separate field \[A\].
        pub field_current: f64,
        /// The current of the shunt field \[A\].
        pub shunt_current: f64,
        /// The temperature of the armature \[degrees C\].
        pub temperature: f64 = REFERENCE_TEMPERATURE,
    }
}

/// What a step of the windings goes by.
pub(super) struct FieldInputs {
    /// Of the auxiliary network \[V\].
    pub supply_voltage: f64,
    /// The contactor of the excitation closed.
    pub excited: bool,
    /// Of the field regulator \[ohm\].
    pub rheostat: f64,
    /// Of the controller: the first ones leave their resistors in.
    pub position: i32,
    /// No group of motors is disconnected.
    pub all_groups: bool,
    /// Of the generator, the step before \[V\].
    pub terminal_voltage: f64,
    /// \[s\]
    pub dt: f64,
}

/// The resistance of the circuit of the separate winding outside it \[ohm\].
fn external_resistance(config: &CompoundGenerator, rheostat: f64, position: i32, all_groups: bool) -> f64 {
    let mut resistance = config.fixed_resistance + rheostat;
    if position <= 1 {
        resistance += config.start_resistance1;
    }
    if position <= 2 {
        resistance += config.start_resistance2;
    }
    if !all_groups {
        resistance += config.group_out_resistance;
    }
    resistance
}

/// The voltage the auxiliary network gives the separate winding at the revolutions of the generator \[V\].
pub(super) fn supply_voltage(config: &CompoundGenerator, generator_rpm: f64) -> f64 {
    if config.field_voltage_speed <= 0.0 {
        return config.field_voltage;
    }
    config.field_voltage * clamp(generator_rpm / config.field_voltage_speed, 0.0, 1.0)
}

/// The electromotive force at the rated speed \[V\] by the excitation.
fn rated_emf(config: &CompoundGenerator, excitation: f64) -> f64 {
    let curve = config.magnetisation.points();
    if curve.len() > 1 {
        // the excitation turned round takes the residual field down, the generator giving no voltage the other way
        let turned = min(excitation, 0.0) * curve_slope(curve, 0.0);
        return max(curve_value(curve, max(excitation, 0.0)) + turned, 0.0);
    }
    let magnitude = excitation.abs();
    let rise = config.emf_saturation * math::tanh(magnitude / config.emf_knee) + config.emf_slope * magnitude;
    // the series winding stronger than the others turns the field round against the residual one
    if excitation >= 0.0 {
        config.emf_residual + rise
    } else {
        config.emf_residual - rise
    }
}

/// The slope of that force by the excitation \[V/A\].
fn rated_emf_slope(config: &CompoundGenerator, excitation: f64) -> f64 {
    let curve = config.magnetisation.points();
    if curve.len() > 1 {
        return curve_slope(curve, max(excitation, 0.0));
    }
    let cosh = math::cosh(excitation / config.emf_knee);
    config.emf_saturation / config.emf_knee / (cosh * cosh) + config.emf_slope
}

/// The losses which don't go with the load \[W\].
fn constant_loss(config: &CompoundGenerator, generator_rpm: f64) -> f64 {
    config.constant_loss * speed_share_of_losses(config, generator_rpm)
}

fn speed_share_of_losses(config: &CompoundGenerator, generator_rpm: f64) -> f64 {
    math::pow(
        max(generator_rpm, 0.0) / config.rated_speed,
        CONSTANT_LOSS_EXPONENT,
    )
}

impl CompoundGeneratorState {
    /// The resistance of the separate winding at the temperature it runs at \[ohm\].
    fn field_winding_resistance(&self, config: &CompoundGenerator) -> f64 {
        let temperature = if config.windings_follow_armature {
            self.temperature
        } else {
            config.field_temperature
        };
        config.field_resistance * (COPPER_ZERO + temperature) / (COPPER_ZERO + REFERENCE_TEMPERATURE)
    }

    /// The resistance of the circuit of the shunt winding \[ohm\]; 0, no shunt winding.
    fn shunt_circuit_resistance(&self, config: &CompoundGenerator, excited: bool) -> f64 {
        if config.shunt_resistance <= 0.0 {
            return 0.0;
        }
        let temperature = if config.windings_follow_armature {
            self.temperature
        } else {
            REFERENCE_TEMPERATURE
        };
        let winding = config.shunt_winding_resistance * (COPPER_ZERO + temperature)
            / (COPPER_ZERO + REFERENCE_TEMPERATURE);
        config.shunt_resistance
            + winding
            + if excited {
                0.0
            } else {
                config.shunt_open_resistance
            }
    }

    /// The resistance of the series winding \[ohm\] at its temperature now.
    pub(super) fn series_winding_resistance(&self, config: &CompoundGenerator) -> f64 {
        config.series_winding_resistance * (COPPER_ZERO + self.temperature)
            / (COPPER_ZERO + REFERENCE_TEMPERATURE)
    }

    fn update_shunt(&mut self, config: &CompoundGenerator, excited: bool, terminal_voltage: f64, dt: f64) {
        let shunt = self.shunt_circuit_resistance(config, excited);
        if shunt > 0.0 {
            self.shunt_current +=
                (max(terminal_voltage, 0.0) / shunt - self.shunt_current) * dt / (config.shunt_time + dt);
        }
    }

    /// A step of the currents of the separate and the shunt winding.
    pub(super) fn update_field(&mut self, config: &CompoundGenerator, input: &FieldInputs) {
        let dt = input.dt;
        if dt <= 0.0 {
            return;
        }
        let winding = self.field_winding_resistance(config);
        // the time of the winding stays as its resistance grows with the temperature
        let inductance = config.field_time * winding;
        let damped = config.damping_resistance > 0.0;
        self.field_current = if input.excited && input.supply_voltage > 0.0 {
            let external = max(
                external_resistance(config, input.rheostat, input.position, input.all_groups),
                1e-6,
            );
            // implicit: the winding and its damping resistor together behind the external resistance
            let conductance = 1.0 / external
                + if damped {
                    1.0 / config.damping_resistance
                } else {
                    0.0
                };
            (inductance / dt * self.field_current + input.supply_voltage / external / conductance)
                / (inductance / dt + winding + 1.0 / conductance)
        } else if damped {
            // the field dies away through the damping resistor
            inductance / dt * self.field_current / (inductance / dt + winding + config.damping_resistance)
        } else {
            0.0
        };
        self.update_shunt(config, input.excited, input.terminal_voltage, dt);
    }

    /// The same with the separate winding on the terminals of an exciter giving the voltage \[V\]: with no voltage its
    /// current dies away through the exciter. Excited, the relay of the excitation shorts `ShuntOpenRes`.
    pub(super) fn update_field_from_exciter(
        &mut self,
        config: &CompoundGenerator,
        exciter_voltage: f64,
        excited: bool,
        terminal_voltage: f64,
        dt: f64,
    ) {
        if dt <= 0.0 {
            return;
        }
        let winding = self.field_winding_resistance(config);
        // implicit, steady with any step; the time of the winding stays as its resistance grows with the temperature
        let inductance = config.field_time * winding;
        self.field_current =
            (inductance / dt * self.field_current + max(exciter_voltage, 0.0)) / (inductance / dt + winding);
        self.update_shunt(config, excited, terminal_voltage, dt);
    }

    /// The excitation \[A of the separate winding\] with the current of the armature given.
    fn excitation(&self, config: &CompoundGenerator, armature_current: f64) -> f64 {
        let kiloamperes = 0.001 * armature_current;
        self.field_current + config.shunt_turns * self.shunt_current
            - config.series_turns * armature_current
            - config.armature_reaction_square * kiloamperes * kiloamperes
    }

    /// The electromotive force \[V\] at the revolutions of the generator and the current of the armature.
    pub fn emf(&self, config: &CompoundGenerator, generator_rpm: f64, armature_current: f64) -> f64 {
        generator_rpm / config.rated_speed * rated_emf(config, self.excitation(config, armature_current))
    }

    /// Its slope by the current of the armature \[V/A\], not over 0.
    fn emf_slope(&self, config: &CompoundGenerator, generator_rpm: f64, armature_current: f64) -> f64 {
        // the excitation the current of the armature takes away for each of its amperes
        let demagnetising = config.series_turns + 2.0e-6 * config.armature_reaction_square * armature_current;
        -generator_rpm / config.rated_speed
            * demagnetising
            * rated_emf_slope(config, self.excitation(config, armature_current))
    }

    /// The resistance of the circuit of the armature \[ohm\] at its temperature now.
    fn armature_resistance(&self, config: &CompoundGenerator) -> f64 {
        config.armature_resistance * (COPPER_ZERO + self.temperature)
            / (COPPER_ZERO + config.armature_temperature)
    }

    /// The voltage at the terminals \[V\].
    pub fn terminal_voltage(
        &self,
        config: &CompoundGenerator,
        generator_rpm: f64,
        armature_current: f64,
    ) -> f64 {
        self.emf(config, generator_rpm, armature_current)
            - self.armature_resistance(config) * armature_current
            - if armature_current > 0.0 {
                config.brush_drop
            } else {
                0.0
            }
    }

    /// The losses of the iron and the bearings \[W\] by the electromotive force, `GeneratorIronLoss:`.
    fn iron_loss(&self, config: &CompoundGenerator, generator_rpm: f64, armature_current: f64) -> f64 {
        let curve = config.iron_loss.points();
        if curve.len() < 2 {
            return 0.0;
        }
        curve_value(
            curve,
            rated_emf(config, self.excitation(config, armature_current)),
        ) * speed_share_of_losses(config, generator_rpm)
    }

    /// The power the generator takes from the shaft of the engine \[W\], giving the current at the revolutions of the
    /// generator.
    pub fn shaft_power(&self, config: &CompoundGenerator, generator_rpm: f64, armature_current: f64) -> f64 {
        (self.emf(config, generator_rpm, armature_current) * armature_current
            + constant_loss(config, generator_rpm)
            + self.iron_loss(config, generator_rpm, armature_current))
            / config.gear_efficiency
    }

    /// The temperature of the armature follows the heat of its current, in the air of the ambient temperature
    /// \[degrees C\], cooled `cooling` times as well as at the continuous rating.
    pub(super) fn heat(
        &mut self,
        config: &CompoundGenerator,
        armature_current: f64,
        ambient: f64,
        dt: f64,
        cooling: f64,
    ) {
        // the winding which heats the armature: with HeatRes its own, growing with its temperature, the continuous rating
        // reaching TempRise over the air of 20 deg C
        let (heating, rated) = if config.heat_resistance > 0.0 {
            // the sums in the order of the original, or the last bit differs
            let reference = COPPER_ZERO + REFERENCE_TEMPERATURE;
            (
                config.heat_resistance * (COPPER_ZERO + self.temperature) / reference,
                config.heat_resistance * (reference + config.temperature_rise) / reference,
            )
        } else {
            (config.armature_resistance, config.armature_resistance)
        };
        let rated_cooling = config.rated_current * config.rated_current * rated / config.temperature_rise;
        if rated_cooling <= 0.0 || config.thermal_time <= 0.0 {
            return;
        }
        let heat = armature_current * armature_current * heating;
        self.temperature += (heat - rated_cooling * cooling * (self.temperature - ambient))
            / (rated_cooling * config.thermal_time)
            * dt;
    }
}

/// The generator at its revolutions, as the groups of motors take it.
pub(super) struct GeneratorSource<'a> {
    pub config: &'a CompoundGenerator,
    pub generator: &'a CompoundGeneratorState,
    pub rpm: f64,
}

impl VoltageSource for GeneratorSource<'_> {
    fn voltage(&self, current: f64) -> f64 {
        self.generator.terminal_voltage(self.config, self.rpm, current)
    }

    fn slope(&self, current: f64) -> f64 {
        self.generator.emf_slope(self.config, self.rpm, current)
            - self.generator.armature_resistance(self.config)
    }

    fn open_voltage(&self) -> f64 {
        self.generator.emf(self.config, self.rpm, 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> CompoundGenerator {
        CompoundGenerator {
            emf_residual: 10.0,
            emf_saturation: 900.0,
            emf_knee: 12.0,
            emf_slope: 4.0,
            series_turns: 0.006,
            shunt_turns: 1.5,
            armature_resistance: 0.01,
            field_resistance: 5.0,
            field_time: 0.8,
            fixed_resistance: 2.0,
            start_resistance1: 30.0,
            start_resistance2: 15.0,
            group_out_resistance: 7.0,
            shunt_resistance: 260.0,
            shunt_time: 0.4,
            constant_loss: 9000.0,
            rated_current: 2000.0,
            field_voltage_speed: 500.0,
            ..Default::default()
        }
    }

    #[test]
    fn the_first_positions_leave_their_resistors_in() {
        let config = config();
        for (position, all_groups, resistance) in [
            (1, true, 57.0),
            (2, true, 27.0),
            (3, true, 12.0),
            (3, false, 19.0),
        ] {
            assert_eq!(
                external_resistance(&config, 10.0, position, all_groups),
                resistance
            );
        }
        assert_eq!(supply_voltage(&config, 250.0), 85.0);
        assert_eq!(supply_voltage(&config, 900.0), 170.0);
    }

    fn field(config: &CompoundGenerator, state: &mut CompoundGeneratorState, excited: bool, dt: f64) {
        state.update_field(
            config,
            &FieldInputs {
                supply_voltage: 170.0,
                excited,
                rheostat: 10.0,
                position: 5,
                all_groups: true,
                terminal_voltage: 520.0,
                dt,
            },
        );
    }

    #[test]
    fn the_field_settles_at_the_current_of_its_circuit_and_dies_away_through_the_damping_resistor() {
        let mut config = config();
        let mut state = CompoundGeneratorState::default();
        field(&config, &mut state, true, 1e9);
        assert!((state.field_current - 170.0 / 17.0).abs() < 1e-6);
        assert!((state.shunt_current - 2.0).abs() < 1e-6);
        let mut damped = state.clone();
        field(&config, &mut state, false, 0.1);
        assert_eq!(state.field_current, 0.0);
        config.damping_resistance = 20.0;
        field(&config, &mut damped, false, 0.1);
        // 0.8 s * 5 ohm of the inductance against the winding and the resistor
        assert!((damped.field_current - 10.0 * 40.0 / 65.0).abs() < 1e-6);
    }

    #[test]
    fn the_voltage_bends_down_with_the_current_and_has_the_slope_it_says() {
        let config = config();
        let state = CompoundGeneratorState {
            field_current: 15.0,
            shunt_current: 2.5,
            temperature: 60.0,
        };
        let source = GeneratorSource {
            config: &config,
            generator: &state,
            rpm: 900.0,
        };
        assert!(
            source.voltage(2000.0) < source.voltage(1000.0) && source.voltage(1000.0) < source.open_voltage()
        );
        for current in [500.0, 1500.0, 2500.0] {
            let slope = (source.voltage(current + 0.5) - source.voltage(current - 0.5)) / 1.0;
            assert!((slope - source.slope(current)).abs() < 1e-5, "at {current} A");
        }
        // the current turned round by the series winding takes the residual field down
        assert!(rated_emf(&config, -5.0) < 0.0);
    }

    #[test]
    fn a_measured_curve_goes_before_the_formula() {
        let mut config = config();
        config.magnetisation = curve(&[(0.0, 20.0), (10.0, 420.0), (20.0, 620.0)]);
        assert_eq!(rated_emf(&config, 5.0), 220.0);
        assert_eq!(rated_emf(&config, -0.25), 10.0);
        assert_eq!(rated_emf(&config, -5.0), 0.0);
        assert_eq!(rated_emf_slope(&config, -5.0), 40.0);
        assert_eq!(rated_emf_slope(&config, 15.0), 20.0);
    }

    fn curve(points: &[(f64, f64)]) -> rsz_vehicle_def::fiz::Curve {
        let mut curve = rsz_vehicle_def::fiz::Curve::default();
        for (argument, value) in points {
            curve.insert(*argument, *value);
        }
        curve
    }

    #[test]
    fn at_the_rated_current_it_warms_up_to_its_rise() {
        for heat_resistance in [0.0, 0.007] {
            let config = CompoundGenerator {
                heat_resistance,
                ..config()
            };
            let mut state = CompoundGeneratorState::default();
            for _ in 0..40_000 {
                state.heat(&config, 2000.0, 20.0, 1.0, 1.0);
            }
            assert!((state.temperature - 75.0).abs() < 0.01, "{}", state.temperature);
        }
    }
}
