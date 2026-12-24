// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/vehicletable.cpp (make_groups)
//! Which vehicles act on each other: those which are coupled or see each other, and the ones those are joined with in turn.
//! Such a group is stepped by one thread, and no group ever looks at another one.

use rsz_core::{End, VehicleId};
use smallvec::SmallVec;

use crate::vehicle::Vehicle;

/// The place of a vehicle in the fleet; empty once it was removed.
pub(super) type Slot = Option<Box<Vehicle>>;

/// The groups, each by the places of its vehicles.
#[derive(Clone, Debug, Default)]
pub(super) struct Groups {
    /// The group of each place, `usize::MAX` for an empty one.
    of: Vec<usize>,
    /// The places of all vehicles, one group after another, those of a group in order.
    places: Vec<usize>,
    /// Where each group ends among them.
    ends: Vec<usize>,
}

/// As many vehicles as most groups have: lists of so many need no memory of their own.
pub(super) const FEW: usize = 16;

/// The vehicles of a group.
pub(super) type Members<'v> = SmallVec<[&'v mut Vehicle; FEW]>;

const NO_GROUP: usize = usize::MAX;

/// Everybody a vehicle is joined with or sees.
fn joined(vehicle: &Vehicle) -> impl Iterator<Item = VehicleId> + '_ {
    End::BOTH.into_iter().flat_map(|end| {
        let coupled = vehicle.state.couplers[end].coupled.map(|coupled| coupled.vehicle);
        let neighbour = vehicle.state.neighbours[end].map(|neighbour| neighbour.vehicle);
        [coupled, neighbour].into_iter().flatten()
    })
}

fn root(parents: &mut [usize], mut place: usize) -> usize {
    while parents[place] != place {
        parents[place] = parents[parents[place]];
        place = parents[place];
    }
    place
}

impl Groups {
    /// The groups of a fleet as it is coupled now. The first one has the vehicle with the lowest id, and so on.
    pub fn of(vehicles: &[Slot]) -> Self {
        let mut parents: Vec<usize> = (0..vehicles.len()).collect();
        for (place, vehicle) in vehicles.iter().enumerate() {
            let Some(vehicle) = vehicle else { continue };
            for other in joined(vehicle) {
                // one which was removed joins nobody
                if vehicles.get(other.index()).is_some_and(Option::is_some) {
                    let (one, two) = (root(&mut parents, place), root(&mut parents, other.index()));
                    parents[one.max(two)] = one.min(two);
                }
            }
        }
        let mut of = vec![NO_GROUP; vehicles.len()];
        let mut sizes = Vec::new();
        for (place, vehicle) in vehicles.iter().enumerate() {
            if vehicle.is_none() {
                continue;
            }
            // the root is the lowest place of its group, so it was given its number before any other
            let root = root(&mut parents, place);
            if of[root] == NO_GROUP {
                of[root] = sizes.len();
                sizes.push(0);
            }
            of[place] = of[root];
            sizes[of[place]] += 1;
        }
        // each group begins where the one before it ends, and grows to its own end
        let mut sum = 0;
        let mut ends: Vec<usize> = sizes
            .iter()
            .map(|size| {
                let start = sum;
                sum += size;
                start
            })
            .collect();
        let mut places = vec![0; sum];
        for (place, group) in of.iter().enumerate() {
            if let Some(end) = ends.get_mut(*group) {
                places[*end] = place;
                *end += 1;
            }
        }
        Self { of, places, ends }
    }

    /// The places of the group of a vehicle, in order.
    pub fn members(&self, place: usize) -> Option<&[usize]> {
        let group = *self.of.get(place)?;
        let end = *self.ends.get(group)?;
        let start = group.checked_sub(1).map_or(0, |before| self.ends[before]);
        self.places.get(start..end)
    }

    /// The vehicles of each group, by the order of their ids.
    pub fn split<'v>(&self, vehicles: &'v mut [Slot]) -> Vec<Members<'v>> {
        let starts = std::iter::once(0).chain(self.ends.iter().copied());
        let mut parts: Vec<Members<'_>> = starts
            .zip(&self.ends)
            .map(|(start, end)| Members::with_capacity(end - start))
            .collect();
        for (slot, group) in vehicles.iter_mut().zip(&self.of) {
            if let (Some(vehicle), Some(part)) = (slot, parts.get_mut(*group)) {
                part.push(vehicle);
            }
        }
        parts
    }
}

/// The places of the vehicles which can be reached from some of them, in order.
pub(super) fn reach(vehicles: &[Slot], from: &[VehicleId]) -> Vec<usize> {
    let mut found: Vec<usize> = Vec::new();
    let mut open: Vec<VehicleId> = from.to_vec();
    while let Some(id) = open.pop() {
        let Some(vehicle) = vehicles.get(id.index()).and_then(Option::as_ref) else {
            continue;
        };
        if let Err(at) = found.binary_search(&id.index()) {
            found.insert(at, id.index());
            open.extend(joined(vehicle));
        }
    }
    found
}

/// The vehicles at some places, which are given in order.
pub(super) fn pick<'v>(vehicles: &'v mut [Slot], places: &[usize]) -> Members<'v> {
    let mut picked = Members::with_capacity(places.len());
    let mut rest = vehicles;
    let mut start = 0;
    for place in places {
        let Some(tail) = place
            .checked_sub(start)
            .and_then(|skipped| std::mem::take(&mut rest).get_mut(skipped..))
        else {
            break;
        };
        let Some((slot, tail)) = tail.split_first_mut() else {
            break;
        };
        rest = tail;
        start = place + 1;
        if let Some(vehicle) = slot {
            picked.push(&mut **vehicle);
        }
    }
    picked
}
