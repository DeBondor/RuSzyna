// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/AnimModel.cpp (RaPrepare, on_season_update), rendering/common/scenewalk.cpp (Render_text)
//! The models of the scenery. Those which never change stand in sections of the renderer. Those with lights, clocks, displays or parts
//! somebody moved are put into every frame anew while something of them changes; after a while without a change they stand in a section, too.

mod lively;
mod obstacles;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use rsz_core::InstanceId;
use rsz_core::glam::{DMat4, DVec3, Mat4};
use rsz_model::{ClockTime, Motion, Surroundings};
use rsz_render::frame::Instance;
use rsz_render::nature::is_tree;
use rsz_render::{MaterialId, ModelId, Renderer, SectionId};

use crate::content::Content;
use crate::content::models::ModelInfo;
use crate::content::places::ModelPlace;
use crate::stage::land::{CELL, Cell, cell_distance, cell_of, distance_to};
use crate::stage::lights::Around;
use crate::stage::line::ahead::Ahead;
use crate::stage::line::rails::is_part;
use crate::stage::{SLACK, Source, ids, scenery_wires};
use crate::world::scene::{ModelChange, Scene};
use lively::{Lively, Shown};
use obstacles::Obstacles;

/// Grass sways in the wind within this distance, metres, by blocks of this side.
const SWAYS: f64 = 60.0;
const BLOCK: f64 = 50.0;
/// Models which reach farther than this from their place are looked at by their own size and not by their square, metres.
pub const WIDE: f32 = 250.0;

/// A skin as a scenery gives it: the folder it is looked for in, its name, and whether it is on a tree, which sways.
pub type SkinKey = (Arc<str>, Arc<str>, bool);
type Skins = [Option<MaterialId>; 4];

/// Models which are shown together.
struct Group {
    /// The range they are seen in, metres.
    nearest: f32,
    farthest: f32,
    /// The block of those the wind sways.
    block: Option<Cell>,
    models: Vec<Instance>,
    section: Option<SectionId>,
}

#[derive(Default)]
struct Square {
    groups: Vec<Group>,
    lively: Vec<Lively>,
    /// Those of `lively` which are calm.
    calm: Option<SectionId>,
    /// It has to be put together anew.
    stale: bool,
    built: bool,
}

/// All models of the scenery.
pub struct Objects {
    /// By the squares of their places.
    sorted: HashMap<Cell, Vec<usize>>,
    /// Those which reach far.
    wide: Vec<usize>,
    squares: HashMap<Cell, Square>,
    skins: HashMap<SkinKey, Option<Skins>>,
    lively: HashSet<ModelId>,
    /// Those which do nothing but sway.
    swaying: HashSet<ModelId>,
    models: HashMap<Arc<str>, ModelId>,
    changed: Arc<BTreeMap<InstanceId, ModelChange>>,
    lines: Option<SectionId>,
    /// What an instructor has put down.
    obstacles: Obstacles,
    /// Models of parts of switches are left out, for the tracks have their own.
    without_parts: bool,
}

/// The square of the models which reach far: no real one is there.
const FAR_SQUARE: Cell = (i32::MIN, i32::MIN);

/// What a round of [`Objects::update`] needs of the stage.
pub(super) struct View<'v> {
    pub content: &'v Content,
    pub infos: &'v HashMap<ModelId, Arc<ModelInfo>>,
    pub sources: &'v mut HashMap<ModelId, Source>,
    pub scene: &'v Scene,
    pub eye: DVec3,
    pub around: Around,
    pub dt: f32,
}

