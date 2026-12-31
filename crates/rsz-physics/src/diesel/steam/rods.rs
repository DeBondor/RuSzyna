// SPDX-License-Identifier: MPL-2.0
//! Where the rods of a steam locomotive are, for whoever moves them in a model.

use rsz_steam::{GearSolution, ValvePosition};

use crate::definition::VehicleDefinition;
use crate::state::VehicleState;

/// The rods of one locomotive. They follow from the angle of its cranks and from its reverser alone, so a machine which only shows
/// the vehicle has them too. What is kept here is the last solution of the valve gear, which makes the next one cheap; it is no part
/// of the simulation.
#[derive(Clone, Copy, Debug, Default)]
pub struct SteamRods {
    last: [GearSolution; 2],
}

impl SteamRods {
    /// Those of the right and of the left side now. None for a vehicle without the figures of a steam engine.
    pub fn place(
        &mut self,
        definition: &VehicleDefinition,
        state: &VehicleState,
    ) -> Option<[ValvePosition; 2]> {
        let engine = &definition.steam.as_ref()?.ready.engine;
        let (crank, reverser) = (
            state.traction.crank_angle,
            state.diesel.steam_controls.reverser.clamp(-1.0, 1.0),
        );
        if !(crank.is_finite() && reverser.is_finite()) {
            return None;
        }
        Some(engine.rods_at(&mut self.last, crank, reverser))
    }
}
