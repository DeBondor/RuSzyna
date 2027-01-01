// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/sp32/dieselcircuit.h, physics/components/sp32/dieselcircuit.cpp, physics/components/sp32/rectifiedalternator.h, physics/components/sp32/fieldregulator.h, physics/components/sp32/fieldregulator.cpp, physics/components/sp32/fieldvoltagerelays.h, physics/components/sp32/maincircuit.cpp
//! The alternator with a rectifier, as the SP32 has it ("Obsluga i utrzymanie lokomotywy spalinowej serii SP32", vol. 1A).
//!
//! The rectified voltage it gives at its full excitation falls with the current along its limiting characteristic, which goes
//! with the revolutions; the field regulator leaves it a share of that excitation, and the voltage with it; the rectifier lets
//! no current back. The regulator holds the power of each position as that of the ST43 does ([`super::compound`]), and may see
//! the revolutions of the engine and the current of the alternator besides. The relays of the field shunting go by the
//! voltage. Braking ([`super::rheostatic`]) the alternator feeds the fields of the motors only.

use rsz_vehicle_def::fiz;

use super::grouped::{GroupedInputs, GroupedState};
use super::groups::{self, MAX_GROUPS, VoltageSource};
use super::rheostatic::{BrakeInputs, Motors, RheostaticBrakeState};
use super::{CircuitInputs, EngineView};
use crate::numbers::{clamp, lerp, max, min};
use crate::types::state_macro::state;

/// What the rectifier takes the place of for a current the other way \[ohm\]: it lets next to none through.
const BLOCKING_RESISTANCE: f64 = 1000.0;
/// The share of the limit of the current from which the regulator holds the excitation back.
const CURRENT_LIMIT_ONSET: f64 = 0.95;
/// How fast the excitation may still rise near that limit: the share of its whole range a second for the whole limit left;
/// over the limit it falls as fast.
const CURRENT_LIMIT_GAIN: f64 = 3.0;

state! {
    /// The relays shunting the fields by the voltage (`FieldVoltageRelays::State`).
    pub struct FieldVoltageState {
        /// The stage they are at.
        pub stage: i32,
        /// How long ago it changed \[s\], with a stage in.
        pub since_change: f64,
        /// How long the voltage has been low \[s\].
        pub low_time: f64,
    }

    /// The whole circuit (`sp32::DieselElectricCircuit::State`).
    pub struct AlternatorState {
        /// The contact the brush of the field regulator is on, between two on its way: 1 is the most excitation, the number
        /// of the contacts the least. 0: not moved yet, at the least excitation.
        pub regulator: f64,
        /// The relays shunting the fields.
        pub voltage_relays: FieldVoltageState,
        /// The motors.
        pub shared: GroupedState,
        /// The motors braking into resistors.
        pub brake: RheostaticBrakeState,
    }
}

/// A row of the limiting characteristic: a current \[A\] and its voltage \[V\].
type LimitPoint = (f64, f64);

/// The two points of the limiting characteristic around the current; one of them alone past its ends.
fn limit_piece(config: &fiz::Alternator, current: f64) -> (Option<&LimitPoint>, Option<&LimitPoint>) {
    let next = config
        .limit
        .iter()
        .position(|(limit, _)| *limit > current)
        .unwrap_or(config.limit.len());
    (
        next.checked_sub(1).and_then(|before| config.limit.get(before)),
        config.limit.get(next),
    )
}

/// The voltage of the limiting characteristic \[V\] at the current \[A\]: linear between its rows, held past its ends.
fn limit_voltage(config: &fiz::Alternator, current: f64) -> f64 {
    match limit_piece(config, current) {
        (Some(from), Some(to)) => lerp(from.1, to.1, (current - from.0) / (to.0 - from.0)),
        (Some((_, voltage)), None) | (None, Some((_, voltage))) => *voltage,
        (None, None) => 0.0,
    }
}

/// Its slope by the current \[V/A\].
fn limit_slope(config: &fiz::Alternator, current: f64) -> f64 {
    match limit_piece(config, current) {
        (Some(from), Some(to)) => (to.1 - from.1) / (to.0 - from.0),
        _ => 0.0,
    }
}

/// The alternator at its revolutions and the share of its full excitation, as the groups of motors take it from its
/// rectifier.
struct AlternatorSource<'a> {
    config: &'a fiz::Alternator,
    rpm: f64,
    excitation: f64,
}

impl AlternatorSource<'_> {
    /// The electromotive force and the drop of the commutation both go with the frequency, so the whole characteristic goes
    /// with the revolutions.
    fn scale(&self) -> f64 {
        clamp(self.excitation, 0.0, 1.0) * max(self.rpm, 0.0) / self.config.rated_speed
    }

    fn is_capped(&self, voltage: f64) -> bool {
        self.config.max_voltage > 0.0 && voltage > self.config.max_voltage
    }
}

