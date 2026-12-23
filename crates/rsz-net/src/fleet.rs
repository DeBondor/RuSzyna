// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): network/entities.cpp (the multiplayer branch)
//! The vehicles of the session and what is coupled to what: enough to say whose a train is and how long it is.

use crate::bounded::Line;
use crate::message::CouplingChange;
use rsz_core::{ByEnd, End, VehicleId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// What an end of a vehicle is coupled to, and with what: the flags are of the simulation (coupler, hoses, cables).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coupling {
    pub other: VehicleId,
    pub other_end: End,
    pub flags: u32,
}

/// A vehicle, as much of it as the session needs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FleetVehicle {
    pub id: VehicleId,
    /// For the player to choose by.
    pub name: Line<64>,
    /// Between the couplers, m.
    pub length: f32,
    /// Somebody can drive from it.
    pub cab: bool,
    pub ends: ByEnd<Option<Coupling>>,
}

impl FleetVehicle {
    pub(crate) fn is_sound(&self) -> bool {
        (0.0..=1000.0).contains(&self.length)
    }
}

/// The vehicles, and the trains they make.
#[derive(Clone, Debug, Default)]
pub struct Fleet {
    vehicles: BTreeMap<VehicleId, FleetVehicle>,
    /// The reference vehicle of the train of each vehicle.
    trains: HashMap<VehicleId, VehicleId>,
    /// By the reference vehicle: the vehicles from one end of the train to the other, and its length.
    rows: HashMap<VehicleId, (Vec<VehicleId>, f64)>,
}

/// More vehicles than any scenery has.
pub const MAX_VEHICLES: usize = 20_000;

impl Fleet {
    /// Takes these vehicles for all there are. Couplings which aren't the same from both sides are dropped, and so are the
    /// vehicles over `MAX_VEHICLES`.
    pub fn replace(&mut self, vehicles: impl IntoIterator<Item = FleetVehicle>) {
        self.vehicles.clear();
        self.extend(vehicles);
    }

    /// Adds vehicles, or replaces those which are known.
    pub fn extend(&mut self, vehicles: impl IntoIterator<Item = FleetVehicle>) {
        for vehicle in vehicles {
            if self.vehicles.len() < MAX_VEHICLES || self.vehicles.contains_key(&vehicle.id) {
                self.vehicles.insert(vehicle.id, vehicle);
            }
        }
        self.settle();
    }

    /// Takes a vehicle away; what was coupled to it is free. False if it wasn't there.
    pub fn remove(&mut self, vehicle: VehicleId) -> bool {
        let removed = self.vehicles.remove(&vehicle).is_some();
        if removed {
            self.settle();
        }
        removed
    }

    /// Carries out what happened to a coupler. Returns false, and changes nothing, if it can't be: a vehicle which isn't there,
    /// one coupled to itself, or an end which has something else on it.
    pub fn couple(&mut self, change: &CouplingChange) -> bool {
        match *change {
            CouplingChange::Joined { vehicle, end, with } => {
                let back = Coupling {
                    other: vehicle,
                    other_end: end,
                    flags: with.flags,
                };
                let is_free = |at: VehicleId, end: End, wanted: Coupling| {
                    self.vehicles.get(&at).is_some_and(|known| {
                        known.ends[end]
                            .is_none_or(|on| (on.other, on.other_end) == (wanted.other, wanted.other_end))
                    })
                };
                if vehicle == with.other
                    || with.flags == 0
                    || !is_free(vehicle, end, with)
                    || !is_free(with.other, with.other_end, back)
                {
                    return false;
                }
                self.set(vehicle, end, Some(with));
                self.set(with.other, with.other_end, Some(back));
            }
            CouplingChange::Parted { vehicle, end, .. } => {
                let Some(on) = self.vehicles.get(&vehicle).and_then(|known| known.ends[end]) else {
                    return false;
                };
                self.set(vehicle, end, None);
                self.set(on.other, on.other_end, None);
            }
        }
        self.settle();
        true
    }

