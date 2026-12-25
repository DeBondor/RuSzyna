// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/AnimModel.cpp (RaPrepare, on_season_update), rendering/common/scenewalk.cpp (Render_text)
//! The models of the scenery. Those which never change stand in sections of the renderer; those with lights, clocks, displays or
//! parts somebody moved are put into every frame anew.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use rsz_core::InstanceId;
use rsz_core::glam::{DMat4, DVec3, Mat4};
use rsz_model::rig::{Animator, Pose};
use rsz_model::{ClockTime, Kind, Motion, SubmodelId, Surroundings};
use rsz_render::frame::{Instance, SubmodelState};
use rsz_render::nature::is_tree;
use rsz_render::{MaterialId, ModelId, Renderer, SectionId};
use rsz_sim::movement::Movement;
use rsz_weather::Season;

use crate::content::Content;
use crate::content::models::ModelInfo;
use crate::content::places::ModelPlace;
use crate::stage::land::{CELL, Cell, cell_distance, cell_of, distance_to};
use crate::stage::lights::{Around, Lights};
use crate::stage::line::ahead::Ahead;
use crate::stage::line::rails::is_part;
use crate::stage::{SLACK, Source, ids, scenery_wires};
use crate::world::scene::{ModelChange, Scene};

/// Clocks and the like go on their way within this distance, metres.
const CLOCKS: f64 = 400.0;
/// Grass sways in the wind within this distance, metres, by blocks of this side.
const SWAYS: f64 = 60.0;
const BLOCK: f64 = 50.0;
/// What moves by a clip or a channel goes on its way as far as this many times its own size: farther off it is about a dot.
const MOVES: f64 = 1000.0;
/// Texts on displays are put together within this distance, metres.
const TEXTS: f64 = 350.0;
/// The most letters on a display.
const LETTERS: usize = 100;
/// Models which reach farther than this from their place are looked at by their own size and not by their square, metres.
pub const WIDE: f32 = 250.0;

/// A skin as a scenery gives it: the folder it is looked for in, its name, and whether it is on a tree, which sways.
pub type SkinKey = (Arc<str>, Arc<str>, bool);
type Skins = [Option<MaterialId>; 4];

/// What a model which changes is like now.
struct Lively {
    place: usize,
    model: ModelId,
    skins: Skins,
    lights: Lights,
    states: Arc<[SubmodelState]>,
    pose: Option<Arc<[Mat4]>>,
    season: Option<Season>,
    /// The change its pose was made of.
    change: Option<ModelChange>,
    /// What its clips and channels do, and the moment its pose is of.
    animator: Option<(Animator, f64)>,
    /// The parts of lamps its states were made of.
    shared_lamps: usize,
    letters: Vec<Instance>,
    text: Option<Arc<str>>,
}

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
                    old.remove(&number)
                        .unwrap_or_else(|| Lively::new(number, model, skins)),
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
            for section in square.groups.drain(..).filter_map(|group| group.section) {
                renderer.scenery.remove(section);
            }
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
                for section in square.groups.iter().filter_map(|group| group.section) {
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
            for lively in &mut square.lively {
                let Some(place) = view.content.places.models.get(lively.place) else {
                    continue;
                };
                let change = self.changed.get(&InstanceId::from(lively.place));
                lively.add(&view, place, change, instances);
            }
        }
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

impl Lively {
    fn new(place: usize, model: ModelId, skins: Skins) -> Self {
        Self {
            place,
            model,
            skins,
            lights: Lights::default(),
            states: Arc::from([]),
            pose: None,
            season: None,
            change: None,
            animator: None,
            shared_lamps: 0,
            letters: Vec::new(),
            text: None,
        }
    }

    fn add(
        &mut self,
        view: &View<'_>,
        place: &ModelPlace,
        change: Option<&ModelChange>,
        out: &mut Vec<Instance>,
    ) {
        if change.is_some_and(|change| change.hidden) {
            return;
        }
        let away = place.transform.w_axis.truncate().distance(view.eye);
        if away < f64::from(place.nearest) || away > f64::from(place.farthest) {
            return;
        }
        let id = ids::OBJECT | self.place as u64;
        if let Some(info) = view.infos.get(&self.model) {
            self.follow(view, place, change, info, away);
        }
        out.push(Instance {
            id,
            pose: self.pose.clone(),
            skins: self.skins,
            states: Arc::clone(&self.states),
            ..Instance::new(id, self.model, place.transform)
        });
        if away < TEXTS {
            out.extend(self.letters.iter().cloned());
        }
    }

