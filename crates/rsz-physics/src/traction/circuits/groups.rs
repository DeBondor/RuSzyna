// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/groupedmotors/seriesmotorgroups.h, physics/components/groupedmotors/seriesmotorgroups.cpp
//! Series motors in groups, the groups in parallel on the main generator, as the three groups of two GDTM 533F of the ST43
//! (J. Gronowicz, H. Obremski, "Lokomotywy spalinowe serii ST43", ch. 9.2, fig. 9-1) or the two groups of two of the SP32.
//!
//! The current of each group comes from its own balance: the voltage of the generator against the electromotive forces of
//! its motors, each at the speed of its own wheelset, the drop on their circuits and the inductance of the group; the
//! voltage from the generator carrying the groups together, whatever it is ([`VoltageSource`]). Each group has an overcurrent
//! relay, which opens its contactor until the controller is back at 0, and a slip relay on the difference of the voltages of
//! its motors. The two groups of the SM41 have their fields ahead of their armatures instead, with a bridge between them
//! where its slip relay is.

use rsz_dynamics::series_motor::{Froelich, RATING_AMBIENT, SeriesMotor, WindingHeat};
use rsz_vehicle_def::fiz;

use super::MAX_MOTORS;
use super::balance::{CircuitBalance, FieldsAheadBalance, FieldsAheadGroup, GroupBalance};
use crate::traction::num::{max, min};
use crate::types::state_macro::state;

/// The most groups of motors (`SeriesMotorGroups::maxGroups`).
pub const MAX_GROUPS: usize = 4;
/// The least current of a group \[A\]: the generator takes next to none back.
pub const LEAST_CURRENT: f64 = -50.0;
/// The most the current of a group is looked for up to \[A\].
pub const MOST_CURRENT: f64 = 8000.0;
/// The temperature the windings start with \[degrees C\].
const START_TEMPERATURE: f64 = 20.0;

/// What the groups of motors are on at a step: the voltage it gives at the current they take together.
pub trait VoltageSource {
    /// The voltage \[V\] at the current \[A\].
    fn voltage(&self, current: f64) -> f64;
    /// Its slope by the current \[ohm\].
    fn slope(&self, current: f64) -> f64;
    /// The voltage with nothing on it \[V\].
    fn open_voltage(&self) -> f64;
}

state! {
    /// The motors (`SeriesMotorGroups::State` and what it shows of its last step).
    pub struct MotorGroupsState {
        /// The current of each group \[A\].
        pub currents: [f64; MAX_GROUPS],
        /// The temperature of the armature of each motor \[degrees C\]; of its whole circuit where the fields aren't ahead of
        /// the armatures.
        pub temperatures: [f64; MAX_MOTORS] = [START_TEMPERATURE; MAX_MOTORS],
        /// The overcurrent relay of each group tripped, its contactor held open.
        pub tripped: [bool; MAX_GROUPS],
        /// The voltage of the generator in the last step \[V\], where the next one looks for it first.
        pub voltage: f64,
        /// The temperature of the field of each motor \[degrees C\], with the fields ahead of the armatures.
        pub field_temperatures: [f64; MAX_MOTORS] = [START_TEMPERATURE; MAX_MOTORS],
        /// The current of the bridge between the groups \[A\], from the first group to the second.
        pub bridge_current: f64,
        /// How long the bridge has carried the current of its relay \[s\].
        pub bridge_timer: f64,
        /// A slip relay picked up.
        pub slipping: bool,
        /// Half the difference of the voltages of the motors of each group \[V\].
        pub slip_voltages: [f64; MAX_GROUPS],
        /// The current of the armatures of each group \[A\], that of its fields less what the bridge takes; only with the
        /// fields ahead of the armatures.
        pub armature_currents: [f64; MAX_GROUPS],
        /// The share of the current the fields of each group keep now; only with the fields ahead of the armatures.
        pub group_field_shares: [f64; MAX_GROUPS] = [1.0; MAX_GROUPS],
    }

    /// What the last step gave (`SeriesMotorGroups::Result`).
    pub struct MotorGroupsResult {
        /// The current of the generator \[A\].
        pub current: f64,
        /// The voltage of the generator \[V\].
        pub voltage: f64,
        /// The moment of each motor \[N m\], in the direction it drives in.
        pub moments: [f64; MAX_MOTORS],
    }
}

