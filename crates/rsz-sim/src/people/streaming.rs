// SPDX-License-Identifier: MPL-2.0
//! The ground which is there: squares of it come where somebody is and go where nobody is any more.
//!
//! A square is worked out on another thread as somebody comes near, and waited for only when they are about to step onto it. So the
//! ground is always there at the same step, however fast the machine is, and people walk the same way on each.
//!
//! The models which events hide or move come beside the squares, each by itself, and are made anew when they change.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use rsz_core::InstanceId;
use rsz_core::glam::DVec3;
use rsz_walk::WalkWorld;
use rsz_walk::ground::GroundChunk;

use crate::load::Content;
use crate::load::footing::{Cell, SIDE, Stance, cells_near, chunk_id, thing_id};
use crate::objects::Objects;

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
            let footing = &content.footing;
            Arc::new(content.with_network(|network| {
                content.with_models(|models| footing.build(cell, &content.ground, network, models))
            }))
        };
        Arc::clone(self.0.get_or_init(make))
    }
}

/// A model which events hide or move, near somebody.
struct Thing {
    stance: Stance,
    /// Nothing while there is nothing to bump into.
    chunk: Option<Arc<GroundChunk>>,
}

/// The squares there are.
#[derive(Default)]
pub struct Streaming {
    slots: BTreeMap<Cell, Slot>,
    /// Those the people stand on already.
    given: BTreeMap<Cell, Arc<GroundChunk>>,
    things: BTreeMap<InstanceId, Thing>,
    /// Those whose files have been read, or are being read.
    prepared: BTreeSet<InstanceId>,
}

impl Streaming {
    /// Brings the models which events hide or move near people at these places into the world, as they stand now, and lets go of the
    /// others. Whoever draws the world walks its player by them too, so they are there also where nobody needs a square.
    pub(crate) fn follow_things(
        &mut self,
        world: &mut WalkWorld,
        content: &Arc<Content>,
        objects: &Objects,
        places: &[DVec3],
    ) {
        let near = |distance: f64| -> BTreeSet<InstanceId> {
            let all = places
                .iter()
                .flat_map(|place| content.footing.things_near(*place, distance));
            all.collect()
        };
        for id in near(AHEAD) {
            if self.prepared.insert(id) {
                let content = Arc::clone(content);
                rayon::spawn(move || content.with_models(|models| content.footing.prepare(id, models)));
            }
        }
        let near = near(NEEDED);
        self.things.retain(|id, thing| {
            let stays = near.contains(id);
            if !stays && thing.chunk.is_some() {
                world.remove_chunk(thing_id(*id));
            }
            stays
        });
        for id in near {
            let state = objects.get(id);
            if self
                .things
                .get(&id)
                .is_some_and(|thing| thing.stance.is_of(state))
            {
                continue;
            }
            let stance = Stance::of(state);
            let chunk = content.with_models(|models| content.footing.thing(id, models, &stance));
            let chunk = chunk.map(Arc::new);
            match &chunk {
                Some(chunk) => world.add_chunk(thing_id(id), Arc::clone(chunk)),
                None => {
                    world.remove_chunk(thing_id(id));
                }
            }
            self.things.insert(id, Thing { stance, chunk });
        }
    }

    /// The models which events hide or move near people, by their numbers for the walkers, where there is something to bump into.
    pub fn things(&self) -> impl Iterator<Item = (u64, &Arc<GroundChunk>)> {
        let things = self.things.iter();
        things.filter_map(|(id, thing)| Some((thing_id(*id), thing.chunk.as_ref()?)))
    }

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
