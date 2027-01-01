// SPDX-License-Identifier: MPL-2.0
//! Where the rods of a steam locomotive are, for whoever moves them in a model.

pub use rsz_steam::RodPlaces;

use crate::definition::VehicleDefinition;

/// Where the rods outside of the right and of the left side are with the right crank at an angle \[rad\]
/// (`state.traction.crank_angle`). They follow from nothing else, so a machine which only shows the vehicle has them too. None for a
/// vehicle without the figures of a steam engine.
pub fn rod_places(definition: &VehicleDefinition, crank: f64) -> Option<[RodPlaces; 2]> {
    let engine = &definition.steam.as_ref()?.ready.engine;
    crank.is_finite().then(|| engine.rods_at(crank))
}