/// What a step of the groups goes by (`SeriesMotorGroups::Inputs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotorGroupsInputs {
    /// The angular speed of each motor \[rad/s\], in the direction it drives in, by its wheelset.
    pub omega: [f64; MAX_MOTORS],
    /// The contactor of each group.
    pub closed: [bool; MAX_GROUPS],
    /// The stage of the field shunting.
    pub stage: i32,
    /// The temperature of the cooling air \[degrees C\].
    pub ambient: f64,
    /// The blowers of the motors run.
    pub blowers: bool,
    /// The step \[s\].
    pub dt: f64,
    /// With the fields ahead of the armatures: the shunting contactor of each group closed.
    pub shunted: [bool; MAX_GROUPS],
    /// With them: the bridge is in, no group taken out by the disconnector.
    pub bridge_in: bool,
    /// With them: how well the motors are cooled, of their continuous rating.
    pub cooling: f64,
}

impl Default for MotorGroupsInputs {
    fn default() -> Self {
        Self {
            omega: [0.0; MAX_MOTORS],
            closed: [false; MAX_GROUPS],
            stage: 0,
            ambient: 20.0,
            blowers: true,
            dt: 0.0,
            shunted: [false; MAX_GROUPS],
            bridge_in: true,
            cooling: 1.0,
        }
    }
}

/// The motor of a definition as `rsz_dynamics` takes it.
pub fn motor_of(definition: &fiz::SeriesMotor) -> SeriesMotor {
    SeriesMotor {
        flux_saturation: definition.flux_saturation,
        flux_knee: definition.flux_knee,
        flux_slope: definition.flux_slope,
        armature_reaction: definition.armature_reaction,
        resistance: definition.resistance,
        resistance_temperature: definition.resistance_temperature,
        field_share: definition.field_share,
        brush_drop: definition.brush_drop,
        idle_loss: definition.idle_loss,
        iron_loss_share: definition.iron_loss_share,
        load_loss: definition.load_loss,
        rated_speed: definition.rated_speed,
        rated_current: definition.rated_current,
        inductance: definition.inductance,
        temperature_rise: definition.temperature_rise,
        thermal_time: definition.thermal_time,
        froelich: (definition.froelich_slope > 0.0).then_some(Froelich {
            slope: definition.froelich_slope,
            bend: definition.froelich_bend,
        }),
        flux_residual: definition.flux_residual,
        field_temperature_rise: (definition.field_temperature_rise > 0.0)
            .then_some(definition.field_temperature_rise),
    }
}

/// The groups there are and the motors of each.
fn sizes(config: &fiz::MotorGroups) -> (usize, usize) {
    let count = |number: i32| usize::try_from(number).unwrap_or(0);
    (count(config.groups), count(config.in_series))
}

/// The wheelset of the motor at the place given of the group given: the groups take a motor of each bogie in turn.
pub fn motor_index(config: &fiz::MotorGroups, group: usize, place: usize) -> usize {
    let (groups, in_series) = sizes(config);
    if config.by_bogie {
        group * in_series + place
    } else {
        group + place * groups
    }
}

/// The stages of field shunting the groups have.
pub fn stages(config: &fiz::MotorGroups) -> i32 {
    if config.has_fields_ahead() {
        1
    } else {
        i32::try_from(config.field_shares.len()).unwrap_or(i32::MAX) - 1
    }
}

/// The share of the current the field keeps at the stage.
pub fn field_share(config: &fiz::MotorGroups, stage: i32) -> f64 {
    let Some(last) = config.field_shares.len().checked_sub(1) else {
        return 1.0;
    };
    let last = last.min(usize::try_from(stages(config)).unwrap_or(0));
    config.field_shares[usize::try_from(stage).unwrap_or(0).min(last)]
}

