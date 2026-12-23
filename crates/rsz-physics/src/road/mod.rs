// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/roadsimple.cpp
//! A road vehicle going by a light model instead of its forces (`physics.roadsimple`). **Part E.**
//!
//! `rsz_dynamics::road_motion` has the model. [`motion`] has what the vehicle does with it: which way it goes, what pushes it
//! from outside, the forces and the movement in the step.

pub mod motion;
pub mod state;

use rsz_dynamics::road_motion::Limits;

use crate::definition::VehicleDefinition;
use crate::unported::unported;
use state::RoadState;

pub use motion::{set_road_demand, set_road_simple, simple_forces, simple_movement};

/// A vehicle as it is put down goes by its forces.
pub(crate) fn initial(definition: &VehicleDefinition) -> RoadState {
    let body = &definition.fiz.body;
    RoadState {
        limits: Limits::new(body.empty_mass + body.rotating_mass, body.max_speed),
        ..RoadState::default()
    }
}

unported! {
    steps {}
    commands {}
}
