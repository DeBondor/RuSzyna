// SPDX-License-Identifier: MPL-2.0
//! What a cab asks of the world, done by the world of `rsz-vehicle` as far as that can.

use rsz_vehicle::world::VehicleWorld;

use crate::cab::CabRequest;

/// Does what a cab asked for. What only others can do comes back: the radio, the driver of the program, going to another vehicle, and
/// the way of the train, for its driver to find.
pub fn carry_out(request: CabRequest, world: &mut VehicleWorld) -> Option<CabRequest> {
    match request {
        CabRequest::SetLamps(vehicle) => world.set_lamps(vehicle),
        CabRequest::CustomLamps(vehicle, lamps) => {
            world.set_custom_lamps(vehicle, lamps);
            world.set_lamps(vehicle);
        }
        CabRequest::FollowDimmer(vehicle) => world.follow_dimmer(vehicle),
        // a coupling which doesn't go is seen by the vehicles not being joined
        CabRequest::Couple(vehicle, end) => drop(world.couple(vehicle, end)),
        CabRequest::Uncouple(vehicle, end) => drop(world.uncouple(vehicle, end)),
        CabRequest::AttachAdapter(vehicle, end) => drop(world.attach_adapter(vehicle, end, false)),
        CabRequest::RemoveAdapter(vehicle, end) => drop(world.remove_adapter(vehicle, end)),
        other => return Some(other),
    }
    None
}