impl VoltageSource for AlternatorSource<'_> {
    fn voltage(&self, current: f64) -> f64 {
        if current < 0.0 {
            return self.voltage(0.0) - BLOCKING_RESISTANCE * current;
        }
        let unlimited = self.scale() * limit_voltage(self.config, current);
        if self.is_capped(unlimited) {
            self.config.max_voltage
        } else {
            unlimited
        }
    }

    fn slope(&self, current: f64) -> f64 {
        if current < 0.0 {
            return -BLOCKING_RESISTANCE;
        }
        let factor = self.scale();
        if self.is_capped(factor * limit_voltage(self.config, current)) {
            0.0
        } else {
            min(factor * limit_slope(self.config, current), 0.0)
        }
    }

    fn open_voltage(&self) -> f64 {
        self.voltage(0.0)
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
    /// Of the alternator \[A\].
    current: f64,
    /// The revolutions of the engine under those set, of its greatest ones.
    revolutions_shortfall: f64,
    /// \[s\]
    dt: f64,
}

/// The contact the brush is on, from 1 (the most excitation) to the number of contacts (the least).
fn contact(config: &fiz::FieldRegulator, saved: f64) -> f64 {
    if saved > 0.0 {
        saved
    } else {
        f64::from(config.plates)
    }
}

/// The contact after a step.
fn regulate(config: &fiz::FieldRegulator, saved: f64, input: &RegulatorInputs) -> f64 {
    let last = f64::from(config.plates);
    let full_speed = (last - 1.0) / max(config.travel_time, 1e-3);
    let mut speed;
    if !input.regulating || input.towards_minimum || input.slipping {
        // towards the least excitation
        speed = full_speed * if input.slipping { config.slip_speed } else { 1.0 };
    } else {
        let mut opening = 0.0;
        let error = input.rack - input.schedule;
        if error.abs() >= config.rack_dead_band {
            // the pilot valve opens with the rack off its schedule: over it, the engine is overloaded
            opening = (error - config.rack_dead_band.copysign(error)) / max(config.rack_band, 1e-6);
        }
        if config.speed_band > 0.0 {
            // and with the engine off the revolutions set: under them, it can't carry its load
            opening += input.revolutions_shortfall / config.speed_band;
        }
        speed = full_speed * clamp(opening, -1.0, 1.0);
    }
    if config.current_limit > 0.0 && input.current > CURRENT_LIMIT_ONSET * config.current_limit {
        // the nearer the limit, the slower towards the most excitation; over it, back towards the least
        speed = max(
            speed,
            -(last - 1.0) * CURRENT_LIMIT_GAIN * (config.current_limit - input.current)
                / config.current_limit,
        );
    }
    clamp(contact(config, saved) + speed * input.dt, 1.0, last)
}

/// The share of the full excitation at the contact, by the way of the brush: 1 at the first contact, 0 at the last.
fn excitation(config: &fiz::FieldRegulator, saved: f64) -> f64 {
    let last = f64::from(config.plates);
    clamp((last - contact(config, saved)) / (last - 1.0), 0.0, 1.0)
}

impl FieldVoltageState {
    /// A step: `stages` the relays may let in, `allowed` with the excitation on.
    fn update(&mut self, config: &fiz::VoltageWeakening, voltage: f64, allowed: bool, stages: i32, dt: f64) {
        if !allowed {
            *self = Self::default();
            return;
        }
        self.low_time = if voltage < config.off_voltage {
            self.low_time + dt
        } else {
            0.0
        };
        if self.stage > 0 {
            self.since_change += dt;
        }
        if self.stage > 0 && self.low_time >= config.off_delay && voltage < config.off_voltage {
            self.stage -= 1;
            self.since_change = 0.0;
            self.low_time = 0.0;
            return;
        }
        // the first stage at once, each next one after the time relay
        if self.stage < stages
            && voltage >= config.on_voltage
            && (self.stage == 0 || self.since_change >= config.stage_delay)
        {
            self.stage += 1;
            self.since_change = 0.0;
        }
    }
}

/// The position whose power the regulator holds: under the first position it holds the load at, that of this position; with
/// the train heating raising the revolutions (`HeatingRPM`), that of the first position which has them.
fn scheduled_position(
    config: &fiz::AlternatorCircuit,
    input: &CircuitInputs,
    engine: &EngineView<'_>,
) -> i32 {
    let mut scheduled = input.position.max(config.regulator.first_position);
    if input.heating_revolutions > 0.0 {
        let last = i32::try_from(engine.position_revolutions.len()).unwrap_or(i32::MAX) - 1;
        let revolutions = |position: i32| {
            usize::try_from(position)
                .ok()
                .and_then(|position| engine.position_revolutions.get(position))
                .copied()
                .unwrap_or(0.0)
        };
        while scheduled < last && revolutions(scheduled) < input.heating_revolutions {
            scheduled += 1;
        }
    }
    scheduled
}

