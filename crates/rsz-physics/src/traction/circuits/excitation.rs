// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/sm41/exciterregulation.h, physics/components/sm41/exciterregulation.cpp
//! The exciter of the SM41 with its regulator of carbon piles (S. Bolewski, "Lokomotywy spalinowe serii SM40 i SM41", WKiL
//! 1968, p. 110-128).
//!
//! The exciter feeds the separate winding of the generator. It has three windings: a separate one on a tap of the
//! potentiometer the controller chooses for each position, across the battery; a shunt one on its own voltage; and one
//! against them on the drop of the generator's series winding, which bends the voltage of the generator down with its
//! current. A series tachogenerator driven by the engine, with a bias current from the battery for each position, feeds the
//! coil of the regulator: at its balance current the core stays where it is, over it the two carbon piles across the separate
//! and the shunt winding are let loose and the excitation grows, under it they are pressed and it falls. The engine running
//! faster than the position is meant to is so loaded until it slows down to it: each position holds its revolutions, and with
//! the fill of its step of the engine's governor its power.

use rsz_core::math;
use rsz_vehicle_def::fiz::{ExcitationStep, Exciter};

use crate::traction::num::{clamp, curve_value, max, min};
use crate::types::state_macro::state;

/// The resistance of an open circuit \[ohm\].
const OPEN_CIRCUIT: f64 = 1e9;
/// How near the current of the tachogenerator is looked for.
const TACHO_BISECTIONS: usize = 50;
/// \[A\]
const LEAST_TACHO_CURRENT: f64 = 1e-4;
/// The most the current of the tachogenerator is looked for up to \[A\].
pub(super) const MOST_TACHO_CURRENT: f64 = 8.0;
/// The electromotive force the residual field of the exciter loses for an ampere of excitation turned round \[V/A\].
const REVERSAL_SLOPE: f64 = 90.0;

state! {
    /// The exciter and its regulator (`ExciterRegulation::State` and what it shows).
    pub struct ExciterRegulationState {
        /// The stroke of the core of the regulator: 0 the piles pressed, 1 let loose.
        pub stroke: f64,
        /// The excitation behind the time of the field \[A of the separate winding\].
        pub excitation: f64,
        /// The current of the shunt winding \[A\].
        pub shunt_current: f64,
        /// The voltage on `FeedbackRes` \[V\].
        pub feedback_voltage: f64,
        /// The voltage of the exciter \[V\].
        pub voltage: f64,
        /// The current of the armature into the shunt winding, its pile and their resistors \[A\].
        pub shunt_branch_current: f64,
        /// The stroke with the compliance of the piles.
        pub effective_stroke: f64,
        /// The current of the coil of the regulator \[A\].
        pub coil_current: f64,
        /// The current of the separate winding \[A\].
        pub separate_current: f64,
        /// The excitation the winding against the others takes away \[A\].
        pub series_excitation: f64,
    }
}

/// What a step goes by.
pub(super) struct ExciterInputs {
    /// Of the controller.
    pub position: i32,
    /// The relays of the excitation picked up: the position asks for it and nothing holds it off.
    pub excited: bool,
    /// \[1/min\]
    pub engine_rpm: f64,
    /// \[V\]
    pub battery_voltage: f64,
    /// Of the separate winding of the main generator, which the exciter carries \[A\].
    pub generator_field_current: f64,
    /// Of the main generator \[A\].
    pub generator_current: f64,
    /// Of the main generator, at its temperature \[ohm\].
    pub series_winding_resistance: f64,
    /// `SlipRes` in the circuit.
    pub slip_resistor: bool,
    /// The regulator disconnected (the manual control): the piles carry nothing.
    pub regulator_out: bool,
    /// \[s\]
    pub dt: f64,
}

/// Two resistances in parallel \[ohm\].
fn parallel(first: f64, second: f64) -> f64 {
    first * second / (first + second)
}

/// What the position of the controller sets; past the last one, that.
pub(super) fn step_of(config: &Exciter, position: i32) -> ExcitationStep {
    let last = config.steps.len().saturating_sub(1);
    let index = usize::try_from(position).unwrap_or(0).min(last);
    config.steps.get(index).cloned().unwrap_or_default()
}

/// The resistance of a pile at the stroke \[ohm\].
fn pile_resistance(config: &Exciter, stroke: f64) -> f64 {
    config.pile_min_resistance
        * math::pow(
            config.pile_max_resistance / config.pile_min_resistance,
            clamp(stroke, 0.0, 1.0),
        )
}