impl MotorGroupsState {
    /// The greatest current of a group \[A\].
    pub fn greatest_current(&self) -> f64 {
        self.currents
            .iter()
            .skip(1)
            .fold(self.currents[0], |most, current| max(most, *current))
    }

    /// An overcurrent relay is tripped.
    pub fn is_any_tripped(&self) -> bool {
        self.tripped.contains(&true)
    }

    /// The controller back at 0: the overcurrent relays drop out.
    pub fn reset_overcurrent(&mut self) {
        self.tripped = [false; MAX_GROUPS];
    }

    /// A step of the circuit.
    pub fn update(
        &mut self,
        config: &fiz::MotorGroups,
        motor: &SeriesMotor,
        input: &MotorGroupsInputs,
        source: &dyn VoltageSource,
    ) -> MotorGroupsResult {
        if !config.is_defined() || input.dt <= 0.0 {
            return MotorGroupsResult::default();
        }
        if config.has_fields_ahead() {
            return self.update_fields_ahead(config, motor, input, source);
        }
        let (groups, in_series) = sizes(config);
        let field_share = field_share(config, input.stage);
        let mut balance = CircuitBalance {
            groups: [None; MAX_GROUPS],
            source,
        };
        for (group, slot) in balance.groups.iter_mut().enumerate().take(groups) {
            let previous = if input.closed[group] {
                self.currents[group]
            } else {
                0.0
            };
            let (mut resistance, mut omega) = (0.0, 0.0);
            for index in (0..in_series).map(|place| motor_index(config, group, place)) {
                resistance += motor.resistance(field_share, self.temperatures[index]);
                omega += input.omega[index];
            }
            *slot = Some(GroupBalance {
                motor,
                field_share,
                inductance_rate: in_series as f64 * motor.inductance / input.dt,
                previous,
                resistance,
                omega,
                motors: in_series as f64,
                closed: input.closed[group],
                current: previous,
            });
        }
        let mut result = MotorGroupsResult {
            voltage: if balance.closed_count() > 0 {
                balance.solve(self.voltage)
            } else {
                // nothing on the generator: the voltage it gives with no current
                source.open_voltage()
            },
            ..MotorGroupsResult::default()
        };
        self.voltage = result.voltage;
        self.slipping = false;
        for (group, found) in balance.groups.iter().flatten().enumerate() {
            self.settle_group(config, motor, input, group, found, &mut result);
        }
        result
    }

    /// What a step does to a group and its motors once the currents are found: the moments and temperatures, the relays.
    fn settle_group(
        &mut self,
        config: &fiz::MotorGroups,
        motor: &SeriesMotor,
        input: &MotorGroupsInputs,
        group: usize,
        found: &GroupBalance<'_>,
        result: &mut MotorGroupsResult,
    ) {
        let (current, field_share) = (found.current, found.field_share);
        self.currents[group] = current;
        result.current += current;
        let mut range: Option<(f64, f64)> = None;
        for index in (0..sizes(config).1).map(|place| motor_index(config, group, place)) {
            let voltage = motor.flux(current, field_share) * input.omega[index]
                + motor.resistance(field_share, self.temperatures[index]) * current
                + motor.brush_drop(current);
            range = Some(range.map_or((voltage, voltage), |(least, most)| {
                (min(least, voltage), max(most, voltage))
            }));
            result.moments[index] = motor.moment(current, input.omega[index], field_share);
            self.temperatures[index] = motor.heat(
                self.temperatures[index],
                current,
                field_share,
                input.ambient,
                input.blowers,
                input.dt,
            );
        }
        let (least, most) = range.unwrap_or_default();
        self.slip_voltages[group] = if input.closed[group] {
            0.5 * (most - least)
        } else {
            0.0
        };
        self.slipping |= config.slip_voltage > 0.0 && self.slip_voltages[group] > config.slip_voltage;
        if input.closed[group] && config.overcurrent > 0.0 && current.abs() > config.overcurrent {
            self.tripped[group] = true;
        }
    }