    fn follow(
        &mut self,
        view: &View<'_>,
        place: &ModelPlace,
        change: Option<&ModelChange>,
        info: &ModelInfo,
        away: f64,
    ) {
        let season = view.scene.weather.season;
        let mut anew = self.season != Some(season);
        self.season = Some(season);
        anew |= std::mem::replace(&mut self.shared_lamps, info.shared_lamps.len()) != info.shared_lamps.len();
        let states = change
            .and_then(|change| change.lights.as_deref())
            .unwrap_or(&place.lights);
        anew |= info.light_count > 0
            && self
                .lights
                .step(states, info.light_count, place.gradual, view.around, view.dt);
        let text = change
            .and_then(|change| change.text.as_ref())
            .or(place.text.as_ref());
        if self.text.as_ref() != text {
            self.text = text.cloned();
            anew = true;
        }
        if anew {
            let mut states = Vec::new();
            self.lights.states(info, &place.colours, &mut states);
            seasons(info, season, &mut states);
            for display in &info.displays {
                states.extend(children(info, *display).map(|child| hidden(child, true)));
            }
            self.states = states.into();
            let row = letters(place, info, self.text.as_deref());
            let letter = |(number, (transform, states)): (usize, (DMat4, Vec<SubmodelState>))| {
                let id = ids::LETTER | (self.place as u64) << 8 | number as u64 & 255;
                Instance {
                    skins: self.skins,
                    states: states.into(),
                    ..Instance::new(id, self.model, transform)
                }
            };
            self.letters = row.into_iter().enumerate().map(letter).collect();
        }
        let moved = self.change.as_ref() != change;
        if moved {
            self.change = change.cloned();
        }
        let by_rig = self.animate(view.scene.moment, place, info, away, moved);
        if moved || by_rig || (info.has_clock && away < CLOCKS) {
            // the clips first, then the channels; what an event turned or shifted goes over both
            let mut rigged = Pose::default();
            if let (Some((animator, at)), Some(rig)) = (&self.animator, &info.rig) {
                rigged = Pose::new(&info.tree);
                animator.apply(rig, *at, &mut rigged);
            }
            let motions = change.map(|change| change.motions.as_slice()).unwrap_or_default();
            let mut by_id: HashMap<SubmodelId, Motion> = HashMap::new();
            for (name, motion) in motions {
                // the first of the name moves, as in the original
                by_id.extend(info.tree.find(name).map(|id| (id, *motion)));
            }
            let pose = info.tree.pose(&surroundings(view.scene), |id| {
                by_id.get(&id).copied().unwrap_or_else(|| rigged.motion(id))
            });
            self.pose = Some(pose.into());
        }
    }

    /// Follows the clips and channels of the model. Whether it has to be put into another pose.
    fn animate(&mut self, now: f64, place: &ModelPlace, info: &ModelInfo, away: f64, changed: bool) -> bool {
        let Some(rig) = &info.rig else { return false };
        let is_near = away <= f64::from(place.reach.max(1.0)) * MOVES;
        match &mut self.animator {
            Some((animator, at)) if !changed => {
                // back in time: another drive was loaded
                if !is_near || *at == now || (*at < now && !animator.is_moving(rig, *at)) {
                    return false;
                }
                *at = now;
            }
            own => {
                let movement = self.change.as_ref().map(|change| &change.movement);
                let animator = movement.map(|movement| movement.animator(rig));
                *own = Some((animator.unwrap_or_else(|| Movement::default().animator(rig)), now));
            }
        }
        true
    }
}

fn hidden(submodel: SubmodelId, hidden: bool) -> SubmodelState {
    SubmodelState {
        submodel: submodel.index() as u32,
        visible: Some(!hidden),
        ..SubmodelState::default()
    }
}

fn children(info: &ModelInfo, of: SubmodelId) -> impl Iterator<Item = SubmodelId> {
    info.tree
        .get(of)
        .into_iter()
        .flat_map(|submodel| submodel.children().iter().copied())
}

/// The parts for the other seasons are hidden.
fn seasons(info: &ModelInfo, season: Season, states: &mut Vec<SubmodelState>) {
    let order = [Season::Winter, Season::Spring, Season::Summer, Season::Autumn];
    for (part, of) in info.seasons.iter().zip(order) {
        if let Some(submodel) = part {
            states.push(SubmodelState {
                submodel: *submodel,
                visible: Some(of == season),
                ..SubmodelState::default()
            });
        }
    }
}