/// The current of the tachogenerator at the revolutions of the engine \[A\].
pub(super) fn tacho_current(config: &Exciter, engine_rpm: f64) -> f64 {
    // a series generator on its own circuit: the current at which its electromotive force is the drop on the circuit
    let rpm = engine_rpm * config.gear_ratio;
    let surplus = |current: f64| {
        curve_value(config.tacho_flux.points(), current) * rpm - current * config.tacho_resistance
    };
    if surplus(LEAST_TACHO_CURRENT) <= 0.0 {
        return 0.0;
    }
    if surplus(MOST_TACHO_CURRENT) > 0.0 {
        return MOST_TACHO_CURRENT;
    }
    let (mut low, mut high) = (LEAST_TACHO_CURRENT, MOST_TACHO_CURRENT);
    for _ in 0..TACHO_BISECTIONS {
        let middle = 0.5 * (low + high);
        if surplus(middle) > 0.0 {
            low = middle;
        } else {
            high = middle;
        }
    }
    0.5 * (low + high)
}

impl ExciterRegulationState {
    /// The power the exciter takes from the engine \[W\], carrying the current of the generator's separate winding \[A\].
    pub(super) fn shaft_power(&self, config: &Exciter, generator_field_current: f64) -> f64 {
        self.voltage * (generator_field_current + self.shunt_branch_current) / config.efficiency
    }

    /// The regulator: the stroke of the piles after the step.
    fn update_regulator(&mut self, config: &Exciter, input: &ExciterInputs) {
        if !input.excited || input.regulator_out {
            // no current in the coil; the core stays where the damper left it
            self.coil_current = 0.0;
            return;
        }
        let bias = step_of(config, input.position).bias_current;
        self.coil_current =
            tacho_current(config, input.engine_rpm) + bias * input.battery_voltage / config.battery_voltage;
        let off_balance = self.coil_current - config.balance_current;
        self.stroke = clamp(
            self.stroke + off_balance / max(config.travel_time, 1e-3) * input.dt,
            0.0,
            1.0,
        );
        self.effective_stroke = clamp(self.stroke + config.compliance * off_balance, 0.0, 1.0);
    }

    /// A step.
    pub(super) fn update(&mut self, config: &Exciter, input: &ExciterInputs) {
        if input.dt <= 0.0 {
            return;
        }
        self.update_regulator(config, input);
        let regulating = input.excited && !input.regulator_out;
        let pile = if regulating {
            pile_resistance(config, self.effective_stroke)
        } else {
            OPEN_CIRCUIT
        };

        // the shunt winding with its pile across it, behind its two resistors
        let open_resistor = if input.excited {
            0.0
        } else {
            config.shunt_open_resistor
        };
        let shunt_winding = config.shunt_resistance + open_resistor;
        let shunt_branch =
            parallel(shunt_winding, pile) + config.shunt_series_resistor + config.feedback_resistor;

        // the separate winding with its pile across it: on the tap of the potentiometer, or on the drop of FeedbackRes
        // through its rectifier where that is the higher
        let step = step_of(config, input.position);
        let tap = clamp(step.tap_resistance, 0.0, config.potentiometer);
        let tap_voltage = if input.excited {
            input.battery_voltage * tap / config.potentiometer
        } else {
            0.0
        };
        let tap_source = tap * (config.potentiometer - tap) / config.potentiometer;
        let feed = config.separate_series_resistor
            + if input.slip_resistor {
                config.slip_resistor
            } else {
                0.0
            };
        let separate_branch = parallel(config.separate_resistance, pile);
        let mut feed_current = tap_voltage / (tap_source + feed + separate_branch);
        if input.excited
            && self.feedback_voltage - config.rectifier_drop > tap_voltage - feed_current * tap_source
        {
            feed_current = (self.feedback_voltage - config.rectifier_drop) / (feed + separate_branch);
        }
        self.separate_current = feed_current * pile / (pile + config.separate_resistance);
        self.series_excitation = max(
            input.generator_current * input.series_winding_resistance - config.rectifier_drop,
            0.0,
        ) * config.series_conductance;

        let target = self.separate_current + config.shunt_turns * self.shunt_current - self.series_excitation;
        self.excitation += (target - self.excitation) * min(input.dt / max(config.field_time, 1e-6), 1.0);
        let curve = config.magnetisation.points();
        let rated_emf = if self.excitation >= 0.0 {
            curve_value(curve, self.excitation)
        } else {
            let residual = curve.first().map_or(0.0, |(_, emf)| *emf);
            max(residual + REVERSAL_SLOPE * self.excitation, 0.0)
        };
        let emf = rated_emf * input.engine_rpm * config.gear_ratio / config.rated_speed;
        // the armature carries the separate winding of the main generator and its own shunt branch
        self.voltage = max(
            (emf - config.armature_resistance * input.generator_field_current)
                / (1.0 + config.armature_resistance / shunt_branch),
            0.0,
        );
        self.shunt_branch_current = self.voltage / shunt_branch;
        self.shunt_current = self.shunt_branch_current * pile / (pile + shunt_winding);
        self.feedback_voltage = self.shunt_branch_current * config.feedback_resistor;
    }
}
