// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/supplysystem.h
//! The supply systems of a multi-system vehicle with induction motors (`SupplySystem1:` to `SupplySystem4:`, in the newer
//! original only, feat/br189-physics). Each says at what voltage it is picked and what of the drive is different on it. The
//! vehicle picks one by the voltage of the wire while its line breaker is open, and keeps it as long as the breaker is closed.

use super::InductionMotorConfig;
use rsz_core::math;
use serde::{Deserialize, Serialize};

/// A supply system, with the whole drive as it is on it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SupplySystem {
    /// The number of its section.
    pub number: i32,
    /// V.
    pub nominal_voltage: f64,
    /// V.
    pub min_voltage: f64,
    /// V.
    pub max_voltage: f64,
    /// The voltage the overvoltage trip opens the line breaker over, V.
    pub trip_voltage: f64,
    /// What of the limit of the line current the auxiliaries take, A.
    pub current_reserve: f64,
    /// The drive with what the system sets in it.
    pub drive: InductionMotorConfig,
}

impl SupplySystem {
    /// It takes the voltage \[V\], up to the overvoltage trip: between the highest voltage and it the vehicle still runs, the
    /// energy of the brake going to the resistors.
    pub fn takes(&self, voltage: f64) -> bool {
        voltage >= self.min_voltage && voltage <= self.trip_voltage
    }
}

/// The system for the voltage \[V\]: where two of them take it, the one whose nominal voltage it is nearer to, by their ratio.
pub fn pick_supply_system(systems: &[SupplySystem], voltage: f64) -> Option<usize> {
    let mut picked = None;
    let mut nearest = f64::MAX;
    for (index, system) in systems.iter().enumerate() {
        if !system.takes(voltage) {
            continue;
        }
        let distance = math::ln(voltage / system.nominal_voltage).abs();
        if distance < nearest {
            nearest = distance;
            picked = Some(index);
        }
    }
    picked
}

impl InductionMotorConfig {
    /// The motors switched from star to delta. A winding of the star has 1/sqrt(3) of the voltage between the phases, one of the
    /// delta all of it: the same flux takes sqrt(3) times less voltage per hertz, and the same torque sqrt(3) times more current
    /// of the inverter.
    pub fn switch_to_delta(&mut self) {
        let ratio = 3.0_f64.sqrt();
        self.winding.volts_per_hertz /= ratio;
        self.winding.torque_per_current /= ratio;
        self.winding.current_per_slip *= ratio;
        self.converter.volts_per_hertz /= ratio;
        self.converter.braking_volts_per_hertz /= ratio;
    }
}
