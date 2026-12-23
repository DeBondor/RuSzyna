// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/consist.cpp (Next, Prev, is_connected, FirstFind, DirectionSet, FindPowered, FindPantographCarrier), vehicle/dynamic/vehicletable.cpp (coupled_train), vehicle/ai/consist.cpp (CheckVehicles)
//! Which vehicles hang together, and how they stand in their train.

use rsz_core::{End, VehicleId};
use rsz_physics::Fleet;
use rsz_vehicle_def::fiz::Couplings;

use super::VehicleWorld;
use super::vehicle::WorldVehicle;

/// The most vehicles a train is searched for, should its couplings go round in a circle.
const LONGEST: usize = 10_000;

/// A vehicle joined to an end of another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Joint {
    /// The vehicle.
    pub vehicle: VehicleId,
    /// The end of it which is joined.
    pub end: End,
}

/// What an end is joined with by any of the couplings.
pub(super) fn joined(fleet: &Fleet, id: VehicleId, end: End, by: Couplings) -> Option<Joint> {
    let coupler = &fleet.vehicle(id)?.state.couplers[end];
    let other = coupler.coupled.filter(|_| coupler.couplings.0 & by.0 != 0)?;
    fleet.vehicle(other.vehicle)?;
    Some(Joint {
        vehicle: other.vehicle,
        end: other.end,
    })
}

/// The vehicles from an end of one on, as far as the couplings go, each with the end which looks back.
pub(super) fn beyond(
    fleet: &Fleet,
    id: VehicleId,
    end: End,
    by: Couplings,
) -> impl Iterator<Item = Joint> + '_ {
    let mut next = joined(fleet, id, end, by);
    let mut left = LONGEST;
    std::iter::from_fn(move || {
        let here = next.filter(|joint| joint.vehicle != id && left > 0)?;
        left -= 1;
        next = joined(fleet, here.vehicle, here.end.other(), by);
        Some(here)
    })
}

/// The vehicle and those coupled with it: itself, then on from its front, then on from its rear.
pub(super) fn coupled(fleet: &Fleet, id: VehicleId) -> Vec<VehicleId> {
    let mut train = vec![id];
    let front = beyond(fleet, id, End::Front, Couplings::COUPLER).map(|joint| joint.vehicle);
    train.extend(front);
    for joint in beyond(fleet, id, End::Rear, Couplings::COUPLER) {
        // a ring of vehicles is met again from its other side
        if train.contains(&joint.vehicle) {
            break;
        }
        train.push(joint.vehicle);
    }
    train
}

impl VehicleWorld {
    /// What hangs at an end of a vehicle by any of the couplings.
    pub fn joined(&self, id: VehicleId, end: End, by: Couplings) -> Option<Joint> {
        joined(&self.fleet, id, end, by)
    }

    /// The next vehicle towards the rear of the train, by any of the couplings (`Next`).
    pub fn next(&self, id: VehicleId, by: Couplings) -> Option<VehicleId> {
        let rearward = self.vehicle(id)?.rearward();
        self.joined(id, rearward, by).map(|joint| joint.vehicle)
    }

    /// The next vehicle towards the head of the train, by any of the couplings (`Prev`).
    pub fn previous(&self, id: VehicleId, by: Couplings) -> Option<VehicleId> {
        let headward = self.vehicle(id)?.rearward().other();
        self.joined(id, headward, by).map(|joint| joint.vehicle)
    }

    /// The vehicles of a train, from beyond an end of one of them through it to its other end; each with whether it is turned the
    /// same way as that one. So `End::Front` gives them in the order they go with that vehicle going forwards.
    pub fn train(&self, id: VehicleId, first: End, by: Couplings) -> Vec<(VehicleId, bool)> {
        if self.vehicle(id).is_none() {
            return Vec::new();
        }
        let same_way = |joint: &Joint, from: End| joint.end != from;
        let mut train: Vec<_> = beyond(&self.fleet, id, first, by)
            .map(|joint| (joint.vehicle, same_way(&joint, first)))
            .collect();
        train.reverse();
        train.push((id, true));
        for joint in beyond(&self.fleet, id, first.other(), by) {
            if train.iter().any(|(other, _)| *other == joint.vehicle) {
                break;
            }
            train.push((joint.vehicle, same_way(&joint, first.other())));
        }
        train
    }