impl Objects {
    /// Sorts the models of a scenery.
    pub fn new(content: &Content) -> Self {
        let mut sorted: HashMap<Cell, Vec<usize>> = HashMap::new();
        let mut wide = Vec::new();
        for (number, model) in content.places.models.iter().enumerate() {
            let place = model.transform.w_axis.truncate();
            if model.path.is_none() || !model.transform.is_finite() {
                continue;
            }
            if model.reach > WIDE || model.terrain {
                wide.push(number);
            } else {
                sorted.entry(cell_of(place)).or_default().push(number);
            }
        }
        let mut squares = HashMap::new();
        if !wide.is_empty() {
            squares.insert(
                FAR_SQUARE,
                Square {
                    stale: true,
                    ..Square::default()
                },
            );
        }
        Self {
            sorted,
            wide,
            squares,
            skins: HashMap::new(),
            lively: HashSet::new(),
            swaying: HashSet::new(),
            models: HashMap::new(),
            changed: Arc::default(),
            lines: None,
            obstacles: Obstacles::default(),
            without_parts: false,
        }
    }

    /// Decides which squares there are around a place. What is dropped leaves with the next update.
    pub fn keep(&mut self, eye: DVec3, reach: f64, ahead: &Ahead) {
        let away = |cell: Cell| ahead.away(eye, reach, |place| cell_distance(cell, place));
        for (cell, square) in &mut self.squares {
            if *cell != FAR_SQUARE && away(*cell) > reach * SLACK {
                square.built = false;
                square.stale = false;
            }
        }
        for cell in self.sorted.keys() {
            if away(*cell) <= reach {
                let square = self.squares.entry(*cell).or_default();
                square.stale |= !square.built;
            }
        }
    }

    /// Leaves out the models of frogs, check rails and timbers, or shows them again.
    pub fn leave_out_parts(&mut self, out: bool) {
        if self.without_parts != out {
            self.without_parts = out;
            self.squares
                .values_mut()
                .for_each(|square| square.stale |= square.built);
        }
    }

    /// The materials of a skin are known.
    pub fn set_skin(&mut self, key: SkinKey, skins: Skins) {
        self.skins.insert(key, Some(skins));
    }

    /// A model which was taken for one that stands still has lights or the like, or only `sways`: its squares are put together anew.
    pub fn is_lively(&mut self, model: ModelId, sways: bool) {
        let kind = if sways {
            &mut self.swaying
        } else {
            &mut self.lively
        };
        if !kind.insert(model) {
            return;
        }
        for square in self.squares.values_mut().filter(|square| square.built) {
            let has = square
                .groups
                .iter()
                .any(|group| group.models.iter().any(|instance| instance.model == model));
            square.stale |= has;
        }
    }

    /// Takes over which models the world has changed.
    fn follow(&mut self, scene: &Scene, content: &Content) {
        if Arc::ptr_eq(&self.changed, &scene.models) {
            return;
        }
        let before = std::mem::replace(&mut self.changed, Arc::clone(&scene.models));
        let (before, after): (HashSet<_>, HashSet<_>) =
            (before.keys().collect(), self.changed.keys().collect());
        // those which had no change are in the sections still
        for id in after.symmetric_difference(&before) {
            if let Some(model) = content.places.models.get(id.index()) {
                let cell = if model.reach > WIDE || model.terrain {
                    FAR_SQUARE
                } else {
                    cell_of(model.transform.w_axis.truncate())
                };
                if let Some(square) = self.squares.get_mut(&cell) {
                    square.stale |= square.built;
                }
            }
        }
    }

    fn skins_of(&mut self, place: &ModelPlace, asked: &mut Vec<SkinKey>) -> Option<Skins> {
        let Some(skin) = &place.skin else {
            return Some([None; 4]);
        };
        let tree = place.path.as_deref().is_some_and(is_tree);
        let key = (Arc::clone(&place.folder), Arc::clone(skin), tree);
        match self.skins.get(&key) {
            Some(known) => *known,
            None => {
                asked.push(key.clone());
                self.skins.insert(key, None);
                None
            }
        }
    }

