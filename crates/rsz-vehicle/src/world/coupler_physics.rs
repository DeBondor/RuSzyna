// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/vehicletable.cpp (update_coupler_physics, trains_closing_in, trains_within)
//! Which trains have their couplers reckoned by the physical model: those of persons and the ones they close in on. The others keep
//! the linear springs, the computer drives them by those.

use std::collections::BTreeSet;

use rsz_core::{End, VehicleId};
use rsz_physics::settings::CouplerModel;
use rsz_vehicle_def::fiz::Couplings;

use super::VehicleWorld;
use super::trains::coupled;

/// A train found this near an end of a watched one is taken into the model \[m\].
const REACH: f32 = 200.0;
/// And let go once none of its vehicles is this near \[m\]: farther than the reach, so that the trains don't switch to and fro.
const RELEASE: f64 = 500.0;

impl VehicleWorld {
    /// The trains at the free ends of these vehicles, near enough.
    fn closing_in(&self, train: &BTreeSet<VehicleId>) -> BTreeSet<VehicleId> {
        let free_ends = train
            .iter()
            .filter_map(|id| self.fleet.vehicle(*id))
            .flat_map(|body| {
                let state = &body.state;
                End::BOTH
                    .into_iter()
                    .filter(|end| !state.couplers[*end].couplings.has(Couplings::COUPLER))
                    .filter_map(|end| {
                        state.neighbours[end]
                            .filter(|found| found.distance <= REACH)
                            .map(|found| found.vehicle)
                    })
            });
        free_ends
            .filter(|other| !train.contains(other))
            .flat_map(|other| coupled(&self.fleet, other))
            .collect()
    }

    fn are_within(&self, train: &[VehicleId], others: &BTreeSet<VehicleId>, distance: f64) -> bool {
        let place = |id: &VehicleId| self.vehicle(*id).map(|vehicle| vehicle.state.frame.position);
        train.iter().filter_map(place).any(|here| {
            others
                .iter()
                .filter_map(place)
                .any(|there| here.distance_squared(there) <= distance * distance)
        })
    }

    /// Marks the vehicles whose couplers the physical model reckons (`update_coupler_physics`).
    pub(super) fn update_coupler_physics(&mut self) {
        if self.fleet.settings().couplers != CouplerModel::Marked {
            return;
        }
        let watched: BTreeSet<_> = self
            .watched
            .iter()
            .flat_map(|id| coupled(&self.fleet, *id))
            .collect();
        let covered: BTreeSet<_> = watched.union(&self.closing_in(&watched)).copied().collect();
        let mut checked = BTreeSet::new();
        for id in self.ids() {
            if covered.contains(&id) {
                self.fleet.set_coupler_physics(id, true);
                continue;
            }
            let marked = self
                .fleet
                .vehicle(id)
                .is_some_and(|body| body.state.body.coupler_physics);
            if !marked || checked.contains(&id) {
                continue;
            }
            // a train taken in before stays in the model until it's far from the watched ones, all of it alike
            let train = coupled(&self.fleet, id);
            checked.extend(train.iter().copied());
            if !self.are_within(&train, &watched, RELEASE) {
                for other in train {
                    self.fleet.set_coupler_physics(other, false);
                }
            }
        }
    }
}
