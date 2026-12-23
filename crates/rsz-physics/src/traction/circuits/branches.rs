// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/st44/tractioncircuit.h, physics/components/st44/tractioncircuit.cpp
//! The motors of the ST44, each a branch of its own on the generator, with its own current, temperature and moment
//! (`DEMotors:`; E. Domański, Z. Ożóg, "Lokomotywy spalinowe serii ST44", WKiŁ 1984, ch. 5).
//!
//! ```text
//! U = E - Rg(T) I - dUg,  I = sum Ik
//! L dIk/dt = U - kPhi(F) wk - (Ra + alpha Rf)(T) Ik - dUm,  F = alpha Ik
//! Mk = kPhi(F) Ik - Pconst / wk
//! ```
//!
//! `alpha` is the share of the current in the field at a stage of shunting. The branches are integrated implicitly, the
//! electromotive force linearised in the current, so a step of the vehicle holds however stiff the motors are at speed. The
//! slip relays compare the voltages of the bridges of pairs of motors: the drop on their fields; a pair with a branch open,
//! running on part of the motors, has none.

use rsz_core::math;
use rsz_vehicle_def::fiz::BranchedMotors;

use super::MAX_MOTORS;
use crate::traction::num::{max, min};
use crate::types::TWO_PI;
use crate::types::state_macro::state;

/// The current of a branch under which it is taken as none \[A\].
const SMALLEST_CURRENT: f64 = 0.5;
/// How fast the current of an open branch dies away through its arc chute \[s\].
const OPEN_TIME: f64 = 0.02;

state! {
    /// The motors on the generator (`TractionCircuit::State` and their moments).
    pub struct TractionCircuitState {
        /// The current of each motor \[A\]; as many as the circuit has, none before its first step.
        pub currents: Vec<f64>,
        /// The temperature of each motor \[degrees C\].
        pub temperatures: Vec<f64>,
        /// The moment of each motor \[N m\], in the direction it drives in.
        pub moments: Vec<f64>,
        /// The temperature of the generator \[degrees C\].
        pub generator_temperature: f64 = 20.0,
        /// The slip relays picked up.
        pub slipping: bool,
        /// The voltage of the generator \[V\], which the excitation goes by in the next step.
        pub voltage: f64,
        /// Its current \[A\].
        pub current: f64,
        /// Its electromotive force \[V\].
        pub emf: f64,
    }
}

/// What a step goes by.
pub(super) struct BranchInputs<'a> {
    /// Of the generator \[V\].
    pub emf: f64,
    /// The line contactor of each motor.
    pub closed: &'a [bool],
    /// The angular speed of each motor in the direction it drives \[rad/s\].
    pub omega: &'a [f64],
    /// Of field shunting.
    pub stage: i32,
    /// Of the air cooling the machines \[degrees C\].
    pub ambient: f64,
    /// \[s\]
    pub dt: f64,
}

/// The resistance of copper at the temperature, from that at the temperature it is given at.
fn copper(resistance: f64, from: f64, temperature: f64) -> f64 {
    resistance * (235.0 + temperature) / (235.0 + from)
}

/// The voltage of the generator of the electromotive force on the branches of currents `I = a U + b`: a branch whose current
/// would go back is held at none, so it is left out and the voltage found again without it.
fn solve_voltage(emf: f64, brush_drop: f64, resistance: f64, a: &mut [f64], b: &mut [f64]) -> f64 {
    let mut voltage = max(emf, 0.0);
    for _ in 0..=a.len() {
        let sum_a: f64 = a.iter().fold(0.0, |sum, each| sum + each);
        if sum_a <= 0.0 {
            return max(emf, 0.0);
        }
        let sum_b: f64 = b.iter().fold(0.0, |sum, each| sum + each);
        voltage = (emf - brush_drop - resistance * sum_b) / (1.0 + resistance * sum_a);
        if emf <= 0.0 {
            voltage = max(voltage, 0.0);
        }
        let mut left = false;
        for (a, b) in a.iter_mut().zip(b.iter_mut()) {
            if *a > 0.0 && *a * voltage + *b < 0.0 {
                (*a, *b) = (0.0, 0.0);
                left = true;
            }
        }
        if !left {
            break;
        }
    }
    voltage
}