    fn set(&mut self, vehicle: VehicleId, end: End, coupling: Option<Coupling>) {
        if let Some(known) = self.vehicles.get_mut(&vehicle) {
            known.ends[end] = coupling;
        }
    }

    /// Drops the couplings which don't fit and finds the trains anew.
    fn settle(&mut self) {
        let wrong: Vec<(VehicleId, End)> = self
            .vehicles
            .values()
            .flat_map(|one| End::BOTH.map(|end| (one, end)))
            .filter(|(one, end)| {
                one.ends[*end].is_some_and(|on| {
                    let back = self
                        .vehicles
                        .get(&on.other)
                        .and_then(|other| other.ends[on.other_end]);
                    on.other == one.id
                        || on.flags == 0
                        || back.is_none_or(|back| (back.other, back.other_end) != (one.id, *end))
                })
            })
            .map(|(one, end)| (one.id, end))
            .collect();
        for (vehicle, end) in wrong {
            self.set(vehicle, end, None);
        }
        self.trains.clear();
        self.rows.clear();
        // from the lowest number up, so the first one found of a train is its reference vehicle
        for id in self.vehicles.keys() {
            if self.trains.contains_key(id) {
                continue;
            }
            let row = self.row(*id);
            let length = row
                .iter()
                .filter_map(|one| self.vehicles.get(one))
                .map(|one| f64::from(one.length))
                .sum();
            for one in &row {
                self.trains.insert(*one, *id);
            }
            self.rows.insert(*id, (row, length));
        }
    }

    /// The vehicles of a train in their order, beginning at the end which is before the front of `vehicle`.
    fn row(&self, vehicle: VehicleId) -> Vec<VehicleId> {
        let mut seen = HashSet::from([vehicle]);
        let mut walk = |mut end: End| {
            let mut found = Vec::new();
            let mut at = vehicle;
            while let Some(on) = self.vehicles.get(&at).and_then(|one| one.ends[end]) {
                // a ring of vehicles ends where it began
                if !seen.insert(on.other) {
                    break;
                }
                found.push(on.other);
                at = on.other;
                end = on.other_end.other();
            }
            found
        };
        let mut row = walk(End::Front);
        row.reverse();
        row.push(vehicle);
        row.extend(walk(End::Rear));
        row
    }

    /// A vehicle by its number.
    pub fn get(&self, vehicle: VehicleId) -> Option<&FleetVehicle> {
        self.vehicles.get(&vehicle)
    }

    /// All the vehicles by their numbers.
    pub fn iter(&self) -> impl Iterator<Item = &FleetVehicle> {
        self.vehicles.values()
    }

    /// The reference vehicle of the train a vehicle is in: the one with the lowest number.
    pub fn train_of(&self, vehicle: VehicleId) -> Option<VehicleId> {
        self.trains.get(&vehicle).copied()
    }

    /// The vehicles of the train a vehicle is in, from one end to the other.
    pub fn members(&self, vehicle: VehicleId) -> &[VehicleId] {
        self.train_of(vehicle)
            .and_then(|train| self.rows.get(&train))
            .map_or(&[], |(row, _)| row)
    }

    /// The length of the train a vehicle is in, m.
    pub fn length(&self, vehicle: VehicleId) -> f64 {
        self.train_of(vehicle)
            .and_then(|train| self.rows.get(&train))
            .map_or(0.0, |(_, length)| *length)
    }

