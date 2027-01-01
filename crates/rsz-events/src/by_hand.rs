// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Event.cpp
//! What events do, for who does it without an event of the scenery: the scripts.

use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_core::{InstanceId, MemCellId, VehicleId};
use rsz_scenery::{Animation, Name};

use crate::cell::Contents;
use crate::events::Events;
use crate::ids::PartId;
use crate::program::Program;
use crate::world::{Effect, World};

impl Events {
    /// As `updatevalues`, or with `add` as `addvalues`: what isn't given stays, and the drivers of the vehicles on the track of the cell are
    /// told what it has then. Returns false for a cell which isn't there.
    pub fn update_cell(
        &mut self,
        world: &mut dyn World,
        cell: MemCellId,
        text: Option<&Name>,
        values: [Option<f64>; 2],
        add: bool,
    ) -> bool {
        let program = Arc::clone(&self.program);
        if program.cells.get(cell.index()).is_none_or(|cell| cell.hidden) {
            return false;
        }
        self.write_and_tell(world, &program, &[cell], text, values, add);
        true
    }

    /// As `getvalues`: the driver in the vehicle gets the command of the cell. Returns false when there is no such cell, or nobody drives
    /// there.
    pub fn send_cell(&mut self, world: &mut dyn World, cell: MemCellId, vehicle: VehicleId) -> bool {
        let (Some(command), Some(position)) = (self.cell(cell).cloned(), self.program.cell_position(cell))
        else {
            return false;
        };
        let has_driver = world.has_driver(vehicle);
        if has_driver {
            world.apply(Effect::DriverCommand {
                vehicle,
                command,
                position,
            });
        }
        has_driver
    }

    /// As `putvalues`: the command goes to the driver in the vehicle, or to the one in charge of its train, or to the vehicle. `Crew:` puts a
    /// driver into a vehicle or takes one off it.
    pub fn put_command(
        world: &mut dyn World,
        command: Contents,
        position: DVec3,
        activator: Option<VehicleId>,
    ) {
        crate::run::put(world, command, position, activator);
    }

    /// As `logvalues` for one cell.
    pub fn log_cell(&self, world: &mut dyn World, cell: MemCellId) {
        self.tell_cell(world, cell);
    }

    /// Turns or shifts a submodel which events of the scenery move too, so that both mean the same movement. Returns false for any other
    /// one: [`LooseParts`](crate::LooseParts) has those.
    pub fn move_known_part(&mut self, model: InstanceId, animation: &Animation) -> bool {
        let (Animation::Rotate { submodel, values } | Animation::Translate { submodel, values }) = animation
        else {
            return false;
        };
        let Some(part) = self.program.part_of(model, submodel) else {
            return false;
        };
        if matches!(animation, Animation::Rotate { .. }) {
            self.turn_part(part, *values);
        } else {
            self.shift_part(part, *values);
        }
        true
    }
}

impl Program {
    fn part_of(&self, model: InstanceId, submodel: &str) -> Option<PartId> {
        let mut parts = self.parts.iter();
        let place = parts.position(|part| part.model == model && &*part.submodel == submodel)?;
        Some(PartId(place as u32))
    }

    /// The model of the name, or the pole of a power line; the last one, if there are more.
    pub fn model(&self, name: &str) -> Option<InstanceId> {
        if let Some((id, _)) = self.poles().find(|(_, pole)| pole.name.as_deref() == Some(name)) {
            return Some(id);
        }
        let named = |(own, _): &(Option<Name>, DVec3)| own.as_deref() == Some(name);
        Some(InstanceId(self.models.iter().rposition(named)? as u32))
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::TrackId;

    use super::*;
    use crate::testing::{Yard, start, step_to};

    const SCENERY: &str =
        "node -1 0 tor1 track normal 100 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
         0 0 0 0 0 0 0 0 0 0 0 0 100 0 0 endtrack
         node -1 0 km memcell 1 2 3 SetVelocity 40 0 tor1 endmemcell
         node -1 0 gate model 0 0 0 0 gate.t3d none endmodel
         event down animation 0 gate rotate arm 0 0 -80 10 endevent";

    #[test]
    fn a_cell_written_by_hand_tells_the_drivers_on_its_track() {
        let (mut events, mut world) = (start(SCENERY), Yard::default());
        let km = events.program().cell("km").expect("it is there");
        world
            .vehicles
            .insert(TrackId(0), vec![VehicleId(4), VehicleId(5)]);
        world.drivers.push(VehicleId(5));
        assert_eq!(events.program().cell_track(km), Some(TrackId(0)));
        assert_eq!(events.program().cell_track(MemCellId(99)), None);
        assert!(events.update_cell(&mut world, km, None, [Some(60.0), None], false));
        assert!(events.update_cell(&mut world, km, None, [Some(5.0), Some(1.0)], true));
        assert!(!events.update_cell(&mut world, MemCellId(99), None, [None; 2], false));
        assert_eq!(events.cell(km), Some(&Contents::new("SetVelocity", [65.0, 1.0])));
        let told = |values| Effect::DriverCommand {
            vehicle: VehicleId(5),
            command: Contents::new("SetVelocity", values),
            position: DVec3::new(1.0, 2.0, 3.0),
        };
        assert_eq!(world.effects, [told([60.0, 0.0]), told([65.0, 1.0])]);
        world.effects.clear();
        assert!(
            !events.send_cell(&mut world, km, VehicleId(4)),
            "nobody drives there"
        );
        assert!(events.send_cell(&mut world, km, VehicleId(5)));
        assert_eq!(world.effects, [told([65.0, 1.0])]);
    }

    #[test]
    fn a_part_the_events_move_is_the_same_one_by_hand() {
        let (mut events, mut world) = (start(SCENERY), Yard::default());
        let gate = events.program().model("gate").expect("it is there");
        let turn = |submodel: &str| Animation::Rotate {
            submodel: submodel.into(),
            values: [0.0, 0.0, 30.0, 100.0],
        };
        assert!(!events.move_known_part(gate, &turn("other")));
        events.launch_named(&mut world, "down", None);
        step_to(&mut events, &mut world, 1.0);
        assert!(events.move_known_part(gate, &turn("arm")));
        step_to(&mut events, &mut world, 3.0);
        let parts: Vec<_> = events.moved_parts().map(|part| part.angles.z).collect();
        assert_eq!(parts, [30.0]);
    }
}
