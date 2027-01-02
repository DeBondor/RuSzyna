// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/inductionmotor.h (ElectrodynamicBrakeLevels), physics/components/traction.cpp (electrodynamicLevelShare, electrodynamicPowerLimit, brakingResistorShare, updateBrakingResistorShare, followResistorShare, brakingResistorCurrent, lineCurrentReturned)
//! Where the energy of the electrodynamic brake goes, back to the line or to the resistors, and what that leaves of the brake.
//! The keys of it (`PhRes`, `RecupOff`, `RecupVMax`, `EimEDLevel:`) are in the newer original only (feat/br189-physics);
//! a vehicle without them has the formulas there always were.

use super::Braking;
use crate::num::{max, min};
use serde::{Deserialize, Serialize};

/// The most force of the electrodynamic brake by the setting of the brake delays, kN; 0: the most the brake has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BrakeLevels {
    pub goods: f64,
    pub passenger: f64,
    pub rapid: f64,
}

/// What the share of the energy going to the resistors follows in a step.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnergyShare {
    /// Of the line, V.
    pub voltage: f64,
    /// The most voltage of the pantographs, V.
    pub max_voltage: f64,
    /// The vehicle runs on its genset, which takes nothing back.
    pub on_genset: bool,
    /// The current of the drive, under zero in braking, A.
    pub line_current: f64,
}

impl BrakeLevels {
    /// The vehicle has them.
    pub fn defined(&self) -> bool {
        self.goods > 0.0 || self.passenger > 0.0 || self.rapid > 0.0
    }

    /// The share of the most force `max_force` \[kN\] the vehicle brakes with at the setting of its brake delays; all of it
    /// without the levels.
    pub fn share(&self, max_force: f64, rapid: bool, goods: bool) -> f64 {
        let level = if rapid {
            self.rapid
        } else if goods {
            self.goods
        } else {
            self.passenger
        };
        if level > 0.0 {
            min(level / max_force, 1.0)
        } else {
            1.0
        }
    }
}

impl Braking {
    /// The definition says where the energy of the brake goes.
    pub fn defines_energy_share(&self) -> bool {
        self.resistor_max_power.is_some() || self.recuperation_off || self.recuperation_max_voltage > 0.0
    }

    /// The share of the energy which goes to the resistors, 0 to 1, with the one of the last step: known ahead of the first
    /// step of a braking where nothing can go back to the line.
    pub fn resistor_share(&self, last: f64, on_genset: bool) -> f64 {
        if on_genset || self.recuperation_off {
            1.0
        } else {
            last.clamp(0.0, 1.0)
        }
    }

    /// The most power of the brake at the wheels, kW, with this share of its energy going to the resistors: what they can't
    /// take of it isn't braked with.
    pub fn power_limit(&self, share: f64) -> f64 {
        match self.resistor_max_power {
            None => self.max_power,
            // no resistors: the brake gives way as the line stops taking the energy
            Some(0.0) => self.max_power * (1.0 - share),
            Some(resistors) if share > 0.0 => min(self.max_power, resistors / share),
            Some(_) => self.max_power,
        }
    }

    /// The share of the energy going to the resistors after a step of `dt` \[s\], from the one before. With the keys the force of
    /// the brake goes by it too, and the line answers the current it gets back with its voltage, so it goes to the one of the
    /// voltage without a jump, and the two settle. Without them it may go over 1, as in the original.
    pub fn next_resistor_share(&self, share: f64, now: &EnergyShare, dt: f64) -> f64 {
        if self.defines_energy_share() {
            return self.follow_resistor_share(share, now, dt);
        }
        if now.line_current >= 0.0 {
            share * (1.0 - 2.0 * dt)
        } else if now.on_genset {
            // the generator set takes nothing back
            1.0
        } else if now.voltage.abs() < now.max_voltage {
            share * (1.0 - dt)
        } else {
            max(
                share * (1.0 - 0.2 * dt),
                0.007 * (now.voltage.abs() - (now.max_voltage - 100.0)),
            )
        }
    }

    fn follow_resistor_share(&self, share: f64, now: &EnergyShare, dt: f64) -> f64 {
        /// Of the highest voltage, where the share grows from none to all.
        const BAND: f64 = 0.04;
        /// s.
        const LAG: f64 = 1.0;
        if now.on_genset || self.recuperation_off {
            return 1.0;
        }
        let most = if self.recuperation_max_voltage > 0.0 {
            self.recuperation_max_voltage
        } else {
            now.max_voltage
        };
        // a vehicle which gives no highest voltage has nowhere to send the energy
        let target = if most > 0.0 {
            (1.0 - (1.0 - now.voltage.abs() / most) / BAND).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let share = share + (target - share) * min(dt / LAG, 1.0);
        if (target == 0.0 || target == 1.0) && (target - share).abs() < 0.001 {
            target // it gets there, so the resistors are off with a line that takes it all
        } else {
            share
        }
    }

    /// The current of the vehicle from the line, A, under zero back to it: that of the drive without what the resistors take.
    pub fn returned_current(&self, line_current: f64, share: f64, on_genset: bool) -> f64 {
        if !self.defines_energy_share() {
            return line_current * (0.01 + min(0.99, 0.99 - share));
        }
        // without resistors what the line doesn't take isn't braked with
        if line_current < 0.0 && self.resistor_max_power != Some(0.0) {
            line_current * (1.0 - self.resistor_share(share, on_genset))
        } else {
            line_current
        }
    }

    /// The current of the braking resistors, A: what the drive gives and the line doesn't get.
    pub fn resistor_current(&self, line_current: f64, share: f64, on_genset: bool) -> f64 {
        if line_current >= 0.0 || self.resistor_max_power == Some(0.0) {
            return 0.0;
        }
        -line_current - max(0.0, -self.returned_current(line_current, share, on_genset))
    }
}
