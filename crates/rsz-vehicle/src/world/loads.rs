// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/load.cpp (LoadExchange, LoadExchangeTime), world/station.cpp (update_load)
//! The passengers and goods of whole trains at their stops.

use rsz_core::VehicleId;
use rsz_vehicle_def::fiz::Couplings;

use super::{VehicleWorld, WorldVehicle};
use crate::load::{self, Platforms, Stop};

impl VehicleWorld {
    /// A train is at its stop: the passengers of each of its vehicles, from this one towards the rear, come out and in. Returns how
    /// long it takes \[s\]: the time of the slowest vehicle.
    pub fn arrive_at_stop(&mut self, first: VehicleId, stop: Stop) -> f32 {
        let Some(rearward) = self.vehicle(first).map(WorldVehicle::rearward) else {
            return 0.0;
        };
        let mut time = 0.0_f32;
        let mut train = vec![first];
        train.extend(
            super::trains::beyond(&self.fleet, first, rearward, Couplings(!0)).map(|joint| joint.vehicle),
        );
        for id in train {
            let Some(Some(vehicle)) = self.vehicles.get_mut(id.index()) else {
                continue;
            };
            let state = &mut vehicle.state;
            time = time.max(load::arrive(
                &mut self.fleet,
                id,
                &mut state.exchange,
                state.along,
                stop,
            ));
        }
        time
    }

    /// So much of what a vehicle carries is to come out, and so much to go in, at platforms on these sides of the train. It goes on
    /// by itself while the vehicle stands with its doors open.
    pub fn exchange_load(&mut self, id: VehicleId, unload: f32, load: f32, platforms: Platforms) -> bool {
        let sound = |amount: f32| amount.is_finite() && amount >= 0.0;
        if !sound(unload) || !sound(load) {
            return false;
        }
        let Some(vehicle) = self.vehicle_mut(id) else {
            return false;
        };
        vehicle.state.exchange.add(unload, load, platforms);
        true
    }

    /// How long the exchange of a vehicle still takes \[s\], 0 with nothing to do.
    pub fn exchange_time(&self, id: VehicleId) -> f32 {
        let (Some(vehicle), Some(body)) = (self.vehicle(id), self.fleet.vehicle(id)) else {
            return 0.0;
        };
        vehicle
            .state
            .exchange
            .time_left(body.definition(), &body.state, vehicle.state.along)
    }

    /// How long the exchange of a whole train still takes \[s\]: that of its slowest vehicle.
    pub fn train_exchange_time(&self, id: VehicleId) -> f32 {
        let train = super::trains::coupled(&self.fleet, id);
        train
            .into_iter()
            .map(|id| self.exchange_time(id))
            .fold(0.0, f32::max)
    }
}