/// The revolutions of the engine under those its governor is set to, of its greatest ones.
fn revolutions_shortfall(input: &CircuitInputs, engine: &EngineView<'_>) -> f64 {
    let greatest = engine.position_revolutions.last().map_or(0.0, |rpm| rpm / 60.0);
    if engine.governor.engaged && greatest > 0.0 {
        (engine.governor.set_revolutions - input.engine_revolutions) / greatest
    } else {
        0.0
    }
}

/// The power the alternator takes from the shaft of the engine \[W\].
fn shaft_power(config: &fiz::AlternatorCircuit, voltage: f64, current: f64) -> f64 {
    max(voltage * current, 0.0) / config.alternator.efficiency
}

impl AlternatorState {
    /// The contact the brush of the field regulator is on, from 1, the most excitation.
    pub fn contact(&self, config: &fiz::AlternatorCircuit) -> f64 {
        contact(&config.regulator, self.regulator)
    }

    /// The share of the full excitation the regulator leaves the alternator.
    pub fn excitation(&self, config: &fiz::AlternatorCircuit) -> f64 {
        excitation(&config.regulator, self.regulator)
    }

    /// A step by what the vehicle gives: the field regulator holds the load of the engine at the position through the
    /// excitation of the alternator, the groups of motors take their currents from its rectifier each at the speeds of its
    /// own wheelsets.
    pub fn update(
        &mut self,
        config: &fiz::AlternatorCircuit,
        input: &CircuitInputs,
        engine: &EngineView<'_>,
    ) {
        let scheduled = scheduled_position(config, input, engine);
        let inputs = GroupedInputs {
            revolutions_shortfall: revolutions_shortfall(input, engine),
            ..GroupedInputs::regulated(&config.motors, input, engine, scheduled)
        };
        self.step_braking(config, &inputs, input.brake_demand);
    }

    /// A step of the whole circuit, no brake asked for.
    pub fn step(&mut self, config: &fiz::AlternatorCircuit, input: &GroupedInputs) {
        self.step_braking(config, input, 0.0);
    }

    /// A step of the whole circuit, with the effort asked of its rheostatic brake, 0 to 1.
    pub fn step_braking(&mut self, config: &fiz::AlternatorCircuit, driven: &GroupedInputs, demand: f64) {
        if driven.dt <= 0.0 {
            return;
        }
        // the time relays of the change between driving and braking keep the line contactors open
        let input = &GroupedInputs {
            contactors: driven.contactors && !self.brake.holds_traction(),
            ..*driven
        };
        let first_position = config.regulator.first_position;
        self.shared.begin_step(&config.motors, input, first_position);
        let excited = self.shared.excited;
        self.regulator = regulate(
            &config.regulator,
            self.regulator,
            &RegulatorInputs {
                rack: input.rack,
                schedule: input.rack_schedule,
                regulating: input.position >= first_position
                    && excited
                    && !self.shared.is_engine_held_idling(),
                towards_minimum: input.boost_limited && config.regulator.boost_protection,
                slipping: self.shared.groups.slipping,
                current: self.shared.last.current,
                revolutions_shortfall: input.revolutions_shortfall,
                dt: input.dt,
            },
        );
        let source = AlternatorSource {
            config: &config.alternator,
            rpm: 60.0 * input.engine_revolutions * config.alternator.gear_ratio,
            excitation: if excited { self.excitation(config) } else { 0.0 },
        };
        self.shared
            .step_groups(&config.motors, input, self.voltage_relays.stage, &source);
        let last = &self.shared.last;
        let voltage = last.voltage;
        self.shared.shaft_power = shaft_power(config, voltage, last.current);
        if config.weakening.on_voltage > 0.0 {
            let stages = input.stages.min(groups::stages(&config.motors.groups));
            self.voltage_relays
                .update(&config.weakening, voltage, excited, stages, input.dt);
        }
        self.step_brake(config, input, demand);
    }

    /// Braking, the alternator feeds the fields of all the motors in series, and the armatures of each group work on its
    /// resistor.
    fn step_brake(&mut self, config: &fiz::AlternatorCircuit, input: &GroupedInputs, demand: f64) {
        let motor = groups::motor_of(&config.motors.motor);
        let brake = BrakeInputs {
            demand,
            // the switch of the groups of motors on I + II, the excitation of the alternator there
            allowed: input.engine_revolutions > 0.0
                && !input.excitation_cut
                && !self.shared.is_idle_forced()
                && input.groups_out == [false; MAX_GROUPS],
            omega: &input.motor_omega,
            dt: input.dt,
        };
        let motors = Motors {
            config: &config.motors.groups,
            state: &self.shared.groups,
            motor: &motor,
        };
        let last = &mut self.shared.last;
        self.brake
            .update(&config.brake, &brake, &motors, &mut last.moments);
        if !self.brake.closed {
            return;
        }
        last.current = self.brake.field_current;
        last.voltage = self.brake.field_voltage(&motors);
        self.shared.shaft_power = shaft_power(config, last.voltage, last.current);
    }
}

#[cfg(test)]
mod tests;
