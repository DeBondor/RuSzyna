// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/roadsimple.cpp
//! A road vehicle going by a light model instead of its forces (`physics.roadsimple`). **Part E.**
//!
//! `rsz_dynamics::road_motion` has the model. What is to be ported here is `roadsimple.cpp`: which way the vehicle goes, what
//! pushes it from outside, the forces and the movement in the step.

pub mod state;

use glam::DVec3;
use rsz_dynamics::road_motion::{Demand, Limits};

use crate::definition::VehicleDefinition;
use crate::unported::unported;
use state::RoadState;

/// A vehicle as it is put down goes by its forces.
pub(crate) fn initial(definition: &VehicleDefinition) -> RoadState {
    let body = &definition.fiz.body;
    RoadState {
        limits: Limits::new(body.empty_mass + body.rotating_mass, body.max_speed),
        ..RoadState::default()
    }
}

unported! {
    steps {
        /// The acceleration of the light model in the step, in the place of all the forces.
        "roadsimple.cpp: roadSimpleForces" fn simple_forces(dt: f64) -> () = ();
        /// The movement of the light model \[m\], in the place of the movement by the forces.
        "roadsimple.cpp: roadSimpleMovement" fn simple_movement(dt: f64, location: DVec3) -> f64 = 0.0;
    }
    commands {
        /// [`crate::VehicleCommand::SetRoadSimple`].
        "roadsimple.cpp: SetRoadSimple" fn set_road_simple(on: bool);
        /// [`crate::VehicleCommand::SetRoadDemand`].
        "roadsimple.cpp: SetRoadDemand" fn set_road_demand(demand: Demand, way: i32);
    }
}
