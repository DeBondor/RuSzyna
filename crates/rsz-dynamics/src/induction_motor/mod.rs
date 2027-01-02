// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/inductionmotor.h, physics/components/traction.cpp (InductionMotorTractionForce, InductionMotorDrive, InductionMotorForceLimits, TakeElectrodynamicLosses)
//! The drive of asynchronous motors fed by inverters: its definition, its state and the characteristic, from the voltage and
//! the force asked to the frequency, the currents, the moment and the force.
//!
//! What the drive is asked for is the business of the vehicle: the controllers, the speed control, the blending of the
//! electrodynamic and the pneumatic brake give the share of the force, [`InductionMotor::follow`] brings the drive to it, and
//! [`InductionMotor::update`] works the motors out.

mod energy;
mod supply;

pub use energy::{BrakeLevels, EnergyShare};
pub use supply::{SupplySystem, pick_supply_system};

use crate::num::{clamp, lerp, max, min};
use rsz_core::math;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// The motor itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Winding {
    /// `dfic`: the torque current per hertz of slip, at full flux.
    pub current_per_slip: f64,
    /// `dfmax`: the most slip the drive allows, Hz.
    pub max_slip_frequency: f64,
    /// `p`: the pairs of poles.
    pub pole_pairs: f64,
    /// `cfu`: the voltage per hertz of full flux.
    pub volts_per_hertz: f64,
    /// `cim`: the torque per unit of flux and torque current.
    pub torque_per_current: f64,
    /// `icif`: the field current per unit of torque current.
    pub field_current_ratio: f64,
}

/// The inverter feeding the motors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Converter {
    /// `Uzmax`: the most voltage the inverter gives the motors in traction, V.
    pub max_link_voltage: f64,
    /// `Uzh`: the same in electrodynamic braking, V.
    pub braking_link_voltage: f64,
    /// `DU`: the voltage lost in the inverter, V.
    pub voltage_drop: f64,
    /// `I0`: the current the drive draws with no load, A.
    pub no_load_current: f64,
    /// `fcfu`: the voltage per hertz the inverter gives in traction.
    pub volts_per_hertz: f64,
    /// `fcfuH`: the same in electrodynamic braking, `fcfu` without it.
    pub braking_volts_per_hertz: f64,
}

/// What the drive gives in traction.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Traction {
    /// `F0`: the force at a standstill, kN.
    pub starting_force: f64,
    /// `a1`: how much of the starting force each km/h takes away, kN/(km/h).
    pub force_drop_per_speed: f64,
    /// `Pmax`: the most power, where there is no table of it by the speed, kW.
    pub max_power: f64,
    /// `Imax`: the most current of the motors, A.
    pub max_current: f64,
    /// The most power on the supply system, which the table of it by the speed doesn't go over either, kW.
    pub system_max_power: f64,
}

impl Default for Traction {
    fn default() -> Self {
        Self {
            starting_force: 0.0,
            force_drop_per_speed: 0.0,
            max_power: 0.0,
            max_current: 0.0,
            system_max_power: f64::MAX,
        }
    }
}

/// The electrodynamic brake of the drive.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Braking {
    /// `Fh`: the most braking force, kN.
    pub max_force: f64,
    /// `Ph`: the most braking power, kW.
    pub max_power: f64,
    /// `Vh0`: below this speed the electrodynamic brake gives nothing, km/h.
    pub off_speed: f64,
    /// `Vh1`: above this speed the electrodynamic brake gives all it can; between the two it fades, km/h.
    pub full_speed: f64,
    /// `abed`: the share of the brake cylinder pressure the electrodynamic brake takes; 0: the air brake cuts it off.
    pub cylinder_pressure_gain: f64,
    /// `edep`: the most the electro-pneumatic brake of a vehicle decelerates its mass before the force goes elsewhere, m/s2.
    pub max_ep_deceleration: f64,
    /// `PhRes`: the most braking power at the wheels with all of it going to the resistors, kW; 0: there are none. Without it
    /// nothing limits the brake but [`Braking::max_power`].
    pub resistor_max_power: Option<f64>,
    /// `RecupOff`: nothing goes back to the line.
    pub recuperation_off: bool,
    /// `RecupVMax`: from this voltage up the line takes no more energy back, V; 0: from the most voltage of the pantographs.
    pub recuperation_max_voltage: f64,
    /// `EDLosses`: the most force and the most power are those at the wheels, and the losses of the gear, of the motors and of
    /// the converter come off what goes back to the line.
    pub losses: bool,
    /// `EimEDLevel:`, the most force by the setting of the brake delays.
    pub levels: BrakeLevels,
    /// `EDInverterLoss=Proportional`: with some of the inverters out the others go on braking, each with its share of the force
    /// and of the power; without it one inverter out takes the brake off the whole vehicle.
    pub goes_on_with_inverters_out: bool,
    /// `EDLimitPN`: the most force of the vehicle with the limit the driver switches on, kN; 0: there is no such switch.
    pub driver_limit: f64,
    /// `EDEmergencyOff`: under this pressure of the brake pipe the braking is an emergency one, by the air alone, bar; 0: the
    /// electrodynamic brake works in it too.
    pub emergency_pressure: f64,
}

