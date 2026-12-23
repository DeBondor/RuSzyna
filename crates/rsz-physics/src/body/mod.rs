// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/body.cpp
//! The vehicle as a body on its wheels.
//!
//! - [`mass`]: the masses and the coefficients of the resistance, once a frame,
//! - [`resistance`]: what holds a rolling vehicle back: the bearings, the air, the wind, the snow,
//! - [`braking`]: the force of the shoes at the wheels,
//! - [`adhesion`]: what the rails take of the forces, and the slip,
//! - [`sleep`]: a vehicle at rest is not stepped,
//! - [`sand`], [`damage`], [`kinematic`], [`pulse`].
//!
//! The order all of this is called in is in [`crate::step`].

pub mod adhesion;
pub mod braking;
pub mod damage;
pub mod kinematic;
pub mod mass;
pub mod pulse;
pub mod resistance;
pub mod sand;
pub mod sleep;
pub mod state;

use rsz_dynamics::adhesion::WheelsetAdhesion;
use rsz_dynamics::derailment::Outcome;

use crate::definition::VehicleDefinition;
use crate::input::{Catenary, TrackShape, TrackSurface};
use crate::settings::{CollisionModel, Settings};
use crate::state::VehicleState;
use crate::types::Damage;
use crate::vehicle::Placement;
use state::BodyState;

/// The body of a vehicle as it is put down (`Vehicle::Vehicle`).
pub(crate) fn initial(
    definition: &VehicleDefinition,
    placement: &Placement,
    _settings: &Settings,
) -> BodyState {
    let mut body = BodyState {
        velocity: placement.velocity,
        location: placement.position,
        // the original takes the number of the scenery for this one, which is in km/h
        speed: placement.velocity.abs() * 3.6,
        shape: TrackShape::default(),
        // until its first full step a road vehicle too has a track under it: the original sets this before it reads the file
        track: TrackSurface {
            width: f64::from(1.435_f32),
            ..TrackSurface::default()
        },
        catenary: Catenary::default(),
        ..BodyState::default()
    };
    body.sand.amount = definition.fiz.body.sand_capacity;
    body.wheels.wheelsets = WheelsetAdhesion::default();
    body
}

/// Whether a vehicle derailed the way of the original slides on instead of stopping at once: a rail vehicle with
/// [`CollisionModel::Physical`] (`legacy_derailed_slides`).
///
/// It keeps the deceleration of the original, that of its own weight, as a friction, and the forces of the vehicles coupled
/// to it act on it as on any other. The original stops it whatever pushes it, and the train behind it stopped at once
/// against it, in a hit no train had.
pub fn legacy_derailed_slides(
    definition: &VehicleDefinition,
    state: &VehicleState,
    settings: &Settings,
) -> bool {
    settings.collisions == CollisionModel::Physical
        && definition.is_rail()
        && state.body.damage.has(Damage::DERAILED)
        && state.derailment.outcome == Outcome::None
}
