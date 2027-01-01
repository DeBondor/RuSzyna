// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/dieselgenerator.h, physics/components/dieselgenerator.cpp
//! The main generator of a diesel-electric by its characteristic U(I) for each position of the controller (`DEGenUI:`).
//!
//! The characteristic is the generator in the steady state, the load regulator settled and the engine at the revolutions
//! of the position. The current comes from the balance of the circuit: the voltage of the generator against the
//! electromotive force of the series motors and the drop on their circuits; the force follows from the current. The
//! excitation of the generator lags behind its exciter, the load regulator moves its rheostat at a limited speed, as the
//! Woodward PGEV of the SM31 (S. Węclewski, "Lokomotywy spalinowe serii SM31", ch. 3.4, 3.10.12).
//!
//! What the generator keeps is in [`GeneratorState`].

use rsz_vehicle_def::fiz::{DieselGenerator, MotorCurve};

use super::state::GeneratorState;
use crate::numbers::{clamp, lerp, max, min};

/// How many positions of the controller there are at most.
pub const POSITIONS: usize = 33;
/// How fast the pilot of the load regulator follows the load of the engine \[s\].
pub const LOAD_FILTER_TIME: f64 = 1.5;
/// The error of the load the regulator doesn't move for, of the set load.
pub const LOAD_DEAD_BAND: f64 = 0.02;
/// The error over the set load it takes the excitation down at its full speed for.
pub const LOAD_FULL_ERROR: f64 = 0.25;
/// The error under the set load it raises the excitation at its full speed for.
pub const LOAD_FULL_SHORTFALL: f64 = 1.0;
/// How far under its set speed the engine may be for the regulator to raise the excitation \[1/min\].
pub const RAISE_SPEED_BAND: f64 = 20.0;
/// The overload of the engine: this far under its set speed, its rack at the stop, the pilot takes the excitation down
/// \[1/min\].
pub const OVERLOAD_SPEED_BAND: f64 = 15.0;
/// At the full speed of the regulator once it is this much more under it \[1/min\].
pub const OVERLOAD_FULL_SHORTFALL: f64 = 40.0;
/// The most the speed of the engine to that of the position counts for: the whole range of the revolutions of the SM31,
/// 1000 to 496 rpm, as the engine slows down after the controller is notched down. The voltage goes with its square: the
/// exciter is driven by the engine too.
pub const MAX_SPEED_RATIO: f64 = 2.0;
/// The drop on the brushes of the motors \[V\].
pub const BRUSH_DROP: f64 = 2.0;

const BALANCE_ITERATIONS: usize = 40;
/// The smallest current the balance looks at \[A\], under which the motors give no electromotive force to speak of.
const SMALLEST_CURRENT: f64 = 1e-6;

/// What the balance of the circuit goes by.
#[derive(Clone, Copy, Debug)]
pub struct BalanceInput<'a> {
    /// The characteristic of the position: current \[A\] of all the motors and voltage \[V\], by the current from 0 on.
    pub table: &'a [(f64, f64)],
    /// Of the voltage of the table: the speed of the engine, the excitation, the load regulator.
    pub voltage_scale: f64,
    /// The moment of a motor by its current.
    pub motor: &'a MotorCurve,
    /// How many motors there are, side by side.
    pub motors: i32,
    /// Of the circuit of one motor \[ohm\].
    pub motor_resistance: f64,
    /// Of the brushes \[V\].
    pub brush_drop: f64,
    /// Of the transmission, which the moments of `MotorParamTable:` include.
    pub efficiency: f64,
    /// The angular speed of the motors \[rad/s\], under 0 when they turn against the direction they drive in.
    pub motor_omega: f64,
}

/// What the generator gives.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Balance {
    /// All the motors together \[A\].
    pub current: f64,
    /// Of the generator \[V\].
    pub voltage: f64,
    /// Of one motor \[N m\].
    pub motor_moment: f64,
}

/// The moment of one motor \[N m\] by its current \[A\]: the other way round than
/// [`super::electric::motor_current`].
pub fn motor_moment(motor: &MotorCurve, current: f64) -> f64 {
    if motor.mfi > 0.0 && current > motor.fi / motor.mfi + motor.m_isat {
        return motor.mfi * (current - motor.m_isat);
    }
    if motor.isat > 0.0 {
        current * current / motor.isat
    } else {
        0.0
    }
}

/// The voltage of a characteristic at the current, linear between its points and held past its ends.
pub fn table_voltage(table: &[(f64, f64)], current: f64) -> f64 {
    let (Some(first), Some(last)) = (table.first(), table.last()) else {
        return 0.0;
    };
    if current <= first.0 {
        return first.1;
    }
    let Some(place) = table.iter().position(|point| point.0 >= current) else {
        return last.1;
    };
    let next = table[place];
    let previous = table[place.saturating_sub(1)];
    let span = next.0 - previous.0;
    if span <= 0.0 {
        return next.1;
    }
    lerp(previous.1, next.1, (current - previous.0) / span)
}

