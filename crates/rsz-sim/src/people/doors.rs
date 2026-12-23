// SPDX-License-Identifier: MPL-2.0
//! The doors people walk through: those of the passengers move by the physics of the vehicle, those with a handle by hand.

use std::collections::BTreeMap;

use rsz_core::VehicleId;
use rsz_physics::types::Side as PhysicalSide;
use rsz_vehicle::world::VehicleWorld;
use rsz_walk::WalkWorld;
use rsz_walk::vehicle::{OpeningKind, Side};
use serde::{Deserialize, Serialize};

/// How long a door by hand takes to open or to close \[s\].
const DOOR_TIME: f64 = 1.2;

/// A door opened by hand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HandDoor {
    /// It is to be open.
    pub open: bool,
    /// How far it is, 0 to 1.
    pub openness: f64,
}

/// The doors by hand which aren't shut.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Doors(BTreeMap<(VehicleId, u16), HandDoor>);

/// The side as the physics calls it.
pub fn physical(side: Side) -> PhysicalSide {
    match side {
        Side::Left => PhysicalSide::Left,
        Side::Right => PhysicalSide::Right,
    }
}

impl Doors {
    /// Opens or closes a door by hand.
    pub fn set(&mut self, vehicle: VehicleId, opening: u16, open: bool) {
        self.0.entry((vehicle, opening)).or_default().open = open;
    }

    /// How far a door by hand is open, 0 to 1.
    pub fn openness(&self, vehicle: VehicleId, opening: u16) -> f64 {
        self.0.get(&(vehicle, opening)).map_or(0.0, |door| door.openness)
    }

    /// Whether a door by hand is to be open.
    pub fn is_open(&self, vehicle: VehicleId, opening: u16) -> bool {
        self.0.get(&(vehicle, opening)).is_some_and(|door| door.open)
    }

    /// The doors by hand which aren't shut, by their vehicles and their places among the openings.
    pub fn iter(&self) -> impl Iterator<Item = (VehicleId, u16, HandDoor)> + '_ {
        self.0
            .iter()
            .map(|((vehicle, opening), door)| (*vehicle, *opening, *door))
    }

    /// Moves them on, and all doors of the vehicles people can walk into to where they are.
    pub(crate) fn step(&mut self, world: &mut WalkWorld, vehicles: &VehicleWorld, dt: f64) {
        let mut shut = Vec::new();
        for (key, door) in &mut self.0 {
            let way = if door.open { 1.0 } else { -1.0 };
            door.openness = (door.openness + way * dt / DOOR_TIME).clamp(0.0, 1.0);
            if door.openness == 0.0 && !door.open || vehicles.vehicle(key.0).is_none() {
                shut.push(*key);
            }
        }
        let ids: Vec<VehicleId> = world.vehicles().map(|(id, _)| id).collect();
        for id in ids {
            for side in [Side::Left, Side::Right] {
                world.set_side_doors(id, side, vehicles.doors(id, physical(side)).openness);
            }
            let by_hand: Vec<usize> = world
                .vehicle(id)
                .into_iter()
                .flat_map(|vehicle| vehicle.walk().openings.iter().enumerate())
                .filter(|(_, opening)| opening.kind == OpeningKind::Manual)
                .map(|(number, _)| number)
                .collect();
            for number in by_hand {
                let door = u16::try_from(number)
                    .ok()
                    .and_then(|number| self.0.get(&(id, number)));
                world.set_door(id, number, door.map_or(0.0, |door| door.openness));
            }
        }
        for key in shut {
            self.0.remove(&key);
        }
    }
}
