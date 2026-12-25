// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulation.cpp (process_commands: resetconsist), vehicle/dynamic/movement.cpp (move_set)
//! The commands of the vehicles, what puts damaged ones right again, and a train moved along its track by hand.

use rsz_core::{End, VehicleId};
use rsz_physics::{CommandResult, VehicleCommand};
use rsz_track::Network;
use rsz_vehicle_def::fiz::Couplings;

use super::VehicleWorld;

/// The speed a repaired vehicle is left with \[m/s\]: none, but its place is reckoned anew.
const STOPPED: f64 = 0.000_001;
/// A train is moved by hand in pieces of this at most \[m\], so that all its vehicles stay near to each other.
const PIECE: f64 = 100.0;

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

    /// Stops a whole train and makes it as good as new: no damage, on the rails, its counters of the distance at 0, its broken pantographs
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
                body.state.body.velocity = STOPPED;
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

    /// Moves a whole train along its track at once \[m\], over the switches as they lie, forwards with more than 0 (`move_set`): as the
    /// driver of the train sees it, or else the order its vehicles were put down in. The vehicles beside their track stay there.
    /// False, and nothing is moved: there is no such vehicle, or the tracks end before that. The original pushes the train off their
    /// end then.
    pub fn shift_train(&mut self, network: &mut Network, id: VehicleId, distance: f64) -> bool {
        let Some(along) = self.vehicle(id).map(|vehicle| vehicle.state.along) else {
            return false;
        };
        let train = self.train(id, End::Front, Couplings::COUPLER);
        // as the vehicle asked about looks
        let distance = if along { distance } else { -distance };
        let leading = if distance > 0.0 {
            train.first()
        } else {
            train.last()
        };
        let Some((first, same_way)) = leading.copied().filter(|_| distance.is_finite()) else {
            return false;
        };
        let end = if (distance > 0.0) == same_way {
            End::Front
        } else {
            End::Rear
        };
        let length = self
            .vehicle(first)
            .map_or(0.0, |vehicle| vehicle.stock.definition.length());
        let wanted = distance.abs() + length;
        let way = self.way_ahead(first, end, wanted, network);
        // the last bit of the sum isn't a reason
        if way
            .last()
            .is_none_or(|leg| leg.start + (leg.to - leg.from).abs() < wanted - 0.01)
        {
            return false;
        }
        let pieces = (distance.abs() / PIECE).ceil().max(1.0);
        for _ in 0..pieces as u32 {
            for (id, same_way) in &train {
                let is_beside = self
                    .fleet
                    .vehicle(*id)
                    .is_none_or(|body| body.state.off_track.active);
                if !is_beside {
                    let piece = distance / pieces;
                    self.move_vehicle(*id, if *same_way { piece } else { -piece }, network);
                    self.locate(*id);
                }
            }
        }
        true
    }
}
