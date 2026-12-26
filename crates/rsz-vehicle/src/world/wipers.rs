// SPDX-License-Identifier: MPL-2.0
//! The step of the wipers of a vehicle in its train.

use rsz_core::VehicleId;
use rsz_physics::cab::update_wipers;
use rsz_physics::cab::wipers::WiperSupply;
use rsz_vehicle_def::fiz::Start;

use super::VehicleWorld;
use super::trains::coupled;

impl VehicleWorld {
    /// The wipers go on by the time \[s\]. The motors ask the battery of their own vehicle, as in the original. Wipers of our own in a car whose
    /// battery is never on, as the driving cars of many electric units, have the voltage of the train like the rest of its cab. It is told by the
    /// batteries of the train, which a machine that only shows it knows too.
    pub(super) fn move_wipers(&mut self, id: VehicleId, total: f64) {
        let borrows = self.vehicle(id).is_some_and(|vehicle| {
            vehicle.stock.mmd.models.wipers.is_empty()
                && vehicle.stock.parts.wipers > 0
                && vehicle.stock.definition.fiz.control.starts.battery == Start::Disabled
        });
        let is_powered = borrows && {
            let is_on = |id: VehicleId| {
                let body = self.fleet.vehicle(id);
                body.is_some_and(|body| body.state.electrics.low_voltage.battery_on)
            };
            coupled(&self.fleet, id).into_iter().any(is_on)
        };
        self.fleet.with_own_turn(id, |turn| {
            if !is_powered {
                update_wipers(turn, total);
                return;
            }
            let own = turn.own();
            let supply = WiperSupply {
                cab: own.state.cab.active,
                battery_on: true,
                main_reservoir_pressure: own.state.air.supply.main_reservoir_pressure,
            };
            let config = &own.definition.fiz.wipers;
            own.state.cab.wipers.update(config, &supply, total);
        });
    }
}
