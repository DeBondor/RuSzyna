// SPDX-License-Identifier: MPL-2.0
//! The ground which is there: squares of it come where somebody is and go where nobody is any more.
//!
//! A square is worked out on another thread as somebody comes near, and waited for only when they are about to step onto it. So the
//! ground is always there at the same step, however fast the machine is, and people walk the same way on each.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use rsz_core::glam::DVec3;
use rsz_walk::WalkWorld;
use rsz_walk::ground::GroundChunk;

use crate::load::Content;
use crate::load::footing::{Cell, SIDE, cells_near, chunk_id};

/// So near a square has to be there \[m\].
const NEEDED: f64 = 24.0;
/// So near it is made beforehand \[m\].
const AHEAD: f64 = 150.0;
/// Farther away than this from everybody it goes \[m\].
const KEPT: f64 = 260.0;

/// A square on its way.
#[derive(Clone, Default)]
struct Slot(Arc<OnceLock<Arc<GroundChunk>>>);

impl Slot {
    fn wait(&self, content: &Content, cell: Cell) -> Arc<GroundChunk> {
        let make = || {
            let chunk = content
                .footing
                .build(cell, &content.ground, &content.network, &content.places);
            Arc::new(chunk)
        };
        Arc::clone(self.0.get_or_init(make))
    }
}

/// The squares there are.
#[derive(Default)]
pub struct Streaming {
    slots: BTreeMap<Cell, Slot>,
    /// Those the people stand on already.
    given: BTreeMap<Cell, Arc<GroundChunk>>,
}

impl Streaming {
    /// Brings the squares under people at these places into the world, and lets go of the others.
    pub(crate) fn follow(&mut self, world: &mut WalkWorld, content: &Arc<Content>, places: &[DVec3]) {
        for place in places {
            for cell in cells_near(*place, AHEAD) {
                self.slots.entry(cell).or_insert_with(|| {
                    let slot = Slot::default();
                    let (own, content) = (slot.clone(), Arc::clone(content));
                    rayon::spawn(move || {
                        own.wait(&content, cell);
                    });
                    slot
                });
            }
            for cell in cells_near(*place, NEEDED) {
                if self.given.contains_key(&cell) {
                    continue;
                }
                let slot = self.slots.entry(cell).or_default().clone();
                let chunk = slot.wait(content, cell);
                world.add_chunk(chunk_id(cell), Arc::clone(&chunk));
                self.given.insert(cell, chunk);
            }
        }
        let is_kept = |cell: &Cell| {
            let middle = DVec3::new(f64::from(cell.0) + 0.5, 0.0, f64::from(cell.1) + 0.5) * SIDE;
            places.iter().any(|place| {
                let away = DVec3::new(place.x - middle.x, 0.0, place.z - middle.z);
                away.length() < KEPT
            })
        };
        if self.slots.keys().any(|cell| !is_kept(cell)) {
            self.slots.retain(|cell, _| is_kept(cell));
            self.given.retain(|cell, _| {
                let stays = is_kept(cell);
                if !stays {
                    world.remove_chunk(chunk_id(*cell));
                }
                stays
            });
        }
    }

    /// The squares people can stand on now.
    pub fn chunks(&self) -> impl Iterator<Item = (Cell, &Arc<GroundChunk>)> {
        self.given.iter().map(|(cell, chunk)| (*cell, chunk))
    }

}
