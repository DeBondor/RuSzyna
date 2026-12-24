// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulation.cpp (process_commands: resetconsist)
//! The commands of the vehicles, and what puts damaged ones right again.

use rsz_core::VehicleId;
use rsz_physics::{CommandResult, VehicleCommand};

use super::VehicleWorld;

impl VehicleWorld {
    /// Gives a vehicle a command, as its driver, the scenery or another program does.
    pub fn command(&mut self, id: VehicleId, command: VehicleCommand) -> CommandResult {
        self.wake_parked(id);
        let on_axles = matches!(command, VehicleCommand::Rerail | VehicleCommand::RepairDamage);
        let result = self.fleet.command(id, command);
        if on_axles && let Some(vehicle) = self.vehicle_mut(id) {
            // a standing one isn't placed anew, but this one was beside the rails: it goes back over its axles
            vehicle.state.on_ground = true;
        }
        result
    }

    /// Makes a whole train as good as new: no damage, on the rails, its counters of the distance at 0, its broken pantographs
    /// folded down (`resetconsist`). False: there is no such vehicle.
    pub fn repair_train(&mut self, id: VehicleId) -> bool {
        if self.vehicle(id).is_none() {
            return false;
        }
        for id in super::trains::coupled(&self.fleet, id) {
            // it can't be refused
            let _ = self.command(id, VehicleCommand::RepairDamage);
            if let Some(body) = self.fleet.vehicle_mut(id) {
                body.state.body.distance = 0.0;
            }
            let Some(vehicle) = self.vehicle_mut(id) else {
                continue;
            };
            let stock = vehicle.stock.clone();
            for (arms, measures) in vehicle
                .state
                .moves
                .pantographs
                .iter_mut()
                .zip(&stock.parts.pantographs)
            {
                if arms.is_broken() {
                    *arms = measures.folded();
                }
            }
        }
        true
    }
}