/// The share of the current in the field at the stage, with the field at the temperature.
fn share(config: &BranchedMotors, stage: i32, temperature: f64) -> f64 {
    let stage = usize::try_from(stage)
        .unwrap_or(0)
        .min(config.field_share.len() - 1);
    let shunt = config.shunt_resistance[stage];
    if stage > 0 && shunt > 0.0 {
        // the shunt (fechral, its resistance all but steady with the heat) and the copper of the field in parallel
        let field = copper(config.field_resistance, 15.0, temperature);
        return shunt / (shunt + field);
    }
    config.field_share[stage]
}

/// The flux of a motor \[N m/A\] at the current, the stage and the temperature of its field.
pub(super) fn flux(config: &BranchedMotors, current: f64, stage: i32, temperature: f64) -> f64 {
    let field = share(config, stage, temperature) * current.abs();
    config.flux_a * math::tanh(field / config.flux_b) + config.flux_c * field
}

/// The resistance of the field at the stage and temperature, its shunt in parallel \[ohm\].
pub(super) fn field_resistance(config: &BranchedMotors, stage: i32, temperature: f64) -> f64 {
    // the field with its shunt in parallel takes the share alpha of the current: its resistance is alpha Rf
    share(config, stage, temperature) * copper(config.field_resistance, 15.0, temperature)
}

/// The resistance of a branch at the stage and temperature \[ohm\].
pub(super) fn branch_resistance(config: &BranchedMotors, stage: i32, temperature: f64) -> f64 {
    copper(config.armature_resistance, 15.0, temperature) + field_resistance(config, stage, temperature)
}

impl TractionCircuitState {
    /// The motors as cold and without current, at the temperature.
    pub(super) fn reset(&mut self, motors: usize, temperature: f64) {
        *self = Self {
            currents: vec![0.0; motors],
            temperatures: vec![temperature; motors],
            moments: vec![0.0; motors],
            generator_temperature: temperature,
            emf: self.emf,
            ..Self::default()
        };
    }

    /// A step.
    pub(super) fn update(&mut self, config: &BranchedMotors, input: &BranchInputs<'_>) {
        let count = input.closed.len().min(input.omega.len()).min(MAX_MOTORS);
        if self.currents.len() != count {
            self.reset(count, input.ambient);
        }
        // a state from elsewhere may have them of another length
        self.temperatures.resize(count, input.ambient);
        self.moments.resize(count, 0.0);
        self.emf = input.emf;
        let dt = input.dt;
        if dt <= 0.0 {
            return;
        }
        let generator_resistance = copper(config.generator_resistance, 20.0, self.generator_temperature);
        // each closed branch: I_new = a U + b, its electromotive force linearised in the current
        let (mut a, mut b) = ([0.0; MAX_MOTORS], [0.0; MAX_MOTORS]);
        for motor in 0..count {
            let (current, temperature) = (self.currents[motor], self.temperatures[motor]);
            if !input.closed[motor] {
                let left = current * math::exp(-dt / OPEN_TIME);
                self.currents[motor] = if left < SMALLEST_CURRENT { 0.0 } else { left };
                continue;
            }
            let resistance = branch_resistance(config, input.stage, temperature);
            let before = max(current, 0.0);
            let omega = input.omega[motor];
            let flux_at = |current| flux(config, current, input.stage, temperature);
            let counter = flux_at(before) * omega;
            // the rise of the electromotive force with the current [ohm]: the series motor stiffens at speed
            let stiffness = max((flux_at(before + 1.0) - flux_at(before)) * omega, 0.0);
            let denominator = 1.0 + dt * (resistance + stiffness) / config.inductance;
            a[motor] = dt / config.inductance / denominator;
            b[motor] = (current
                - dt / config.inductance * (counter - stiffness * before + config.brush_drop))
                / denominator;
        }
        self.voltage = solve_voltage(
            input.emf,
            config.generator_brush_drop,
            generator_resistance,
            &mut a[..count],
            &mut b[..count],
        );
        self.current = 0.0;
        for motor in 0..count {
            if input.closed[motor] {
                // the current of a branch goes one way: the motors don't brake the generator
                self.currents[motor] = max(a[motor] * self.voltage + b[motor], 0.0);
            }
            let current = self.currents[motor];
            self.current += current;
            let omega = input.omega[motor];
            let rpm = omega.abs() * 60.0 / TWO_PI;
            let loss = if rpm >= 1.0 {
                config.constant_loss * min(1.0, rpm / config.min_loss_rpm) / omega.abs()
            } else {
                0.0
            };
            self.moments[motor] = if current <= 0.0 && omega.abs() < 1.0 {
                0.0
            } else {
                flux(config, current, input.stage, self.temperatures[motor]) * current
                    - if omega >= 0.0 { loss } else { -loss }
            };
        }
        self.update_slip_relays(config, input.stage, input.closed);
        self.update_temperatures(config, input.ambient, input.stage, dt);
    }