impl Default for Braking {
    fn default() -> Self {
        Self {
            max_force: 0.0,
            max_power: 0.0,
            off_speed: 0.0,
            full_speed: 0.0,
            cylinder_pressure_gain: 0.0,
            max_ep_deceleration: 1.5,
            resistor_max_power: None,
            recuperation_off: false,
            recuperation_max_voltage: 0.0,
            losses: false,
            levels: BrakeLevels::default(),
            goes_on_with_inverters_out: false,
            driver_limit: 0.0,
            emergency_pressure: 0.0,
        }
    }
}

impl Braking {
    /// The fading of the electrodynamic brake at the speed \[km/h\], 0..1.
    pub fn fade(&self, speed: f64) -> f64 {
        max(
            0.0,
            min(1.0, (speed - self.off_speed) / (self.full_speed - self.off_speed)),
        )
    }

    /// Whether an emergency braking takes the electrodynamic brake off, with this pressure of the brake pipe \[bar\]
    /// (`BrakingOffInEmergency`).
    pub fn off_in_emergency(&self, pipe_pressure: f64) -> bool {
        self.emergency_pressure > 0.0 && pipe_pressure < self.emergency_pressure
    }

    /// The share of the electrodynamic brake the working inverters give, of this ratio to all of them: all of it with every one,
    /// and with some out theirs, or none, by the vehicle (`BrakingShare`).
    pub fn working_share(&self, inverter_ratio: f64) -> f64 {
        if inverter_ratio == 1.0 || self.goes_on_with_inverters_out {
            inverter_ratio
        } else {
            0.0
        }
    }
}

/// A row of the switching frequency of the inverters: from the supply frequency on, both Hz.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SwitchingRow {
    pub supply: f64,
    pub switching: f64,
}

/// The drive as built.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InductionMotorConfig {
    pub winding: Winding,
    pub converter: Converter,
    pub traction: Traction,
    pub braking: Braking,
    /// The most power \[kW\] by the speed \[km/h\], sorted by the speed; used with two rows at least.
    pub max_power_table: Vec<(f64, f64)>,
    /// `PvsU:`, the share of the most power, 0 to 1, by the voltage of the line \[V\], sorted by it; empty: all of it at any.
    pub power_by_voltage: Vec<(f64, f64)>,
    /// `EDFList:`, the most force of the electrodynamic brake \[kN\] by the speed \[km/h\], sorted by it, within the most force and
    /// the most power; empty: just those two.
    pub braking_force_by_speed: Vec<(f64, f64)>,
    pub inverter_count: u32,
    /// The force follows the share asked by a logarithm of it.
    pub log_force: bool,
    /// The switching frequency of the inverters, for their sound, sorted by the supply frequency. The last row only ends the one
    /// before it: a definition whose `Size` counts all of its rows has an empty one behind them in the original, and its
    /// frequency falls past the last.
    pub switching: Vec<SwitchingRow>,
    /// The same in electrodynamic braking; empty, that of the traction.
    pub braking_switching: Vec<SwitchingRow>,
}