    fn model_of(
        &mut self,
        renderer: &mut Renderer,
        view: &mut View<'_>,
        place: &ModelPlace,
    ) -> Option<ModelId> {
        let path = place.path.as_ref()?;
        if let Some(known) = self.models.get(path) {
            return Some(*known);
        }
        let id = renderer.resources.model(path);
        view.sources
            .entry(id)
            .or_insert_with(|| Source::Scenery(Arc::clone(path), Arc::clone(&place.folder)));
        self.models.insert(Arc::clone(path), id);
        Some(id)
    }

    /// Puts a square together, if the skins in it are known. False: they aren't yet.
    fn build(
        &mut self,
        renderer: &mut Renderer,
        view: &mut View<'_>,
        cell: Cell,
        asked: &mut Vec<SkinKey>,
    ) -> bool {
        let numbers = if cell == FAR_SQUARE {
            self.wide.clone()
        } else {
            self.sorted.get(&cell).cloned().unwrap_or_default()
        };
        let mut skins = Vec::with_capacity(numbers.len());
        let mut whole = true;
        for number in &numbers {
            let known = self.skins_of(&view.content.places.models[*number], asked);
            whole &= known.is_some();
            skins.push(known.unwrap_or_default());
        }
        if !whole {
            return false;
        }
        let mut old: HashMap<usize, Lively> = match self.squares.get_mut(&cell) {
            Some(square) => square
                .lively
                .drain(..)
                .map(|lively| (lively.place, lively))
                .collect(),
            None => return true,
        };
        let mut groups: BTreeMap<(u32, u32, Option<Cell>), Vec<Instance>> = BTreeMap::new();
        let mut lively = Vec::new();
        for (number, skins) in numbers.into_iter().zip(skins) {
            let place = &view.content.places.models[number];
            if self.without_parts && place.path.as_deref().is_some_and(is_part) {
                continue;
            }
            let Some(model) = self.model_of(renderer, view, place) else {
                continue;
            };
            let changes = self.changed.contains_key(&InstanceId::from(number));
            if changes || place.text.is_some() || self.lively.contains(&model) {
                lively.push(
                    old.remove(&number).unwrap_or_else(|| {
                        Lively::new(number, place.transform.w_axis.truncate(), model, skins)
                    }),
                );
            } else {
                let block = self.swaying.contains(&model).then(|| block_of(&place.transform));
                let key = (place.nearest.to_bits(), place.farthest.to_bits(), block);
                groups.entry(key).or_default().push(Instance {
                    skins,
                    ..Instance::new(ids::OBJECT | number as u64, model, place.transform)
                });
            }
        }
        if let Some(square) = self.squares.get_mut(&cell) {
            let sections = square.groups.drain(..).filter_map(|group| group.section);
            for section in sections.chain(square.calm.take()) {
                renderer.scenery.remove(section);
            }
            lively.iter_mut().for_each(|lively| lively.stands = false);
            square.groups = groups
                .into_iter()
                .map(|((nearest, farthest, block), models)| Group {
                    nearest: f32::from_bits(nearest),
                    farthest: f32::from_bits(farthest),
                    block,
                    models,
                    section: None,
                })
                .collect();
            square.lively = lively;
            (square.stale, square.built) = (false, true);
        }
        true
    }