    /// Whether both are in one train.
    pub fn are_together(&self, one: VehicleId, other: VehicleId) -> bool {
        self.train_of(one)
            .is_some_and(|train| self.train_of(other) == Some(train))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use proptest::prelude::*;

    pub(crate) fn vehicle(id: u32) -> FleetVehicle {
        FleetVehicle {
            id: VehicleId(id),
            name: Line::tidy(&format!("vehicle {id}")),
            length: 20.0,
            cab: true,
            ends: ByEnd::default(),
        }
    }

    pub(crate) fn joined(one: u32, end: End, other: u32, other_end: End) -> CouplingChange {
        let with = Coupling {
            other: VehicleId(other),
            other_end,
            flags: 3,
        };
        CouplingChange::Joined {
            vehicle: VehicleId(one),
            end,
            with,
        }
    }

    fn ids(row: &[VehicleId]) -> Vec<u32> {
        row.iter().map(|one| one.0).collect()
    }

    #[test]
    fn trains_follow_from_the_couplings() {
        let mut fleet = Fleet::default();
        fleet.replace([5, 2, 9, 7].map(vehicle));
        assert!(fleet.couple(&joined(5, End::Rear, 2, End::Rear)));
        assert!(fleet.couple(&joined(9, End::Front, 2, End::Front)));
        assert_eq!(fleet.train_of(VehicleId(9)), Some(VehicleId(2)));
        assert_eq!(ids(fleet.members(VehicleId(5))), [9, 2, 5]);
        assert_eq!(fleet.length(VehicleId(5)), 60.0);
        assert!(!fleet.are_together(VehicleId(7), VehicleId(9)));
        // taken, itself, not there, with nothing
        assert!(!fleet.couple(&joined(7, End::Front, 2, End::Rear)));
        assert!(!fleet.couple(&joined(7, End::Front, 7, End::Rear)));
        assert!(!fleet.couple(&joined(7, End::Front, 100, End::Rear)));
        // one hose more is no other train
        assert!(fleet.couple(&joined(2, End::Rear, 5, End::Rear)));

        assert!(fleet.couple(&CouplingChange::Parted {
            vehicle: VehicleId(2),
            end: End::Rear,
            broken: false
        }));
        assert!(!fleet.couple(&CouplingChange::Parted {
            vehicle: VehicleId(5),
            end: End::Rear,
            broken: false
        }));
        assert_eq!(fleet.train_of(VehicleId(5)), Some(VehicleId(5)));
        assert_eq!(ids(fleet.members(VehicleId(2))).len(), 2);
        assert!(fleet.remove(VehicleId(2)));
        assert_eq!(ids(fleet.members(VehicleId(9))), [9]);
        assert!(fleet.get(VehicleId(9)).unwrap().ends[End::Front].is_none());
    }

    #[test]
    fn a_coupling_told_from_one_side_only_is_dropped() {
        let mut lonely = vehicle(1);
        lonely.ends[End::Front] = Some(Coupling {
            other: VehicleId(2),
            other_end: End::Rear,
            flags: 1,
        });
        let mut fleet = Fleet::default();
        fleet.replace([lonely, vehicle(2)]);
        assert!(!fleet.are_together(VehicleId(1), VehicleId(2)));
        assert!(fleet.get(VehicleId(1)).unwrap().ends[End::Front].is_none());
    }

    proptest! {
        #[test]
        fn every_vehicle_is_in_one_train_whatever_happens(changes in proptest::collection::vec((0_u32..8, any::<bool>(), 0_u32..8, any::<bool>(), 0_u32..3), 0..60)) {
            let end = |front| if front { End::Front } else { End::Rear };
            let mut fleet = Fleet::default();
            fleet.replace((0..8).map(vehicle));
            for (one, front, other, other_front, what) in changes {
                if what == 0 {
                    fleet.couple(&CouplingChange::Parted { vehicle: VehicleId(one), end: end(front), broken: true });
                } else {
                    fleet.couple(&joined(one, end(front), other, end(other_front)));
                }
                let count: usize = fleet.rows.values().map(|(row, _)| row.len()).sum();
                prop_assert_eq!(count, 8);
                for id in 0..8 {
                    prop_assert!(fleet.members(VehicleId(id)).contains(&VehicleId(id)));
                }
            }
        }
    }
}
