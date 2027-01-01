// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/train.cpp (DynamicSet), vehicle/dynamic/consist.cpp (FindPowered, FindPantographCarrier, GetFirstDynamic), vehicle/enginestart.cpp (engine), vehicle/ai/consist.cpp (determine_consist_state)
//! The vehicles a cab works on: the one the driver sits in, the one with the motors, the one with the pantographs; and what is to
//! be known of the whole train.

use rsz_core::{End, VehicleId};
use rsz_physics::couplers::state::Coupled;
use rsz_physics::doors::closure_of;
use rsz_physics::types::{BySide, CouplingSet, DoorClosure, Side};
use rsz_physics::{Fleet, Vehicle, VehicleDefinition};
use rsz_vehicle_def::fiz::{CompressorSupply, Couplings, DoorControl, SourceKind, Start};
use serde::{Deserialize, Serialize};

/// The most vehicles a train is walked along, should its couplings go round in a circle.
const LONGEST: usize = 1000;
/// From which power on \[kW\] a vehicle counts as one with motors, for the tachometers and the switches of the engines.
const WITH_ENGINE: f64 = 0.01;

/// The vehicles a cab works on. They can be one and the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Units {
    /// The one the driver is in, whose brakes he works.
    pub occupied: VehicleId,
    /// The one with the motors he controls: in a multiple unit often another one.
    pub controlled: VehicleId,
    /// The next one with motors in multiple.
    pub second: Option<VehicleId>,
    /// The one with the pantographs, or the controlled one without any.
    pub pantographs: VehicleId,
}

/// What a coupler is joined with by all of the couplings.
fn joined(fleet: &Fleet, id: VehicleId, end: End, by: Couplings) -> Option<Coupled> {
    let coupler = &fleet.vehicle(id)?.state.couplers[end];
    let next = coupler.coupled.filter(|_| coupler.couplings.has(by))?;
    fleet.vehicle(next.vehicle).map(|_| next)
}

/// The same with any of the couplings.
fn joined_by_any(fleet: &Fleet, id: VehicleId, end: End, by: Couplings) -> Option<Coupled> {
    let coupler = &fleet.vehicle(id)?.state.couplers[end];
    let next = coupler.coupled.filter(|_| coupler.couplings.any(by))?;
    fleet.vehicle(next.vehicle).map(|_| next)
}

/// The vehicles from an end of one on, as far as the couplings go, each with the end which looks back.
fn beyond(fleet: &Fleet, id: VehicleId, end: End, by: Couplings) -> impl Iterator<Item = Coupled> + '_ {
    let mut next = joined_by_any(fleet, id, end, by);
    let mut left = LONGEST;
    std::iter::from_fn(move || {
        let here = next.filter(|joint| joint.vehicle != id && left > 0)?;
        left -= 1;
        next = joined_by_any(fleet, here.vehicle, here.end.other(), by);
        Some(here)
    })
}

/// A vehicle of a train, and whether it is turned the same way as the one the train was asked of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member {
    /// The vehicle.
    pub vehicle: VehicleId,
    /// It is turned the same way.
    pub same_way: bool,
}

/// The vehicles which hang together by any of the couplings, from beyond an end of one of them through it to its other end.
pub fn train(fleet: &Fleet, id: VehicleId, first: End, by: Couplings) -> Vec<Member> {
    let member = |joint: Coupled, from: End| Member {
        vehicle: joint.vehicle,
        same_way: joint.end != from,
    };
    let mut train: Vec<_> = beyond(fleet, id, first, by)
        .map(|joint| member(joint, first))
        .collect();
    train.reverse();
    train.push(Member {
        vehicle: id,
        same_way: true,
    });
    for joint in beyond(fleet, id, first.other(), by) {
        // a ring of vehicles is met again from its other side
        if train.iter().any(|known| known.vehicle == joint.vehicle) {
            break;
        }
        train.push(member(joint, first.other()));
    }
    train
}