    /// Brings the models to the scene and adds those which change to `instances`. Returns the skins to look for.
    pub(super) fn update(
        &mut self,
        renderer: &mut Renderer,
        mut view: View<'_>,
        instances: &mut Vec<Instance>,
    ) -> Vec<SkinKey> {
        self.follow(view.scene, view.content);
        let gpu = renderer.gpu.clone();
        if self.lines.is_none() && !view.content.lines.is_empty() {
            let mut wires = Vec::new();
            for lines in &view.content.lines {
                scenery_wires(lines, &mut wires);
            }
            self.lines = Some(renderer.scenery.add(&gpu, Vec::new(), &wires));
        }
        let mut asked = Vec::new();
        let mut stale: Vec<(f64, Cell)> = self
            .squares
            .iter()
            .filter(|(_, square)| square.stale)
            .map(|(cell, _)| {
                (
                    if *cell == FAR_SQUARE {
                        0.0
                    } else {
                        cell_distance(*cell, view.eye)
                    },
                    *cell,
                )
            })
            .collect();
        stale.sort_by(|a, b| a.0.total_cmp(&b.0));
        // a few at a time, so that no picture waits for a whole town
        let mut left = 4000_usize;
        for (_, cell) in stale {
            let size = self.sorted.get(&cell).map_or(self.wide.len(), Vec::len);
            if self.build(renderer, &mut view, cell, &mut asked) {
                left = left.saturating_sub(size + 10);
            }
            if left == 0 {
                break;
            }
        }
        self.squares.retain(|_, square| {
            let stays = square.built || square.stale;
            if !stays {
                let sections = square.groups.iter().filter_map(|group| group.section);
                for section in sections.chain(square.calm) {
                    renderer.scenery.remove(section);
                }
            }
            stays
        });
        let now = surroundings(view.scene);
        // the wind sways all of a kind alike
        let mut poses: HashMap<ModelId, Option<Arc<[Mat4]>>> = HashMap::new();
        for (cell, square) in &mut self.squares {
            for group in &mut square.groups {
                let sways = group
                    .block
                    .is_some_and(|block| block_distance(block, view.eye) < SWAYS);
                let mut seen = seen_of(*cell, view.eye, group.nearest, group.farthest);
                if sways && seen == Seen::Whole {
                    seen = Seen::Partly;
                }
                if seen == Seen::Partly {
                    // the square lies across the line some of them begin at, or they move
                    for instance in &group.models {
                        let away = instance.transform.w_axis.truncate().distance(view.eye);
                        if away < f64::from(group.nearest) || away > f64::from(group.farthest) {
                            continue;
                        }
                        let pose = sways.then(|| {
                            let pose = poses.entry(instance.model).or_insert_with(|| {
                                let info = view.infos.get(&instance.model)?;
                                Some(info.tree.pose(&now, |_| Motion::None).into())
                            });
                            pose.clone()
                        });
                        instances.push(Instance {
                            pose: pose.flatten(),
                            ..instance.clone()
                        });
                    }
                }
                match (seen == Seen::Whole, group.section) {
                    (true, None) => {
                        group.section = Some(renderer.scenery.add(&gpu, group.models.clone(), &[]));
                    }
                    (false, Some(old)) => {
                        renderer.scenery.remove(old);
                        group.section = None;
                    }
                    _ => {}
                }
            }
            let places = &view.content.places.models;
            let mut anew = false;
            for lively in &mut square.lively {
                let Some(place) = places.get(lively.place) else {
                    continue;
                };
                let change = self.changed.get(&InstanceId::from(lively.place));
                let shown = lively.bring(&view, place, change);
                if shown == Shown::Alone {
                    lively.add(place, view.eye, instances);
                }
                let stands = shown == Shown::Stands;
                anew |= std::mem::replace(&mut lively.stands, stands) != stands;
            }
            if anew {
                if let Some(old) = square.calm.take() {
                    renderer.scenery.remove(old);
                }
                let calm = square.lively.iter().filter(|lively| lively.stands);
                let calm: Vec<Instance> = calm
                    .filter_map(|lively| Some(lively.instance(places.get(lively.place)?)))
                    .collect();
                // they may change still, and look the same as when each was sent with every picture
                square.calm = (!calm.is_empty()).then(|| renderer.scenery.add_changing(&gpu, calm));
            }
        }
        self.add_obstacles(renderer, &mut view, &mut asked, instances);
        asked
    }

    /// How many squares wait for their skins.
    pub fn waiting(&self) -> usize {
        self.squares.values().filter(|square| square.stale).count()
    }