/// The value of a table sorted by its first column, linear between the rows and past its ends; 0 without any rows.
pub fn interpolate(table: &[(f64, f64)], at: f64) -> f64 {
    let (first, last) = match table {
        [] => return 0.0,
        [(_, value)] => return *value,
        [first, .., last] => (*first, *last),
    };
    // the two rows around it, or the two nearest ones past an end
    let above = table
        .partition_point(|(key, _)| *key < at)
        .clamp(1, table.len() - 1);
    let (from, from_value) = table.get(above - 1).copied().unwrap_or(first);
    let (to, to_value) = table.get(above).copied().unwrap_or(last);
    let ratio = (to_value - from_value) / (to - from);
    from_value + (at - from) * ratio
}

/// The value of a curve sorted by its first column: in straight lines between its points, level past the first and the last; 0
/// without any (`DriveCurve::At`).
pub fn level_curve(points: &[(f64, f64)], at: f64) -> f64 {
    let upper = points.partition_point(|(argument, _)| *argument <= at);
    let before = upper.checked_sub(1).and_then(|lower| points.get(lower));
    match (before, points.get(upper)) {
        (Some((from, low)), Some((to, high))) => lerp(*low, *high, (at - from) / (to - from)),
        (Some((_, value)), None) | (None, Some((_, value))) => *value,
        (None, None) => 0.0,
    }
}

impl InductionMotorConfig {
    /// The most power of the traction at the speed \[km/h\], kW.
    pub fn max_power(&self, speed: f64) -> f64 {
        if self.max_power_table.len() > 1 {
            min(
                interpolate(&self.max_power_table, speed),
                self.traction.system_max_power,
            )
        } else {
            self.traction.max_power
        }
    }
}

/// An inverter of the drive.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Inverter {
    /// The share of the force asked of it.
    pub request: f64,
    pub active: bool,
    /// The driver has it switched on.
    pub switched_on: bool,
    pub error: bool,
    /// It fails when it's asked to drive.
    pub fails_driving: bool,
    /// It failed.
    pub failed: bool,
}

impl Default for Inverter {
    fn default() -> Self {
        Self {
            request: 0.0,
            active: true,
            switched_on: true,
            error: false,
            fails_driving: false,
            failed: false,
        }
    }
}

/// The values of the model of the drive in the step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DriveState {
    /// The most force the motors can give at the present speed and voltage, kN.
    pub absolute_max_force: f64,
    /// The force at the present setting, kN.
    pub max_force: f64,
    /// The force at a full setting, kN.
    pub full_force: f64,
    /// The force the motors give, kN.
    pub force: f64,
    /// The share of the force asked of the drive, negative in braking; set by the vehicle, which blends its brakes by it.
    pub force_demand: f64,
    /// The force against the most there is, the share of the most slip.
    pub slip_share: f64,
    /// Hz.
    pub slip_frequency: f64,
    /// The frequency the inverter gives the motors, Hz.
    pub supply_frequency: f64,
    /// Above this frequency the flux weakens, Hz.
    pub critical_frequency: f64,
    /// The most voltage the inverter can give now, V.
    pub link_voltage: f64,
    /// Of the motors, V.
    pub voltage: f64,
    /// The flux against the full one.
    pub flux: f64,
    pub torque_current: f64,
    pub field_current: f64,
    /// Of a motor.
    pub torque: f64,
    /// Of the vehicle from the line, A.
    pub line_current: f64,
    /// The most power now, of traction or of braking, kW.
    pub power_limit: f64,
    /// kW.
    pub mechanical_power: f64,
    /// kW.
    pub electrical_power: f64,
    pub efficiency: f64,
}

/// What a step of the drive goes by.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DriveInput {
    /// Of the main circuit, V.
    pub voltage: f64,
    /// The electrodynamic brake is on.
    pub braking: bool,
    /// Of the vehicle along its axis, positive towards its front; only its sign counts.
    pub velocity: f64,
    /// The modulus of the speed, km/h.
    pub speed: f64,
    /// The direction set, against the front of the vehicle: 1, 0 or -1.
    pub direction: f64,
    /// The direction set, against the active cab.
    pub direction_active: f64,
    /// Of the motors, 1/s.
    pub turns: f64,
    pub gear_ratio: f64,
    pub transmission_efficiency: f64,
    pub powered_axles: u32,
    /// m.
    pub wheel_diameter: f64,
    /// The most power the genset of a dual-mode vehicle gives, running on it, kW.
    pub genset_power_limit: Option<f64>,
    /// What only some vehicles have; its default changes nothing.
    pub limits: DriveLimits,
}