/// What is left of the voltage of the generator past the motors at the current: falls as the current grows.
fn balance_margin(input: &BalanceInput<'_>, current: f64) -> f64 {
    let motor_current = current / f64::from(input.motors);
    let flux_constant = if motor_current > 0.0 {
        motor_moment(input.motor, motor_current) / (motor_current * input.efficiency)
    } else {
        0.0
    };
    input.voltage_scale * table_voltage(input.table, current)
        - flux_constant * input.motor_omega
        - input.motor_resistance * motor_current
        - input.brush_drop
}

fn balanced_current(input: &BalanceInput<'_>, last: f64) -> f64 {
    let mut high = last;
    if balance_margin(input, high) >= 0.0 {
        return high;
    }
    if balance_margin(input, SMALLEST_CURRENT) <= 0.0 {
        return 0.0;
    }
    let mut low = 0.0;
    for _ in 0..BALANCE_ITERATIONS {
        let middle = 0.5 * (low + high);
        if balance_margin(input, middle) > 0.0 {
            low = middle;
        } else {
            high = middle;
        }
    }
    0.5 * (low + high)
}

/// The current at which the voltage of the generator meets the electromotive force of the motors and the drop on their
/// circuits, at most the current of the last point of the table; none when the motors give more than the generator.
pub fn balance_current(input: &BalanceInput<'_>) -> Balance {
    let Some(last) = input.table.last() else {
        return Balance::default();
    };
    if input.motors <= 0 || input.voltage_scale <= 0.0 {
        return Balance::default();
    }
    let current = balanced_current(input, last.0);
    if current <= 0.0 {
        return Balance::default();
    }
    Balance {
        current,
        voltage: input.voltage_scale * table_voltage(input.table, current),
        motor_moment: motor_moment(input.motor, current / f64::from(input.motors)),
    }
}

/// The definition has the characteristic: then it sets the current at every position, none where it has no points
/// (`HasTables`).
pub fn has_tables(generator: &DieselGenerator) -> bool {
    generator.curves.iter().any(|points| !points.is_empty())
}

/// It has the characteristic for running on part of the motors (`HasEmergencyTables`).
pub fn has_emergency_tables(generator: &DieselGenerator) -> bool {
    generator.emergency_curves.iter().any(|points| !points.is_empty())
}

/// The resistance of the circuit of one motor \[ohm\] (`MotorResistance`).
pub fn motor_resistance(generator: &DieselGenerator, motors: i32) -> f64 {
    if generator.motor_circuit_resistance > 0.0 {
        generator.motor_circuit_resistance
    } else {
        generator.winding_resistance * f64::from(motors)
    }
}

/// The table of the position, of `DEGenUIEmergency:` running on part of the motors where it has them.
fn table_of(generator: &DieselGenerator, position: i32, emergency: bool) -> &[(f64, f64)] {
    let tables = if emergency && has_emergency_tables(generator) {
        &generator.emergency_curves
    } else {
        &generator.curves
    };
    usize::try_from(position)
        .ok()
        .and_then(|position| tables.get(position))
        .map_or(&[], Vec::as_slice)
}

/// What a step of the generator goes by.
#[derive(Clone, Copy, Debug)]
pub struct GeneratorInput<'a> {
    /// The position of the controller.
    pub position: i32,
    /// The line contactors closed: the motors on the generator.
    pub circuit_closed: bool,
    /// The revolutions of the engine to those of the position.
    pub engine_speed_ratio: f64,
    /// The excitation switched on: the line contactors closed, nothing taking it away.
    pub excited: bool,
    /// A stage of shunting waiting to go up (`RelayType=3`): the coil RW drives the rheostat of the load regulator towards
    /// the least excitation at its full speed meanwhile.
    pub towards_minimum: bool,
    /// Running on part of the motors: the tables of `DEGenUIEmergency:`, where it has them.
    pub emergency: bool,
    /// The field of the motors shunted.
    pub shunted: bool,
    /// The engine is near the revolutions of the position.
    pub at_set_speed: bool,
    /// How far the engine is under its set revolutions \[1/min\], by the governor of `DieselTorqueModel`; 0 without it.
    pub speed_shortfall: f64,
    /// The load of the engine the regulator holds at the position \[kW\], at least the most of its table.
    pub set_power: f64,
    /// The moment of a motor by its current.
    pub motor: &'a MotorCurve,
    /// How many motors there are.
    pub motors: i32,
    /// Of the circuit of one motor \[ohm\].
    pub motor_resistance: f64,
    /// Of the transmission.
    pub efficiency: f64,
    /// \[rad/s\], under 0 when the motors turn against the direction they drive in.
    pub motor_omega: f64,
    /// The step \[s\].
    pub dt: f64,
}

