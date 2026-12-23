// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/update.cpp (updateCurrentCollectors, updatePantographVoltage)
//! The energy meter.

use rsz_core::ByEnd;

use super::sources::catenary_current;
use super::state::EnergyMeter;
use crate::fleet::Turn;

/// The joules of a kilowatt hour.
const KILOWATT_HOUR: f64 = 3_600_000.0;

impl EnergyMeter {
    /// Counts the current through one pantograph \[A\] at its voltage \[V\]. A current of 0 or below, given back into the line,
    /// goes to what is returned, with its sign.
    pub fn count(&mut self, voltage: f64, current: f64, dt: f64) {
        let meter = if current > 0.0 {
            &mut self.drawn
        } else {
            &mut self.returned
        };
        *meter += voltage * current * dt / KILOWATT_HOUR;
    }
}

/// Counts the energy of a frame of the vehicle, once the voltages of its pantographs are known. `fitted` are the pantographs
/// it has which aren't broken, `touching` how many of them touch the wire: they share the current. Returns the current through
/// each of them \[A\], which the wire has to give.
pub fn count_energy(turn: &mut Turn<'_, '_>, fitted: ByEnd<bool>, touching: u32, dt: f64) -> f64 {
    let current = catenary_current(turn) / f64::from(touching.max(1));
    let electrics = &mut turn.state_mut().electrics;
    for end in rsz_core::End::BOTH {
        if fitted[end] {
            let voltage = electrics.pantograph_circuit.voltage[end];
            electrics.energy.count(voltage, current, dt);
        }
    }
    current
}