    /// The numbers of the models in the squares which are there, each with its model for the card. What is hidden is left out.
    pub fn standing(&self) -> impl Iterator<Item = (usize, ModelId)> + '_ {
        self.squares.values().flat_map(|square| {
            let still = square.groups.iter().flat_map(|group| &group.models);
            let still = still.map(|instance| ((instance.id & !ids::OBJECT) as usize, instance.model));
            let lively = square.lively.iter().filter(|lively| {
                let change = self.changed.get(&InstanceId::from(lively.place));
                !change.is_some_and(|change| change.hidden)
            });
            still.chain(lively.map(|lively| (lively.place, lively.model)))
        })
    }

    /// The model of a path, if it stands somewhere near.
    pub fn model(&self, path: &str) -> Option<ModelId> {
        self.models.get(path).copied()
    }

    /// The numbers of the models whose places are within some metres of a point, for looking at them.
    pub fn near(&self, point: DVec3, reach: f64) -> impl Iterator<Item = usize> {
        let (low, high) = (cell_of(point - reach), cell_of(point + reach));
        debug_assert!(reach < 10.0 * CELL);
        (low.0..=high.0)
            .flat_map(move |x| (low.1..=high.1).map(move |z| (x, z)))
            .filter_map(|cell| self.sorted.get(&cell))
            .flatten()
            .copied()
    }
}

/// The block of a place, for what sways in the wind.
fn block_of(transform: &DMat4) -> Cell {
    let place = transform.w_axis / BLOCK;
    (place.x.floor() as i32, place.z.floor() as i32)
}

fn block_distance(block: Cell, eye: DVec3) -> f64 {
    distance_to(
        (f64::from(block.0) * BLOCK, f64::from(block.1) * BLOCK),
        BLOCK,
        eye,
    )
}

/// How much of the models of a square is seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seen {
    Whole,
    /// Each has to be looked at by itself.
    Partly,
    Nothing,
}

/// What is seen from `eye` of the models of a square which are seen from `nearest` to `farthest`, metres.
fn seen_of(cell: Cell, eye: DVec3, nearest: f32, farthest: f32) -> Seen {
    let (nearest, farthest) = (f64::from(nearest), f64::from(farthest));
    if cell == FAR_SQUARE {
        return if nearest > 0.0 { Seen::Partly } else { Seen::Whole };
    }
    // only the nearest point of the square is looked at: across the line of the beginning each model decides for itself
    let closest = cell_distance(cell, eye);
    if closest > farthest {
        Seen::Nothing
    } else if nearest <= 0.0 || closest >= nearest {
        Seen::Whole
    } else {
        Seen::Partly
    }
}

/// The time as the clocks show it.
pub fn surroundings(scene: &Scene) -> Surroundings {
    Surroundings {
        time: ClockTime::from_seconds(scene.weather.seconds),
        latitude_degrees: scene.weather.place.y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grass_is_looked_at_by_blocks() {
        let place = DMat4::from_translation(DVec3::new(-10.0, 3.0, 120.0));
        assert_eq!(block_of(&place), (-1, 2));
        assert_eq!(block_distance((-1, 2), DVec3::new(-10.0, 9.0, 120.0)), 0.0);
        assert_eq!(block_distance((-1, 2), DVec3::new(100.0, 9.0, 120.0)), 100.0);
    }

    #[test]
    fn far_models_take_over_from_near_ones() {
        let eye = DVec3::new(200.0, 10.0, 200.0);
        // the square the eye is in, and one 1000 m away
        assert_eq!(seen_of((0, 0), eye, 0.0, 300.0), Seen::Whole);
        assert_eq!(seen_of((0, 0), eye, 300.0, 2000.0), Seen::Partly);
        assert_eq!(seen_of((3, 0), eye, 300.0, 2000.0), Seen::Whole);
        assert_eq!(seen_of((3, 0), eye, 1100.0, 2000.0), Seen::Partly);
        assert_eq!(seen_of((3, 0), eye, 0.0, 900.0), Seen::Nothing);
        assert_eq!(seen_of(FAR_SQUARE, eye, 300.0, 900.0), Seen::Partly);
    }
}