impl GeneratorState {
    /// A step: the current, the voltage and the moment of a motor (`Update`).
    pub fn update(&mut self, generator: &DieselGenerator, input: &GeneratorInput<'_>) -> Balance {
        self.update_excitation(generator, input);
        if !usize::try_from(input.position).is_ok_and(|position| position < POSITIONS) {
            return Balance::default();
        }
        let table = table_of(generator, input.position, input.emergency);
        // the generator's electromotive force goes with its speed and with its field, which the exciter driven by the engine
        // gives with the speed too
        let speed_ratio = clamp(input.engine_speed_ratio, 0.0, MAX_SPEED_RATIO);
        self.update_field(generator, input, table, speed_ratio);
        self.position = input.position;
        self.emergency = input.emergency;
        self.shunted = input.shunted;
        let voltage_scale = speed_ratio * self.field * self.load_regulator;
        if !input.circuit_closed {
            // no load: the voltage of the table at no current
            self.update_load_regulator(generator, input, table, 0.0);
            self.current = 0.0;
            return Balance {
                voltage: voltage_scale * table_voltage(table, 0.0),
                ..Balance::default()
            };
        }
        let balance = balance_current(&BalanceInput {
            table,
            voltage_scale,
            motor: input.motor,
            motors: input.motors,
            motor_resistance: input.motor_resistance,
            brush_drop: BRUSH_DROP,
            efficiency: input.efficiency,
            motor_omega: input.motor_omega,
        });
        let power = balance.current * balance.voltage / 1000.0;
        self.update_load_regulator(generator, input, table, power);
        self.current = balance.current;
        balance
    }

    fn update_excitation(&mut self, generator: &DieselGenerator, input: &GeneratorInput<'_>) {
        let target = if input.excited { 1.0 } else { 0.0 };
        if generator.excitation_time <= 0.0 {
            self.excitation = target;
            return;
        }
        // implicit, steady with any step
        self.excitation += (target - self.excitation) * input.dt / (generator.excitation_time + input.dt);
    }

    /// The field of the generator after the exciter, with its own time constant; the table of a new position taken at the
    /// voltage the field gave with that of the old one, so that the voltage doesn't jump with the position.
    fn update_field(
        &mut self,
        generator: &DieselGenerator,
        input: &GeneratorInput<'_>,
        table: &[(f64, f64)],
        speed_ratio: f64,
    ) {
        let target = self.excitation * speed_ratio;
        if generator.field_time <= 0.0 {
            self.field = target;
            return;
        }
        // the contact of the shunting raises the excitation through the field's own lag, as the position does. At a position
        // without a table the field so begins anew with it
        let switched = self.position != input.position
            || self.emergency != input.emergency
            || self.shunted != input.shunted;
        if self.position >= 0 && switched {
            let before = table_voltage(table_of(generator, self.position, self.emergency), self.current);
            let after = table_voltage(table, self.current);
            self.field = if after > 0.0 {
                self.field * before / after
            } else {
                0.0
            };
        }
        // implicit, steady with any step
        self.field += (target - self.field) * input.dt / (generator.field_time + input.dt);
    }

    /// The pilot of the regulator compares the load of the engine, as it follows it, with the load set for the position:
    /// over it, the rheostat takes the excitation down; under it, with the engine at its revolutions, up, to that of the
    /// table.
    fn update_load_regulator(
        &mut self,
        generator: &DieselGenerator,
        input: &GeneratorInput<'_>,
        table: &[(f64, f64)],
        power: f64,
    ) {
        let time = generator.load_regulator_time;
        // the table is the steady state with the regulator settled: no load of it moves the regulator
        let set_power = table.iter().fold(input.set_power, |most, (current, voltage)| {
            max(most, current * voltage / 1000.0)
        });
        let filter = min(input.dt / LOAD_FILTER_TIME, 1.0);
        if input.towards_minimum && time > 0.0 && input.excited {
            // the coil RW: the rheostat towards the least excitation at its full speed, whatever the pilot says
            self.filtered_power += (power - self.filtered_power) * filter;
            self.load_regulator = max(self.load_regulator - input.dt / time, 0.0);
            return;
        }
        if time <= 0.0 || !input.excited || set_power <= 0.0 {
            // the solenoid of the position takes the rheostat back to where the regulator starts
            self.load_regulator = 1.0;
            self.filtered_power = power;
            return;
        }
        self.filtered_power += (power - self.filtered_power) * filter;
        let mut error = (self.filtered_power - set_power) / set_power;
        if input.speed_shortfall > OVERLOAD_SPEED_BAND {
            // the engine overloaded, falling under its set speed: the pilot takes the excitation down the faster the more
            error = max(
                error,
                LOAD_DEAD_BAND
                    + LOAD_FULL_ERROR * (input.speed_shortfall - OVERLOAD_SPEED_BAND)
                        / OVERLOAD_FULL_SHORTFALL,
            );
        }
        if error.abs() < LOAD_DEAD_BAND {
            return;
        }
        let full_error = if error > 0.0 {
            LOAD_FULL_ERROR
        } else {
            LOAD_FULL_SHORTFALL
        };
        let speed = clamp((error - LOAD_DEAD_BAND.copysign(error)) / full_error, -1.0, 1.0) / time;
        if speed < 0.0 && !input.at_set_speed {
            return;
        }
        self.load_regulator = clamp(self.load_regulator - speed * input.dt, 0.0, 1.0);
    }
}