    fn update_slip_relays(&mut self, config: &BranchedMotors, stage: i32, closed: &[bool]) {
        if config.slip_relay_voltage <= 0.0 {
            self.slipping = false;
            return;
        }
        let mut bridge = 0.0;
        let (currents, _) = self.currents.as_chunks::<2>();
        let (temperatures, _) = self.temperatures.as_chunks::<2>();
        let (closed, _) = closed.as_chunks::<2>();
        for ((currents, temperatures), closed) in currents.iter().zip(temperatures).zip(closed) {
            // a pair with a branch open, running on part of the motors, has no bridge
            if closed.contains(&false) {
                continue;
            }
            let field = 0.5
                * (field_resistance(config, stage, temperatures[0])
                    + field_resistance(config, stage, temperatures[1]));
            bridge = max(bridge, field * (currents[0] - currents[1]).abs());
        }
        if bridge >= config.slip_relay_voltage {
            self.slipping = true;
        } else if bridge < config.slip_relay_voltage * config.slip_relay_return {
            self.slipping = false;
        }
    }

    fn update_temperatures(&mut self, config: &BranchedMotors, ambient: f64, stage: i32, dt: f64) {
        if config.motor_capacity > 0.0 && config.motor_time > 0.0 {
            let conductance = config.motor_capacity / config.motor_time;
            for (temperature, current) in self.temperatures.iter_mut().zip(&self.currents) {
                let heat = branch_resistance(config, stage, *temperature) * current * current;
                *temperature += (heat - conductance * (*temperature - ambient)) / config.motor_capacity * dt;
            }
        }
        if config.generator_capacity > 0.0 {
            let load = self.voltage / 570.0;
            let heat = copper(config.generator_resistance, 20.0, self.generator_temperature)
                * self.current
                * self.current
                + 8000.0 * load * load;
            self.generator_temperature += (heat
                - config.generator_conductance * (self.generator_temperature - ambient))
                / config.generator_capacity
                * dt;
        }
    }

    /// The moment the generator takes from the shaft at the speed \[N m\]: its electromagnetic power and constant losses.
    pub(super) fn generator_moment(&self, config: &BranchedMotors, omega: f64) -> f64 {
        if omega < 1.0 {
            return 0.0;
        }
        let rpm = omega * 60.0 / TWO_PI;
        let ratio = if config.generator_rpm > 0.0 {
            rpm / config.generator_rpm
        } else {
            0.0
        };
        let force = self.emf / 500.0;
        let constant = config.generator_constant_loss * math::pow(ratio, 1.5) * (0.4 + 0.6 * force * force)
            + 0.005 * max(self.voltage * self.current, 0.0);
        (self.emf * self.current + constant) / omega
    }
}
