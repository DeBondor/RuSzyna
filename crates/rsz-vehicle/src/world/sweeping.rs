// SPDX-License-Identifier: MPL-2.0
//! The snow which vehicles going without their forces take off the tracks. In the original, only those with forces clear it.

use rsz_core::VehicleId;
use rsz_track::{Network, Passage, Run, Snowfall, Train};

use super::{Settings, VehicleWorld};

impl Settings {
    /// Whether the trains clear the snow now. Where it holds nobody back it is only looked at, so nothing is kept of a summer.
    pub(super) fn clears(&self, snow: &Snowfall) -> bool {
        self.snow || snow.brought > 0.0
    }
}

impl VehicleWorld {
    /// The ways the axles of a vehicle are about to go along the rails: these go so far at once that they would step over short tracks.
    pub(super) fn ways_of_axles(&self, id: VehicleId, distance: f64, network: &Network) -> Vec<Passage> {
        let mut passages = Vec::new();
        let Some(vehicle) = self.vehicle(id).filter(|vehicle| vehicle.is_rail()) else {
            return passages;
        };
        let crew = vehicle.state.crew.as_ref();
        for axle in vehicle.axles() {
            let mut wish = |_: &Network, crossing| crew.and_then(|crew| crew.way_over(crossing));
            let mut run = Run {
                vehicle: id,
                train: Train::default(),
                primary: false,
                on_rails: true,
                driver: false,
                cab_occupied: false,
                intended: None,
                others: &[],
                wish: &mut wish,
            };
            axle.clone().probe(network, distance, &mut run, &mut passages);
        }
        passages
    }
}

/// Clears the tracks which were gone along.
pub(super) fn sweep(network: &mut Network, passages: &[Passage], snow: &Snowfall) {
    for passage in passages {
        for distance in [passage.from, passage.to] {
            network.clear_snow(passage.track, passage.path, distance, snow);
        }
    }
}