/// The letters of the displays: each is the whole model with everything hidden but the letter, moved to its place in the row.
fn letters(place: &ModelPlace, info: &ModelInfo, text: Option<&str>) -> Vec<(DMat4, Vec<SubmodelState>)> {
    let mut all = Vec::new();
    // the star which marks a text isn't a part of it; the display then leaves out the first letter
    let Some(text) = text.map(|text| text.strip_prefix('*').unwrap_or(text)) else {
        return all;
    };
    let rest = info.tree.rest_transforms();
    for display in &info.displays {
        if !info
            .tree
            .get(*display)
            .is_some_and(|submodel| submodel.kind == Kind::Text)
        {
            continue;
        }
        let Some(at) = rest.get(display.index()).filter(|at| at.determinant() != 0.0) else {
            continue;
        };
        let mut row = Mat4::IDENTITY;
        for letter in info.tree.letters(*display, text).into_iter().take(LETTERS) {
            let moved = (*at * row * at.inverse()).as_dmat4();
            all.push((place.transform * moved, only(info, letter)));
            if let Some(submodel) = info.tree.get(letter) {
                row *= submodel.transform;
            }
        }
    }
    all
}

/// Hides everything but a submodel and what hangs on it.
fn only(info: &ModelInfo, shown: SubmodelId) -> Vec<SubmodelState> {
    let mut above = HashSet::from([shown]);
    let mut at = info.tree.get(shown).and_then(|submodel| submodel.parent());
    while let Some(id) = at {
        above.insert(id);
        at = info.tree.get(id).and_then(|submodel| submodel.parent());
    }
    let beside = info.tree.iter().filter(|(id, submodel)| {
        let hangs_on_the_way = submodel
            .parent()
            .is_none_or(|parent| parent != shown && above.contains(&parent));
        hangs_on_the_way && !above.contains(id)
    });
    let mut states: Vec<_> = beside.map(|(id, _)| hidden(id, true)).collect();
    states.push(hidden(shown, false));
    states
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_model::{Model, Submodel};

    fn moved(name: &str, kind: Kind, x: f32, y: f32) -> Submodel {
        let mut submodel = Submodel::new(name, kind);
        submodel.transform = Mat4::from_translation(rsz_core::glam::Vec3::new(x, y, 0.0));
        submodel
    }

    fn display() -> ModelInfo {
        let mut model = Model::default();
        let root = model.add(None, Submodel::new("board", Kind::Group));
        let text = model.add(Some(root), moved("text", Kind::Text, 0.0, 2.0));
        for (name, width) in [("a", 1.0), ("b", 2.0)] {
            model.add(Some(text), moved(name, Kind::Group, width, 0.0));
        }
        ModelInfo::of(&model)
    }

    fn place() -> ModelPlace {
        ModelPlace {
            name: None,
            path: None,
            folder: "".into(),
            skin: None,
            text: Some("*-ab".into()),
            transform: DMat4::from_translation(DVec3::new(100.0, 0.0, 0.0)),
            nearest: 0.0,
            farthest: f32::INFINITY,
            lights: Arc::from([]),
            colours: Arc::from([]),
            gradual: true,
            terrain: false,
            reach: 0.0,
        }
    }

    #[test]
    fn a_row_of_letters_goes_on_by_the_width_of_each() {
        let info = display();
        let row = letters(&place(), &info, Some("*-ab"));
        let at: Vec<f64> = row.iter().map(|letter| letter.0.w_axis.x).collect();
        assert_eq!(at, [100.0, 101.0]);
        // the second letter hides the first one and shows itself
        let hidden: Vec<_> = row[1]
            .1
            .iter()
            .map(|state| (state.submodel, state.visible))
            .collect();
        assert_eq!(hidden, [(2, Some(false)), (3, Some(true))]);
    }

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

    #[test]
    fn a_season_shows_its_own_part() {
        let mut model = Model::default();
        for name in ["winter_variant", "summer_variant"] {
            model.add(None, Submodel::new(name, Kind::Group));
        }
        let mut states = Vec::new();
        seasons(&ModelInfo::of(&model), Season::Winter, &mut states);
        let shown: Vec<_> = states
            .iter()
            .map(|state| (state.submodel, state.visible))
            .collect();
        assert_eq!(shown, [(0, Some(true)), (1, Some(false))]);
    }
}
