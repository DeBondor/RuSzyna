// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/visual.cpp (interior light levels, load chunks visibility), vehicle/dynamic/load.cpp (update_load_sections, update_load_visibility)
//! The rooms of the simple interior as they are drawn: how each is lit, and how many people are in it.

use std::collections::HashMap;

use rsz_core::Rng;
use rsz_core::glam::Vec3;
use rsz_render::frame::SubmodelState;

use crate::content::models::ModelInfo;
use crate::world::scene::VehicleScene;

/// The colour of a room without light.
const UNLIT: Vec3 = Vec3::splat(240.0 / 255.0);

type States = HashMap<u32, SubmodelState>;

fn state(states: &mut States, number: u32) -> &mut SubmodelState {
    states.entry(number).or_insert_with(|| SubmodelState {
        submodel: number,
        ..SubmodelState::default()
    })
}

/// Lights the rooms of the interior, or the people in them, which have submodels of the same names. `light` is how light it is around the
/// vehicle.
pub(super) fn light(info: &ModelInfo, vehicle: &VehicleScene, light: f32, states: &mut States) {
    let lamp = Vec3::from(vehicle.kind.def.mmd.internal.interior_light);
    for section in vehicle.works.sections.iter() {
        let Some(top) = info.tree.find(&section.submodel) else {
            continue;
        };
        let threshold = info
            .tree
            .get(top)
            .map_or(2.0, |submodel| submodel.self_illumination);
        let is_lit = section.level > 0.0 && light < threshold;
        for id in info.tree.branch(top) {
            let state = state(states, id.index() as u32);
            state.emission = Some(if is_lit { section.level } else { 0.0 });
            state.colour = Some(if is_lit { lamp } else { UNLIT });
        }
    }
}

/// Which room each next person sits down in: the compartments in a shuffled order, the corridors last. `rooms` has for each room how many
/// there is place for, and whether it is a compartment.
fn order(rooms: &[(usize, bool)], dice: &mut Rng) -> Vec<usize> {
    let mut order: Vec<usize> = rooms
        .iter()
        .enumerate()
        .flat_map(|(room, (places, _))| std::iter::repeat_n(room, (*places).min(1024)))
        .collect();
    for last in (1..order.len()).rev() {
        let other = (dice.next_u64() % (last as u64 + 1)) as usize;
        order.swap(last, other);
    }
    // stable: the compartments keep their shuffled order, and so do the others after them
    order.sort_by_key(|room| !rooms[*room].1);
    order
}

/// Shows as many of the people or pieces of a load as there are.
pub(super) fn fill(info: &ModelInfo, vehicle: &VehicleScene, states: &mut States) {
    let tops: Vec<_> = vehicle
        .works
        .sections
        .iter()
        .filter_map(|section| {
            let top = info.tree.find(&section.submodel)?;
            let name = section.submodel.to_ascii_lowercase();
            let is_compartment = name.starts_with("compartment") || name.starts_with("przedzial");
            Some((top, info.tree.get(top)?.children().to_vec(), is_compartment))
        })
        .collect();
    if tops.is_empty() {
        return;
    }
    let rooms: Vec<(usize, bool)> = tops
        .iter()
        .map(|(_, pieces, is_compartment)| (pieces.len(), *is_compartment))
        .collect();
    // the same people sit in a vehicle in every picture
    let order = order(&rooms, &mut Rng::named(u64::from(vehicle.id.0), "people"));
    let share = f64::from(vehicle.works.load.share);
    let shown = (share * order.len() as f64 - f64::from(0.001_f32))
        .ceil()
        .max(0.0) as usize;
    let mut counts = vec![0; tops.len()];
    for room in order.iter().take(shown) {
        counts[*room] += 1;
    }
    for ((top, pieces, _), count) in tops.iter().zip(counts) {
        state(states, top.index() as u32).visible = Some(count > 0);
        for (number, piece) in pieces.iter().enumerate() {
            state(states, piece.index() as u32).visible = Some(number < count);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_compartments_fill_up_before_the_corridor() {
        let rooms = [(3, false), (4, true), (2, true)];
        let order = order(&rooms, &mut Rng::named(7, "people"));
        assert_eq!(order.len(), 9);
        assert!(order[..6].iter().all(|room| *room != 0) && order[6..] == [0, 0, 0]);
        for (room, (places, _)) in rooms.iter().enumerate() {
            assert_eq!(order.iter().filter(|own| **own == room).count(), *places);
        }
    }
}