/// The first vehicle over the couplings which is wanted: the vehicle itself, then those before it, then those behind.
fn find(fleet: &Fleet, id: VehicleId, by: Couplings, wanted: impl Fn(&Vehicle) -> bool) -> Option<VehicleId> {
    let others = End::BOTH
        .into_iter()
        .flat_map(|end| beyond(fleet, id, end, by))
        .map(|joint| joint.vehicle);
    std::iter::once(id)
        .chain(others)
        .find(|other| fleet.vehicle(*other).is_some_and(&wanted))
}

/// Whether a vehicle has pantographs.
pub(crate) fn has_pantographs(vehicle: &Vehicle) -> bool {
    let engine = &vehicle.definition().fiz.power.engine;
    engine.kind == SourceKind::CurrentCollector
        && engine.collector().is_some_and(|collector| collector.count > 0)
}

/// Whether the compressor starts by itself. One driven by the engine always does, whatever the definition says: the original writes
/// that into the definition.
pub(crate) fn has_automatic_compressor(definition: &VehicleDefinition) -> bool {
    let compressor = &definition.fiz.air.compressor;
    compressor.supply == CompressorSupply::Engine || compressor.start == Start::Automatic
}

/// Whether a vehicle has an engine the cab can start.
fn has_engine(fleet: &Fleet, id: VehicleId) -> bool {
    fleet
        .vehicle(id)
        .is_some_and(|vehicle| vehicle.definition().power() > WITH_ENGINE)
}

impl Units {
    /// The vehicles the cabs of a vehicle work on. None without the vehicle.
    pub fn of(fleet: &Fleet, occupied: VehicleId) -> Option<Self> {
        let vehicle = fleet.vehicle(occupied)?;
        let by = if vehicle.definition().is_multiple_unit() {
            Couplings::PERMANENT
        } else {
            Couplings::CONTROL
        };
        let powered = |vehicle: &Vehicle| vehicle.definition().power() > 1.0;
        let controlled = find(fleet, occupied, by, powered).unwrap_or(occupied);
        // the coupler which may have the control cable, not the one which has it: the rear one decides alone if it is such
        let next = [End::Rear, End::Front].into_iter().find_map(|end| {
            let allowed = vehicle.definition().fiz.couplers[end].allowed;
            let next = vehicle.state.couplers[end].coupled?;
            allowed.any(Couplings::CONTROL).then_some(next.vehicle)
        });
        let second = next.filter(|next| powered(vehicle) && fleet.vehicle(*next).is_some_and(powered));
        let pantographs = [Couplings::PERMANENT, Couplings::CONTROL]
            .into_iter()
            .find_map(|by| find(fleet, occupied, by, has_pantographs))
            .unwrap_or(controlled);
        Some(Self {
            occupied,
            controlled,
            second,
            pantographs,
        })
    }

    /// The n-th vehicle with an engine under the control of the cab: 1 is the controlled one; then the others on the control cable,
    /// those behind the cab first, the nearest first, then those in front of it.
    pub fn engine(&self, fleet: &Fleet, cab: i32, number: usize) -> Option<VehicleId> {
        let others = number.checked_sub(2);
        let Some(others) = others else {
            return (number == 1).then_some(self.controlled);
        };
        // behind the cab is the rear end of a vehicle driven from its front cab, and the other way round
        let behind = if cab < 0 { End::Front } else { End::Rear };
        [behind, behind.other()]
            .into_iter()
            .flat_map(|end| cable(fleet, self.occupied, end))
            .filter(|id| *id != self.controlled && has_engine(fleet, *id))
            .nth(others)
    }
}

/// The vehicles along the control cable from an end of one on.
pub(crate) fn cable(fleet: &Fleet, id: VehicleId, end: End) -> impl Iterator<Item = VehicleId> + '_ {
    let mut next = joined(fleet, id, end, Couplings::CONTROL);
    let mut left = LONGEST;
    std::iter::from_fn(move || {
        let here = next.filter(|_| left > 0)?;
        left -= 1;
        next = joined(fleet, here.vehicle, here.end.other(), Couplings::CONTROL);
        Some(here.vehicle)
    })
}