/// The limits of the drive only some vehicles have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DriveLimits {
    /// The most current the drive may take from the line by the setting of the driver (`LineCurrentLimit`), A.
    pub line_current: Option<f64>,
    /// The limits never turn the power of the traction round: with a limit of the line current set, or with supply systems, the
    /// auxiliaries may take all there is.
    pub never_negative: bool,
    /// The most power of the electrodynamic brake with what the resistors take now ([`Braking::power_limit`]), kW; none, that
    /// of the definition.
    pub brake_power: Option<f64>,
    /// The share of the most braking force by the setting of the brake delays ([`BrakeLevels::share`]), where there is one.
    pub brake_level: Option<f64>,
    /// The part of this vehicle in the most power its whole train takes from the line, at the wheels with all its inverters
    /// working (`TrainTractionPowerLimit`), kW.
    pub train_power: Option<f64>,
}

/// What the drive gives in the step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DriveOutput {
    /// Of the motors, shown on the desk, A.
    pub motor_current: f64,
    /// kW.
    pub engine_power: f64,
    /// Of a motor, along the vehicle, N m.
    pub motor_moment: f64,
    /// Of a wheelset, N m.
    pub wheel_moment: f64,
    /// Of a wheelset at the rims, N.
    pub wheel_force: f64,
    /// Of the vehicle, N.
    pub force: f64,
}

/// The state of the drive.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InductionMotor {
    pub state: DriveState,
    /// The share of the force there is the drive gives, negative in braking.
    pub force_share: f64,
    /// Of the active inverters to all of them.
    pub inverter_ratio: f64,
    /// The switching frequency of the inverters, for their sound, Hz.
    pub switching_frequency: f64,
    pub inverters: Vec<Inverter>,
    /// The driver has switched the limit of the electrodynamic brake on ([`Braking::driver_limit`]).
    pub braking_limited: bool,
    /// The voltage of the line the power goes by, smoothed, V; kept only with [`InductionMotorConfig::power_by_voltage`].
    pub supply_voltage: f64,
}

/// The sign as the original takes it, 1 of 0.
fn sign(value: f64) -> f64 {
    if value >= 0.0 { 1.0 } else { -1.0 }
}

/// The efficiency of the gear the losses are counted with.
fn gear_efficiency(input: &DriveInput) -> f64 {
    max(input.transmission_efficiency, 0.01)
}

/// The share of the force by the logarithm of the share asked.
fn log_share(share: f64) -> f64 {
    math::ln(1.0 + 4.0 * share) / math::ln(5.0)
}

/// The switching frequency at the supply frequency by the rows.
fn switching_at(rows: &[SwitchingRow], supply: f64) -> f64 {
    // the last row whose next one isn't below the frequency; past the last pair of rows its line goes on
    let mut at = 0;
    while at + 2 < rows.len() && rows.get(at + 1).is_some_and(|row| row.supply < supply) {
        at += 1;
    }
    let row = rows.get(at).copied().unwrap_or_default();
    let next = rows.get(at + 1).copied().unwrap_or_default();
    (supply - row.supply) / max(1.0, next.supply - row.supply) * (next.switching - row.switching)
        + row.switching
}

impl InductionMotor {
    /// A drive with all its inverters working. No drive has more than 255 of them, whatever the definition says.
    pub fn new(config: &InductionMotorConfig) -> Self {
        let count = config.inverter_count.min(255) as usize;
        Self {
            inverters: vec![Inverter::default(); count],
            ..Self::default()
        }
    }

    /// How many of the inverters are active.
    pub fn active_inverters(&self) -> usize {
        self.inverters.iter().filter(|inverter| inverter.active).count()
    }