    /// Whether two vehicles hang together by an unbroken row of couplings, each with any of these (`is_connected`).
    pub fn are_connected(&self, one: VehicleId, other: VehicleId, by: Couplings) -> bool {
        one == other
            || End::BOTH
                .iter()
                .any(|end| beyond(&self.fleet, one, *end, by).any(|joint| joint.vehicle == other))
    }

    /// The first vehicle of a train, over the couplings, which is wanted: the vehicle itself, then those towards the head, then
    /// those towards the rear.
    pub fn find_in_train(
        &self,
        id: VehicleId,
        by: Couplings,
        wanted: impl Fn(&rsz_physics::Vehicle) -> bool,
    ) -> Option<VehicleId> {
        let headward = self.vehicle(id)?.rearward().other();
        let others = [headward, headward.other()]
            .into_iter()
            .flat_map(|end| beyond(&self.fleet, id, end, by))
            .map(|joint| joint.vehicle);
        std::iter::once(id)
            .chain(others)
            .find(|other| self.fleet.vehicle(*other).is_some_and(&wanted))
    }

    /// The vehicle whose motors the cab of this one controls: of a multiple unit within the unit, else over the control cables.
    /// Itself if there is no other (`FindPowered`).
    pub fn find_powered(&self, id: VehicleId) -> VehicleId {
        let unit = self
            .fleet
            .vehicle(id)
            .is_some_and(|vehicle| vehicle.definition().is_multiple_unit());
        let by = if unit {
            Couplings::PERMANENT
        } else {
            Couplings::CONTROL
        };
        self.find_in_train(id, by, |vehicle| vehicle.definition().power() > 1.0)
            .unwrap_or(id)
    }

    /// The vehicle with the pantographs this one goes by: within the unit first, then over the control cables
    /// (`FindPantographCarrier`).
    pub fn find_pantographs(&self, id: VehicleId) -> Option<VehicleId> {
        [Couplings::PERMANENT, Couplings::CONTROL]
            .into_iter()
            .find_map(|by| {
                self.find_in_train(id, by, |vehicle| {
                    let engine = &vehicle.definition().fiz.power.engine;
                    engine.collector().is_some_and(|collector| collector.count > 0)
                })
            })
    }

    /// Turns a vehicle in its train: `along` with its front to the head (`DirectionSet`).
    pub fn set_along(&mut self, id: VehicleId, along: bool) {
        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        if vehicle.state.along != along {
            vehicle.state.along = along;
            // the platforms of a stop are counted by the way of the train
            let platforms = &mut vehicle.state.exchange.platforms;
            std::mem::swap(&mut platforms.left, &mut platforms.right);
        }
    }

    /// The driver of a vehicle takes its whole train: every vehicle of it learns which way it stands in it, and who leads it.
    /// `head` is the end of the vehicle which looks to the head of the train. Returns the train from its head on.
    pub fn take_train(&mut self, driver: VehicleId, head: End) -> Vec<VehicleId> {
        let train = self.train(driver, head, Couplings::COUPLER);
        for (id, same_way) in &train {
            self.set_along(*id, *same_way == (head == End::Front));
            if let Some(vehicle) = self.vehicle_mut(*id) {
                vehicle.state.owner = Some(driver);
            }
        }
        train.into_iter().map(|(id, _)| id).collect()
    }

    /// The driver of a vehicle leaves its train to itself.
    pub fn leave_train(&mut self, driver: VehicleId) {
        for vehicle in self.vehicles.iter_mut().flatten() {
            if vehicle.state.owner == Some(driver) {
                vehicle.state.owner = None;
            }
        }
    }

    /// Whether a vehicle is turned the same way in its train as the one of its driver. A vehicle nobody drives counts as turned the
    /// same way.
    pub fn follows_driver(&self, id: VehicleId) -> bool {
        let Some(vehicle) = self.vehicle(id) else {
            return true;
        };
        vehicle
            .state
            .owner
            .and_then(|owner| self.vehicle(owner))
            .is_none_or(|owner: &WorldVehicle| owner.state.along == vehicle.state.along)
    }
}
