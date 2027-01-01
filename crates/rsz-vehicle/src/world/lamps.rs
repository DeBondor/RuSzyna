// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/lights.cpp (SetLights, RaLightsSet)
//! The lamps of a whole train, as the selector of the cab has them.

use rsz_core::{ByEnd, End, VehicleId};
use rsz_physics::VehicleCommand;
use rsz_physics::types::LampSet;
use rsz_vehicle_def::fiz::Couplings;

use super::VehicleWorld;
use super::trains::beyond;
use crate::lights::{self, CUSTOM_POSITION, END_OF_TRAIN, LightSwitches};

impl VehicleWorld {
    /// Lights the lamps of a vehicle and of all it controls, as the selector of its cab says: the head of the train at one end of
    /// it, its tail at the other, none between coupled vehicles (`SetLights`). To be called when the selector was moved, when a cab
    /// was switched on or off, and when the driver has looked over his train.
    pub fn set_lamps(&mut self, id: VehicleId) {
        let (Some(vehicle), Some(body)) = (self.vehicle(id), self.fleet.vehicle(id)) else {
            return;
        };
        let occupied = body.state.cab.occupied;
        let cab_faces_head = (if vehicle.state.along { occupied } else { -occupied }) >= 0;
        let selected = lights::selected(body.definition(), &body.state, vehicle.state.custom_lamps);
        // the custom position keeps the lights lit at coupled ends as well
        let ignores_couplings = body.state.electrics.lights.position == CUSTOM_POSITION;
        let mut consist = vec![id];
        for end in End::BOTH {
            consist.extend(beyond(&self.fleet, id, end, Couplings::CONTROL).map(|joint| joint.vehicle));
        }
        for id in consist {
            let (Some(vehicle), Some(body)) = (self.vehicle(id), self.fleet.vehicle(id)) else {
                continue;
            };
            let coupled =
                ByEnd(End::BOTH.map(|end| {
                    !ignores_couplings && body.state.couplers[end].couplings.has(Couplings::COUPLER)
                }));
            let lamps = lights::of_vehicle(selected, cab_faces_head, vehicle.state.along, coupled);
            self.light_ends(id, Some(lamps.head), Some(lamps.tail));
        }
    }

    /// The lamps of the position of the selector for lights set one by one ([`CUSTOM_POSITION`]), in front of the cab at the front of
    /// a vehicle and behind it. They are lit by [`VehicleWorld::set_lamps`]. False: there is no such vehicle.
    pub fn set_custom_lamps(&mut self, id: VehicleId, lamps: ByEnd<LampSet>) -> bool {
        self.vehicle_mut(id)
            .map(|vehicle| vehicle.state.custom_lamps = lamps)
            .is_some()
    }

    /// Lights the lamps of one vehicle at its end towards the head of the train and at that towards the tail; None leaves an end
    /// as it is. Only the lamps it has are lit (`RaLightsSet`).
    pub fn light_ends(&mut self, id: VehicleId, head: Option<LampSet>, tail: Option<LampSet>) {
        let (Some(vehicle), Some(body)) = (self.vehicle(id), self.fleet.vehicle(id)) else {
            return;
        };
        let rear = vehicle.rearward();
        let look = &vehicle.stock.look;
        let has = |end: End, lamps: LampSet| LampSet(look.lamps(end).0 & lamps.0);
        let at_tail = tail.map(|lamps| {
            let lamps = if lamps == END_OF_TRAIN {
                lights::end_of_train(body.definition(), &body.state, look.lamps(rear))
            } else {
                lamps
            };
            has(rear, lamps)
        });
        let at_head = head.map(|lamps| has(rear.other(), lamps));
        for (end, lamps) in [(rear.other(), at_head), (rear, at_tail)] {
            if let Some(lamps) = lamps {
                self.order(id, VehicleCommand::SetLitLights { end, lamps });
            }
        }
        if head.is_some() {
            self.follow_dimmer(id);
        }
    }

    /// The headlights are neither off nor dimmed nor on high beam any more: the computer doesn't work the dimmer, and what a person left
    /// it at would hide or dim the lamps the computer lights (`TakeControl`).
    pub fn forget_dimmer(&mut self, id: VehicleId) {
        if let Some(vehicle) = self.vehicle_mut(id) {
            vehicle.state.lamp_switches = LightSwitches::default();
        }
    }

    /// Takes over the position of the dimmer in a vehicle a person drives (`SetLightDimmings`).
    pub fn follow_dimmer(&mut self, id: VehicleId) {
        let Some(body) = self.fleet.vehicle(id) else {
            return;
        };
        let Some(vehicle) = self.vehicles.get_mut(id.index()).and_then(Option::as_deref_mut) else {
            return;
        };
        if vehicle.state.crew.as_ref().is_some_and(|crew| crew.person) {
            vehicle
                .state
                .lamp_switches
                .follow_dimmer(body.definition(), &body.state);
        }
    }
}