    /// Brings the force the drive gives towards the share asked, negative in braking, over the step of `dt` \[s\]: a little
    /// faster braking than driving; the wheels slipping take the force off as fast as it goes, no inverter active at once.
    pub fn follow(
        &mut self,
        config: &InductionMotorConfig,
        share: f64,
        braking: bool,
        slipping: bool,
        dt: f64,
    ) {
        let active = self.active_inverters() as f64;
        // a motor of no power has no inverters: none of them active, rather than NaN, which 0 of the force doesn't stop
        self.inverter_ratio = if config.inverter_count > 0 {
            active / f64::from(config.inverter_count)
        } else {
            0.0
        };
        let (mut share, rate) = if slipping {
            (0.0, 10.0)
        } else {
            (share, if braking { 5.0 } else { 4.0 })
        };
        if active == 0.0 {
            share = 0.0;
            self.force_share = 0.0;
        }
        self.force_share += max(min(share - self.force_share, 0.02), -0.02) * 12.0 * rate * dt;
    }

    /// The voltage the power goes by follows that of the line: the force draws the voltage down, so a drive answering each step to
    /// the one before would swing on a weak supply (`FollowSupply`). Called before [`Self::update`].
    pub fn follow_supply(&mut self, config: &InductionMotorConfig, voltage: f64, dt: f64) {
        /// Of the numerical model, not of a vehicle, s.
        const TIME: f64 = 0.5;
        if !config.power_by_voltage.is_empty() {
            self.supply_voltage += (voltage.abs() - self.supply_voltage) * min(1.0, dt / TIME);
        }
    }

    /// The limit of the electrodynamic brake the driver has switched on, if it holds now, kN (`DriverLimitOn`).
    pub fn driver_limit(&self, config: &InductionMotorConfig) -> Option<f64> {
        let limit = config.braking.driver_limit;
        (self.braking_limited && limit > 0.0).then_some(limit)
    }

    /// The driver switches that limit over, on a vehicle which has it (`ToggleBrakingLimit`).
    pub fn toggle_braking_limit(&mut self, config: &InductionMotorConfig) {
        self.braking_limited = config.braking.driver_limit > 0.0 && !self.braking_limited;
    }

    /// The forces of the braking within the most of them \[kN\] (`capBraking`).
    fn cap_braking(&mut self, most: f64) {
        let state = &mut self.state;
        state.full_force = min(state.full_force, most);
        state.max_force = clamp(state.max_force, -most, most);
        state.force = clamp(state.force, -most, most);
    }

    /// What the options of the vehicle take off the forces of its braking at the speed \[km/h\]: the curve, the limit of the
    /// driver and the inverters out. One with none of them keeps the forces it has (`ApplyBrakingOptions`).
    fn apply_braking_options(&mut self, config: &InductionMotorConfig, speed: f64) {
        if !config.braking_force_by_speed.is_empty() {
            self.cap_braking(level_curve(&config.braking_force_by_speed, speed));
        }
        let ratio = self.inverter_ratio;
        // the limit is of the whole vehicle, so fewer inverters may give more each
        if let Some(limit) = self.driver_limit(config)
            && ratio > 0.0
        {
            self.cap_braking(limit / ratio);
        }
        // the force stays that of all the motors: the drive takes the working ones of it
        if config.braking.goes_on_with_inverters_out && ratio < 1.0 {
            self.state.full_force *= ratio;
            self.state.max_force *= ratio;
        }
    }