    /// A step with the fields of each group ahead of its armatures.
    fn update_fields_ahead(
        &mut self,
        config: &fiz::MotorGroups,
        motor: &SeriesMotor,
        input: &MotorGroupsInputs,
        source: &dyn VoltageSource,
    ) -> MotorGroupsResult {
        let places = sizes(config).1;
        let mut balance = FieldsAheadBalance {
            motor,
            source,
            in_series: f64::from(config.in_series),
            bridge_resistance: if input.bridge_in {
                config.bridge_resistance
            } else {
                0.0
            },
            groups: [FieldsAheadGroup::default(); 2],
            bridge: if input.bridge_in { self.bridge_current } else { 0.0 },
        };
        // the definition lets the fields ahead of the armatures in with two groups by the bogie only
        let index_of = |group, place| motor_index(config, group, place).min(MAX_MOTORS - 1);
        for (number, group) in balance.groups.iter_mut().enumerate() {
            let mut fields = 0.0;
            for index in (0..places).map(|place| index_of(number, place)) {
                fields += motor.field_resistance(self.field_temperatures[index]);
                group.armature_resistance += motor.armature_resistance(self.temperatures[index]);
                group.omega += input.omega[index];
            }
            // the resistor across the fields takes its share of the current, the more the warmer the fields
            group.field_share = if input.shunted[number] && config.field_shunt_resistance > 0.0 {
                config.field_shunt_resistance / (config.field_shunt_resistance + fields)
            } else {
                1.0
            };
            group.field_resistance = fields * group.field_share + config.lead_resistance;
            group.closed = input.closed[number];
            group.current = if group.closed { self.currents[number] } else { 0.0 };
        }
        balance.solve();

        let mut result = MotorGroupsResult::default();
        let rated = motor.rated_current * motor.rated_current;
        let armature_rise = motor.temperature_rise;
        let field_rise = motor
            .field_temperature_rise
            .filter(|rise| *rise > 0.0)
            .unwrap_or(armature_rise);
        for (number, group) in balance.groups.iter().enumerate() {
            let armature = balance.armature_current(number, group.current, balance.bridge);
            let field = group.field_share * group.current;
            self.currents[number] = group.current;
            self.armature_currents[number] = armature;
            self.group_field_shares[number] = group.field_share;
            result.current += group.current;
            for index in (0..places).map(|place| index_of(number, place)) {
                result.moments[index] =
                    motor.field_flux(field) * armature - motor.loss_moment(input.omega[index], armature, 1.0);
                let temperature = self.temperatures[index];
                let winding = WindingHeat {
                    temperature,
                    heat: armature * armature * motor.armature_resistance(temperature),
                    rated_heat: rated * motor.armature_resistance(RATING_AMBIENT + armature_rise),
                    rise: armature_rise,
                    ambient: input.ambient,
                    cooling: input.cooling,
                    dt: input.dt,
                };
                self.temperatures[index] = motor.heat_winding(&winding);
                let temperature = self.field_temperatures[index];
                self.field_temperatures[index] = motor.heat_winding(&WindingHeat {
                    temperature,
                    heat: field * field * motor.field_resistance(temperature),
                    rated_heat: rated * motor.field_resistance(RATING_AMBIENT + field_rise),
                    rise: field_rise,
                    ..winding
                });
            }
            if group.closed && config.overcurrent > 0.0 && group.current > config.overcurrent {
                self.tripped[number] = true;
            }
        }
        result.voltage = source.voltage(result.current);
        self.voltage = result.voltage;
        self.bridge_current = balance.bridge;
        // the slip relay in the bridge, with its own delay: it needs the current, with BridgeDelay=0 as well
        let over = config.bridge_current > 0.0
            && input.bridge_in
            && self.bridge_current.abs() >= config.bridge_current;
        self.bridge_timer = if over { self.bridge_timer + input.dt } else { 0.0 };
        self.slipping = over && self.bridge_timer >= config.bridge_delay;
        result
    }
}

#[cfg(test)]
mod tests;