/// What the driver has to know of his whole train (the `IsAny...` of the original).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Consist {
    /// Doors or their steps are open, on the sides of the occupied vehicle.
    pub doors_open: BySide<bool>,
    /// Doors are open, whatever their steps do.
    pub doors_only_open: BySide<bool>,
    /// Doors are permitted to open.
    pub door_permits: BySide<bool>,
    /// How the doors stand, for the lamp which tells they are closed.
    pub door_closure: DoorClosure,
    /// The overload relay of a converter tripped.
    pub converter_overloaded: bool,
    /// There is a converter.
    pub has_converter: bool,
    /// One works, or will by itself.
    pub converter_enabled: bool,
    /// There is a compressor.
    pub has_compressor: bool,
    /// One works, or will by itself.
    pub compressor_enabled: bool,
    /// One was switched on.
    pub compressor_switched_on: bool,
    /// The overload relay of motors tripped.
    pub motors_overloaded: bool,
    /// The ground relay of a main circuit dropped out.
    pub ground_relay_open: bool,
    /// The line breaker of a vehicle with motors is open.
    pub line_breaker_open: bool,
    /// The length of the train over the buffers \[m\].
    pub length: f64,
}

impl Consist {
    /// Of the train of a vehicle.
    pub fn of(fleet: &Fleet, id: VehicleId) -> Self {
        let mut facts = Self::default();
        for member in train(fleet, id, End::Front, Couplings::COUPLER) {
            let Some(vehicle) = fleet.vehicle(member.vehicle) else {
                continue;
            };
            facts.add_body(vehicle, member.same_way);
        }
        for member in train(fleet, id, End::Front, Couplings::CONTROL) {
            if let Some(vehicle) = fleet.vehicle(member.vehicle) {
                facts.add_circuits(vehicle);
            }
        }
        facts
    }

    fn add_body(&mut self, vehicle: &Vehicle, same_way: bool) {
        let (definition, state) = (vehicle.definition(), &vehicle.state);
        self.length += definition.length();
        let doors = &definition.fiz.doors;
        for side in Side::BOTH {
            let seen = if same_way { side } else { side.other() };
            let door = &state.doors.sides[side];
            if doors.close_control != DoorControl::Automatic {
                self.doors_open[seen] |= !door.closed;
                self.doors_only_open[seen] |= !door.door_closed;
            }
            if doors.permit_needed {
                self.door_permits[seen] |= door.open_permit;
            }
        }
        self.door_closure = self.door_closure.max(closure_of(definition, state));
    }

    fn add_circuits(&mut self, vehicle: &Vehicle) {
        let (definition, state) = (vehicle.definition(), &vehicle.state);
        let starts = &definition.fiz.control.starts;
        let converter = &state.electrics.converter;
        self.converter_overloaded |= converter.overloaded;
        if starts.converter != Start::Disabled {
            self.has_converter = true;
        }
        self.converter_enabled |=
            (converter.allowed || starts.converter == Start::Automatic) && converter.allowed_locally;
        let compressor = &state.air.supply.compressor;
        if definition.fiz.air.compressor.speed > 0.0 {
            self.has_compressor = true;
            let switched = compressor.allowed && compressor.allowed_locally;
            self.compressor_switched_on |= switched;
            self.compressor_enabled |=
                switched || (has_automatic_compressor(definition) && compressor.allowed_locally);
        }
        self.motors_overloaded |= state.traction.fuse_blown;
        self.ground_relay_open |= !state.traction.main.relays.ground_holds;
        if definition.power() > WITH_ENGINE {
            self.line_breaker_open |= !state.traction.main.line_breaker.closed;
        }
    }
}

/// The end of the vehicle the cab of that number is at: the front one for the engine room.
pub(crate) fn cab_end(cab: i32) -> End {
    if cab < 0 { End::Rear } else { End::Front }
}

#[cfg(test)]
mod tests;