    /// The force the motors give at full and at the setting, braking within the power and the force of the electrodynamic
    /// brake, driving within the power and the starting force.
    fn limit_forces(&mut self, config: &InductionMotorConfig, input: &DriveInput) {
        let losses = self.takes_losses(config);
        let state = &mut self.state;
        let share = self.force_share;
        if share < 0.0 {
            let braking = &config.braking;
            let by_power = state.power_limit * 3.6 / if input.speed != 0.0 { input.speed } else { 0.001 };
            let against = -sign(input.velocity) * input.direction;
            // the most the motors hold; with the losses counted at the wheels, where those of the gear brake too
            let most = if losses {
                state.absolute_max_force / gear_efficiency(input)
            } else {
                state.absolute_max_force
            };
            state.full_force = min(by_power, min(braking.max_force, most));
            state.max_force = against * min(by_power, min(-braking.max_force * share, most));
            let share = if config.log_force {
                let curved = -log_share(-share);
                // the curve gives more than the setting, but not more than the level of the brake delays
                input
                    .limits
                    .brake_level
                    .map_or(curved, |level| max(curved, -level))
            } else {
                share
            };
            state.force = against * min(by_power, min(-braking.max_force * share, most));
            if self.inverter_ratio < 1.0 && !braking.goes_on_with_inverters_out {
                state.full_force = 0.0;
            }
            self.apply_braking_options(config, input.speed);
        } else {
            let traction = &config.traction;
            state.full_force = min(
                min(
                    3.6 * state.power_limit / max(input.speed, 1.0),
                    traction.starting_force - input.speed * traction.force_drop_per_speed,
                ),
                state.absolute_max_force,
            );
            state.max_force = state.full_force * share;
            let share = if config.log_force { log_share(share) } else { share };
            state.force = state.full_force * share;
        }
    }

    /// A step of the motors and their inverters: the voltage, the frequency, the currents, the moment and the force.
    pub fn update(&mut self, config: &InductionMotorConfig, input: &DriveInput) -> DriveOutput {
        let InductionMotorConfig {
            winding, converter, ..
        } = config;
        let axles = f64::from(input.powered_axles);
        let (link_voltage, volts_per_hertz) = if input.braking {
            (converter.braking_link_voltage, converter.braking_volts_per_hertz)
        } else {
            (converter.max_link_voltage, converter.volts_per_hertz)
        };

        let state = &mut self.state;
        state.link_voltage = min(input.voltage - converter.voltage_drop, link_voltage);
        state.critical_frequency = state.link_voltage / volts_per_hertz;
        let limits = &input.limits;
        state.power_limit = if self.force_share < 0.0 {
            limits.brake_power.unwrap_or(config.braking.max_power)
        } else {
            let most_current = limits.line_current.unwrap_or(config.traction.max_current);
            let by_current = 0.001
                * input.voltage
                * (most_current - converter.no_load_current)
                * (2.0 * PI)
                * winding.torque_per_current
                / winding.pole_pairs
                / winding.volts_per_hertz;
            let limit = min(config.max_power(input.speed), by_current);
            let limit = if limits.never_negative {
                max(limit, 0.0)
            } else {
                limit
            };
            let limit = match input.genset_power_limit {
                // on the genset of a dual-mode vehicle the traction takes no more than the genset gives
                Some(genset) => min(limit, genset),
                None if !config.power_by_voltage.is_empty() => {
                    let share = level_curve(&config.power_by_voltage, self.supply_voltage.abs());
                    min(limit, config.max_power(input.speed) * share)
                }
                None => limit,
            };
            limits.train_power.map_or(limit, |train| min(limit, train))
        };
        // a slip share gone astray (no force at all to give) has to find its way back: the order of the arguments counts
        let weakening = min(
            1.0,
            state.critical_frequency
                / max(
                    input.turns.abs() * winding.pole_pairs + winding.max_slip_frequency * state.slip_share,
                    winding.max_slip_frequency,
                ),
        ) * volts_per_hertz
            / winding.volts_per_hertz;
        state.absolute_max_force = 0.001
            * (weakening * weakening)
            * (winding.max_slip_frequency * winding.current_per_slip * winding.torque_per_current)
            * input.gear_ratio
            * axles
            * 2.0
            / input.wheel_diameter;
        self.limit_forces(config, input);

        for inverter in &mut self.inverters {
            inverter.request = if inverter.active { self.force_share } else { 0.0 };
            inverter.error = inverter.failed || (inverter.fails_driving && inverter.request != 0.0);
            inverter.active = inverter.switched_on && !inverter.error;
        }

        let losses = self.takes_losses(config);
        let state = &mut self.state;
        let turning = input.direction * input.turns * winding.pole_pairs;
        state.slip_share = state.force / state.absolute_max_force;
        if losses {
            state.slip_share *= gear_efficiency(input);
        }
        state.slip_frequency = state.slip_share * winding.max_slip_frequency;
        state.supply_frequency = turning + state.slip_frequency;
        state.flux = if state.supply_frequency.abs() <= state.critical_frequency {
            volts_per_hertz / winding.volts_per_hertz
        } else {
            state.link_voltage / winding.volts_per_hertz / state.supply_frequency.abs()
        };
        state.voltage = state.flux * state.supply_frequency * winding.volts_per_hertz;
        state.torque_current = (state.supply_frequency - turning) * winding.current_per_slip * state.flux;
        state.field_current = state.torque_current * winding.field_current_ratio;
        state.torque = state.flux * state.torque_current * winding.torque_per_current;
        state.line_current = state.torque_current * axles * self.inverter_ratio * state.voltage
            / (input.voltage - converter.voltage_drop)
            + converter.no_load_current;
        state.mechanical_power =
            input.direction_active * state.torque * axles * self.inverter_ratio * input.turns * (2.0 * PI)
                / 1000.0;
        state.electrical_power = state.line_current * input.voltage / 1000.0;
        state.efficiency = state.mechanical_power / state.electrical_power;
        if losses {
            self.take_losses(config, input);
        }

        let state = &mut self.state;
        let motor_moment = state.torque * input.direction;
        let wheel_moment = if losses {
            motor_moment * input.gear_ratio / gear_efficiency(input)
        } else {
            motor_moment * input.gear_ratio * input.transmission_efficiency
        };
        let wheel_force = wheel_moment * 2.0 / input.wheel_diameter;
        let force = wheel_force * axles * self.inverter_ratio;
        let output = DriveOutput {
            motor_current: state.field_current,
            // that of the inverters which work, as in the original since its pull request 1347 (before, all of them)
            engine_power: (state.torque_current * state.voltage * axles * self.inverter_ratio).abs() / 1000.0,
            motor_moment,
            wheel_moment,
            wheel_force,
            force,
        };
        state.force = input.direction * force / 1000.0;
        self.switching_frequency = self.switching(config, input.braking);
        output
    }

