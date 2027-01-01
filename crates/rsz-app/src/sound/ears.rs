// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/soundvariants.cpp (listener_location) in which compartment one listens from
//! Where one listens from, as the walls of the vehicles count it.

use rsz_audio::{Listener, ListenerPlace};
use rsz_core::glam::DVec3;
use rsz_vehicle_def::cab::CabPlace;

use crate::camera::Shot;
use crate::world::scene::{Scene, VehicleScene};

/// A head this far outside of the room of a cab is still in it, metres.
const LEANING: f64 = 0.4;

/// The cab a place in a vehicle is in. Not in any of them it is between them: in the engine room, or among the passengers. The original
/// has no passengers who listen, but its files count three rooms in a vehicle, and those of multiple units give the middle one the
/// values of their saloon (`loading: [ 0 0.1 0 .. ]`, `converter: [ 0.1 1 0.1 .. ]`): it is what lies behind the walls of both cabs.
fn cab_at(vehicle: &VehicleScene, place: DVec3) -> ListenerPlace {
    let cabs = &vehicle.kind.def.mmd.cabs;
    let is_in = |cab: CabPlace| {
        cabs.get(cab).is_some_and(|cab| {
            let [one, other] = cab.room.map(|corner| DVec3::from(corner.map(f64::from)));
            let (low, high) = (one.min(other), one.max(other));
            // how high the room is isn't always told
            let within = |at: f64, low: f64, high: f64| (low - LEANING..=high + LEANING).contains(&at);
            high.z > low.z && within(place.x, low.x, high.x) && within(place.z, low.z, high.z)
        })
    };
    if is_in(CabPlace::Front) {
        ListenerPlace::FrontCab
    } else if is_in(CabPlace::Rear) {
        ListenerPlace::RearCab
    } else {
        ListenerPlace::EngineCompartment
    }
}

/// The listener of a shot.
pub fn listener(scene: &Scene, shot: &Shot) -> Listener {
    let inside = shot.inside.and_then(|id| scene.vehicle(id));
    let open = scene.noises.as_ref().is_some_and(|noises| noises.open);
    let place = match (inside, shot.follows) {
        (Some(_), _) if open => ListenerPlace::CabWindow,
        (Some(vehicle), _) => cab_at(vehicle, vehicle.motion.pose.to_local(shot.position)),
        (None, _) if shot.inside.is_some() => ListenerPlace::EngineCompartment,
        // the head is out of the window
        (None, Some(_)) if shot.is_at_window() => ListenerPlace::CabWindow,
        (None, Some(_)) => ListenerPlace::AttachedCamera,
        (None, None) => ListenerPlace::FreeCamera,
    };
    Listener {
        position: shot.position,
        forward: shot.ahead().as_vec3(),
        up: (shot.rotation * DVec3::Y).as_vec3(),
        vehicle: shot.inside.or(shot.follows),
        place,
    }
}
