// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/couplers.cpp
//! The couplers and the buffers between two vehicles.
//!
//! - [`coupling`]: joining and parting, by hand and by itself,
//! - [`damage`]: a coupler which breaks and is repaired,
//! - [`force`]: the force between two vehicles, by the linear model of the original or the physical one of `rsz_dynamics`.
//!
//! What a hit does to the vehicles is in [`crate::collisions`].

pub mod coupling;
pub mod damage;
pub mod force;
pub mod state;

use rsz_core::End;
use rsz_dynamics::coupler::CouplerType;
use rsz_vehicle_def::fiz::Coupler;

use crate::definition::VehicleDefinition;
use crate::definition::couplers::coupler_type;
use crate::fleet::Turn;
use crate::settings::CouplerModel;
use crate::state::VehicleState;
use crate::types::facing_sign;
use state::CouplerState;

/// Ends nearer than this touch \[m\] (`dEpsilon`).
pub(crate) const TOUCHING: f64 = 0.01;

/// The coupler of an end as the definition has it.
pub(crate) fn fitted(definition: &VehicleDefinition, end: End) -> &Coupler {
    &definition.fiz.couplers[end]
}

/// The kind of the coupler of an end, that of the adapter with one on it (`TCoupling::type()`).
pub fn kind(definition: &VehicleDefinition, coupler: &CouplerState, end: End) -> CouplerType {
    match coupler.adapter {
        Some(adapter) => adapter.kind,
        None => coupler_type(fitted(definition, end).kind),
    }
}

/// How much faster this vehicle goes than another one, along the axis of this one \[m/s\]
/// (`CouplerVelocityDifference`). The speed of a vehicle runs along its own axis, so that of the other one is turned round
/// when the two face each other.
pub fn velocity_difference(state: &VehicleState, end: End, other: &VehicleState, other_end: End) -> f64 {
    state.body.velocity - other.body.velocity * facing_sign(end, other_end)
}

/// How fast the end closes in on another vehicle \[km/h\], under 0 if they part (`CollisionVelocity`).
pub fn collision_speed(state: &VehicleState, end: End, other: &VehicleState, other_end: End) -> f64 {
    let difference = velocity_difference(state, end, other, other_end);
    // the front end closes in when this vehicle goes forward faster, the rear end when it is slower
    end.sign() * difference * 3.6
}

/// Whether the physical model reckons the coupling at an end (`coupler_physics_at`). Either vehicle covered by it takes the
/// pair in, so both of them reckon it the same way.
pub fn physical_at(turn: &Turn<'_, '_>, end: End) -> bool {
    match turn.settings().couplers {
        CouplerModel::Linear => false,
        CouplerModel::All => true,
        CouplerModel::Marked => {
            turn.state().body.coupler_physics
                || turn
                    .neighbour(end)
                    .is_some_and(|other| other.state.body.coupler_physics)
        }
    }
}

/// How much the gap at an end opens when this vehicle and the one there move by so much, each along its own axis
/// (`coupler_gap_change`). With speeds for movements, how fast.
pub fn gap_change(state: &VehicleState, end: End, own: f64, other: f64) -> f64 {
    let Some(neighbour) = &state.neighbours[end] else {
        return 0.0;
    };
    if neighbour.off_track {
        return neighbour.own_share * own + neighbour.other_share * other;
    }
    // the gap opens when the front end falls behind the vehicle ahead, or the rear end runs ahead of the one behind
    let other = other * facing_sign(end, neighbour.end);
    if end == End::Front {
        other - own
    } else {
        own - other
    }
}