    /// The vehicle brakes with its motors and has the losses of that counted (`ElectrodynamicLosses`).
    fn takes_losses(&self, config: &InductionMotorConfig) -> bool {
        config.braking.losses && self.force_share < 0.0
    }

    /// The current the motors give back to the line, less by the losses (`TakeElectrodynamicLosses`).
    fn take_losses(&mut self, config: &InductionMotorConfig, input: &DriveInput) {
        let (winding, converter) = (&config.winding, &config.converter);
        let state = &mut self.state;
        // the constants of the motor give its losses as what it takes over the power of its shaft. A motor which gives power
        // back loses the same share of it, so it returns less than the shaft takes, not more
        let efficiency = min(
            1.0,
            (2.0 * PI) * winding.torque_per_current / (winding.pole_pairs * winding.volts_per_hertz),
        );
        // the converter drops its voltage on the way to the line as well
        let returned = state.torque_current
            * f64::from(input.powered_axles)
            * self.inverter_ratio
            * state.voltage
            * (efficiency * efficiency)
            / (input.voltage + converter.voltage_drop);
        if returned >= 0.0 {
            return; // so slow that the motors take power to brake
        }
        state.line_current = returned + converter.no_load_current;
        state.electrical_power = state.line_current * input.voltage / 1000.0;
        if state.electrical_power < 0.0 {
            // what comes out of what goes in
            state.efficiency = state.electrical_power / state.mechanical_power;
        }
    }

    /// The switching frequency of the inverters at the supply frequency, from the list of the drive or of its brake.
    fn switching(&self, config: &InductionMotorConfig, braking: bool) -> f64 {
        let rows = if braking && !config.braking_switching.is_empty() {
            &config.braking_switching
        } else {
            &config.switching
        };
        let supply = self.state.supply_frequency.abs();
        if !rows.is_empty() && self.state.field_current.abs() > 1.0 && supply > 0.0001 {
            switching_at(rows, supply)
        } else {
            0.0
        }
    }

    /// The drive without power, or blocked by the vigilance control.
    pub fn switch_off(&mut self) {
        for inverter in &mut self.inverters {
            inverter.active = false;
        }
        self.force_share = 0.0;
        self.state = DriveState::default();
        self.switching_frequency = 0.0;
    }
}

#[cfg(test)]
mod tests;
