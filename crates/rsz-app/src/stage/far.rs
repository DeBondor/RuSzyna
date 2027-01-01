// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/farterrain.cpp, rendering/common/scenewalk.cpp (renderFarTerrain,
// leftOutSections)
//! The ground from where the near one ends up to the horizon, if the player wants it.
//!
//! Its heights are made on a thread of their own once the scenery is there: the first time that reads the ground, later it opens a file.
//! Which tiles are drawn is worked out when the camera has moved some metres, when a square of near ground came or went and when a tile
//! arrived, for all directions: a look around costs nothing and nothing appears late. The renderer leaves out what isn't in the view.
//!
//! Near ground is made of triangles which may reach out of their squares, or not reach their ends. So the far ground also lies under the
//! outermost squares of the near one, behind everything, and a gap between the two shows it.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Instant;

use rsz_core::glam::DVec3;
use rsz_render::MaterialId;
use rsz_render::nature::{FarGround, FarPart, FarPoint, FarTile, GroundLayer, MOST_FAR_PARTS};
use rsz_scenery::far::{FarCache, FarSettings, FarTask, FarTerrain, Walk};
use rsz_scenery::heights::{DrawnSections, FINEST_LEVEL, HeightsFile};
use rsz_scenery::planet::TileId;
use rsz_scenery::{CELL, Sources};
use rsz_vfs::UserDir;

use super::{Answer, Kept, SLACK, Stage};
use crate::content::Content;
use crate::stage::land::Plot;

/// The folder of the heights in that of what is kept.
const FOLDER: &str = "far";
/// The size a texture repeats at which says none, metres.
const USUAL_SIZE: f32 = 8.0;
/// What is drawn is worked out anew after so many metres.
const STEP: f64 = 20.0;
/// Tiles which are made at a time.
const MADE_AT_A_TIME: usize = 16;
/// Tiles which go to the card with a picture: about 300 kB each.
const TAKEN_AT_A_TIME: usize = 2;
/// Squares around those of the near ground whose tiles are made ahead of time.
const AHEAD: f64 = 2.0 * CELL;
/// The squares of near ground are looked through with every so many-th picture.
const LOOKS: u32 = 4;
/// A square of heights is on the card so many looks after it was made.
const SETTLED: u8 = 2;
/// Far tiles are made after everything near, metres.
pub const RANK: f32 = 20_000.0;

/// How a material of the scenery lies on far ground.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lies {
    layer: GroundLayer,
    of_heights: bool,
}

/// The materials of the ground by their names in the scenery, for the threads.
#[derive(Debug, Default)]
pub struct Soil(HashMap<String, Lies>);

impl Soil {
    /// Those of a scenery. `materials` are those of the surfaces of the ground, by their numbers.
    fn new(content: &Content, materials: &[MaterialId]) -> Self {
        let mut named = HashMap::new();
        for heights in &content.ground.heights {
            for (number, layer) in heights.map.manifest().layers.iter().enumerate() {
                let Some(material) = materials.get(heights.first as usize + number) else {
                    continue;
                };
                let layer_of = GroundLayer {
                    material: *material,
                    size: layer.size.filter(|size| *size > 0.0).unwrap_or(USUAL_SIZE),
                    rotation: layer.rotation,
                };
                named.entry(layer.material.to_lowercase()).or_insert(Lies {
                    layer: layer_of,
                    of_heights: true,
                });
            }
        }
        for (surface, material) in content.ground.surfaces.iter().zip(materials) {
            if let Some(name) = &surface.material {
                named.entry(name.to_lowercase()).or_insert(Lies {
                    layer: GroundLayer {
                        material: *material,
                        size: USUAL_SIZE,
                        rotation: 0.0,
                    },
                    of_heights: false,
                });
            }
        }
        Self(named)
    }

    fn of(&self, name: &str) -> Option<&Lies> {
        self.0.get(name.to_lowercase().as_str())
    }
}

/// A tile as it came from a thread.
pub struct Made {
    /// For the book of what there is. Its meshes are gone.
    tile: rsz_scenery::far::FarTile,
    ground: Option<Arc<FarGround>>,
}

/// Makes a tile ready for the card, on any thread.
pub fn make(task: &FarTask, soil: &Soil) -> Made {
    let mut tile = task.run(&|name| soil.of(name).is_some());
    let ground = ground_of(&mut tile, soil);
    Made {
        ground: ground.map(Arc::new),
        tile,
    }
}

/// Takes the meshes and the paint out of a tile. Nothing for one without anything to draw.
fn ground_of(tile: &mut rsz_scenery::far::FarTile, soil: &Soil) -> Option<FarGround> {
    let origin = tile.pieces.first()?.mesh.origin;
    let lies: Vec<&Lies> = tile.materials.iter().filter_map(|name| soil.of(name)).collect();
    let (mut points, mut indices, mut parts) = (Vec::new(), Vec::new(), Vec::new());
    for piece in tile.pieces.iter_mut().take(MOST_FAR_PARTS) {
        let (first, begin) = (points.len() as u32, indices.len() as u32);
        // all pieces of a tile have one origin
        let mesh = std::mem::take(&mut piece.mesh);
        points.extend(
            mesh.vertices
                .iter()
                .map(|vertex| FarPoint::new(vertex.position, vertex.normal)),
        );
        indices.extend(mesh.indices.iter().map(|index| first + index));
        // the box stays, for who asks where the piece is
        (piece.mesh.low, piece.mesh.high, piece.mesh.origin) = (mesh.low, mesh.high, mesh.origin);
        parts.push(FarPart {
            indices: begin..indices.len() as u32,
            centre: piece.centre(),
            radius: piece.radius() as f32,
        });
    }
    Some(FarGround {
        origin,
        corner: tile.corner,
        side: tile.side,
        points,
        indices,
        parts,
        of_heights: lies.iter().filter(|lies| lies.of_heights).count() * 2 > lies.len(),
        layers: lies.iter().map(|lies| lies.layer).collect(),
        paint_side: tile.paint_side,
        weights: std::mem::take(&mut tile.weights),
    })
}

/// Which squares of near ground there are, and which of them are drawn.
#[derive(Debug, Default)]
struct Near {
    /// Those with ground in them.
    with_ground: HashSet<Plot>,
    drawn: HashSet<Plot>,
    /// How long those of heights have been there.
    settled: HashMap<Plot, u8>,
}

impl Near {
    /// Whether all there is of near ground in a square is drawn.
    fn is_whole(&self, plot: Plot) -> bool {
        self.drawn.contains(&plot) || !self.with_ground.contains(&plot)
    }

    /// The same for the squares around it, so many on each side.
    fn is_inside(&self, (x, z): Plot, ring: i32) -> bool {
        (-ring..=ring).all(|i| (-ring..=ring).all(|k| self.is_whole((x + i, z + k))))
    }

    /// The squares up to a distance, without those well inside of the near ground.
    fn sections(&self, eye: DVec3, distance: f64, ring: i32) -> DrawnSections {
        let mut sections = DrawnSections::around(eye, distance);
        let (low, high) = (sections.low() / CELL, sections.high() / CELL);
        for x in low.x.round() as i32..high.x.round() as i32 {
            for z in low.y.round() as i32..high.y.round() as i32 {
                if self.is_inside((x, z), ring) {
                    sections.mark_square((x, z));
                }
            }
        }
        sections
    }
}

/// The heights, and what is made of them.
struct Land {
    terrain: FarTerrain,
    /// The tiles which were made, with a number for each time.
    made: HashMap<TileId, (u32, Arc<FarGround>)>,
    /// Those which are still to be taken over.
    arrived: VecDeque<Made>,
    count: u32,
    /// So many are made now.
    on_the_way: usize,
    /// The place and the near ground what is drawn was worked out for.
    walked: Option<(DVec3, f64)>,
    near: HashSet<Plot>,
}

/// The heights on their way.
struct Coming {
    answer: Receiver<Option<Arc<HeightsFile>>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Coming {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
enum State {
    /// Nobody wants it.
    #[default]
    Off,
    /// The heights are made or read.
    Coming(Coming),
    There(Box<Land>),
    /// The scenery has none.
    Nothing,
}

/// The far ground of a scenery.
#[derive(Default)]
pub struct Far {
    state: State,
    soil: Arc<Soil>,
    near: Near,
    /// Pictures until the near ground is looked through again.
    rest: u32,
    tiles: Vec<FarTile>,
}

/// Where the near ground is, for [`Far::update`].
pub struct Around<'a> {
    /// The camera.
    pub eye: DVec3,
    /// How far near ground is drawn at most, metres.
    pub reach: f64,
    /// Whether the triangles of a square are all on the card.
    pub is_drawn: &'a dyn Fn(Plot) -> bool,
    /// Whether the heights of a square are made.
    pub has_heights: &'a dyn Fn(Plot) -> bool,
}

/// Makes or opens the heights of a scenery on a thread.
fn prepare(content: &Arc<Content>, kept: UserDir) -> Option<Coming> {
    let (sender, answer) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let (content, stopped) = (Arc::clone(content), Arc::clone(&stop));
    let work = move || {
        let start = Instant::now();
        let go_on = |_| {
            if stopped.load(Ordering::Relaxed) {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        let settings = FarSettings {
            enabled: true,
            ..FarSettings::default()
        };
        let sources = Sources::of_vfs(&content.files);
        let heights = kept
            .subfolder(FOLDER)
            .map_err(|error| error.to_string())
            .and_then(|folder| {
                FarCache::new(&folder, &content.files, settings)
                    .prepare(&sources, &content.scenery, &mut { go_on })
                    .map_err(|error| error.to_string())
            });
        let heights = heights.unwrap_or_else(|error| {
            if !stopped.load(Ordering::Relaxed) {
                tracing::warn!("there is no far ground: {error}");
            }
            None
        });
        tracing::info!(
            there = heights.is_some(),
            "the heights of the far ground took {:.2} s",
            start.elapsed().as_secs_f64()
        );
        // who doesn't wait any more needs none
        let _ = sender.send(heights);
    };
    match std::thread::Builder::new().name("rsz-far".into()).spawn(work) {
        Ok(_) => Some(Coming { answer, stop }),
        Err(error) => {
            tracing::warn!(%error, "no thread for the far ground");
            None
        }
    }
}

impl Far {
    /// Turns it on or off. `materials` are those of the surfaces of the ground. Heights are kept in `kept`; without such a folder there is none.
    pub fn want(
        &mut self,
        wanted: bool,
        content: &Arc<Content>,
        materials: &[MaterialId],
        kept: Option<&UserDir>,
    ) {
        match (&self.state, wanted) {
            (State::Off, true) => {
                let heights = content.ground.heights.iter();
                let squares = heights.flat_map(|heights| heights.squares().into_keys());
                self.near.with_ground = content.ground.squares().chain(squares).collect();
                self.soil = Arc::new(Soil::new(content, materials));
                let coming = kept.cloned().and_then(|kept| prepare(content, kept));
                self.state = coming.map_or(State::Nothing, State::Coming);
            }
            (State::Off, false) | (_, true) => {}
            (_, false) => *self = Self::default(),
        }
    }

    /// Whether the heights are still made, or a tile of them.
    pub fn is_coming(&self) -> bool {
        match &self.state {
            State::Coming(_) => true,
            State::There(land) => land.on_the_way > 0 || !land.arrived.is_empty() || land.walked.is_none(),
            State::Off | State::Nothing => false,
        }
    }

    /// Whether there is anything to do for a picture.
    pub fn is_awake(&self) -> bool {
        matches!(self.state, State::Coming(_) | State::There(_))
    }

    /// The tiles which are on the card or go there, for the renderer.
    pub fn tiles(&self) -> &[FarTile] {
        &self.tiles
    }

    /// What the threads need.
    pub fn soil(&self) -> &Arc<Soil> {
        &self.soil
    }

    /// A tile was made.
    pub fn put(&mut self, made: Made) {
        if let State::There(land) = &mut self.state {
            land.on_the_way = land.on_the_way.saturating_sub(1);
            land.arrived.push_back(made);
        }
    }

    /// Brings it to a place. Returns what is to be made. `patient` takes over all that has arrived.
    pub fn update(&mut self, around: &Around<'_>, patient: bool) -> Vec<FarTask> {
        if let State::Coming(coming) = &self.state {
            self.state = match coming.answer.try_recv() {
                Ok(Some(heights)) => State::There(Box::new(Land::new(heights))),
                Ok(None) | Err(TryRecvError::Disconnected) => State::Nothing,
                Err(TryRecvError::Empty) => return Vec::new(),
            };
        }
        let State::There(land) = &mut self.state else {
            return Vec::new();
        };
        self.rest = self.rest.checked_sub(1).unwrap_or(LOOKS - 1);
        if self.rest == 0 || patient {
            self.near.look(around);
        }
        let most = if patient { usize::MAX } else { TAKEN_AT_A_TIME };
        let is_new = land.take(most);
        let is_old = land.walked.is_none_or(|(from, reach)| {
            from.distance(around.eye) > STEP || reach.to_bits() != around.reach.to_bits()
        });
        if !(is_new || is_old || land.near != self.near.drawn) {
            return Vec::new();
        }
        let (walk, tasks) = land.walk(around, &self.near);
        land.show(&walk, &self.near, &mut self.tiles);
        tasks
    }
}

impl Near {
    /// Finds out which squares are drawn now.
    fn look(&mut self, around: &Around<'_>) {
        let Self {
            with_ground,
            drawn,
            settled,
        } = self;
        drawn.clear();
        let reach = (around.reach / CELL).ceil() as i32;
        let middle = (
            (around.eye.x / CELL).floor() as i32,
            (around.eye.z / CELL).floor() as i32,
        );
        for x in middle.0 - reach..=middle.0 + reach {
            for z in middle.1 - reach..=middle.1 + reach {
                let plot = (x, z);
                if !with_ground.contains(&plot) {
                    continue;
                }
                let age = settled.entry(plot).or_default();
                let is_made = (around.has_heights)(plot) && (around.is_drawn)(plot);
                *age = if is_made { age.saturating_add(1) } else { 0 };
                if *age >= SETTLED {
                    drawn.insert(plot);
                }
            }
        }
        settled.retain(|plot, _| (plot.0 - middle.0).abs() <= reach && (plot.1 - middle.1).abs() <= reach);
    }
}

impl Land {
    fn new(heights: Arc<HeightsFile>) -> Self {
        Self {
            terrain: FarTerrain::new(heights),
            made: HashMap::new(),
            arrived: VecDeque::new(),
            count: 0,
            on_the_way: 0,
            walked: None,
            near: HashSet::new(),
        }
    }

    /// Takes over some of what arrived. Says whether there was any.
    fn take(&mut self, most: usize) -> bool {
        let count = most.min(self.arrived.len());
        for made in self.arrived.drain(..count) {
            if let Some(fault) = &made.tile.fault {
                tracing::warn!("a tile of the far ground can't be read: {fault}");
            }
            if !self.terrain.take(&made.tile) {
                continue;
            }
            self.count += 1;
            match made.ground {
                Some(ground) => drop(self.made.insert(made.tile.id, (self.count, ground))),
                None => drop(self.made.remove(&made.tile.id)),
            }
        }
        count > 0
    }

    /// Works out what is drawn, and what is to be made for it and for the next places.
    fn walk(&mut self, around: &Around<'_>, near: &Near) -> (Walk, Vec<FarTask>) {
        let everywhere = |_, _| true;
        let walk = self.terrain.walk(
            around.eye,
            &near.sections(around.eye, around.reach, 1),
            &everywhere,
        );
        // as it will be a square farther on
        let ahead = self.terrain.walk(
            around.eye,
            &near.sections(around.eye, around.reach + AHEAD, 2),
            &everywhere,
        );
        let mut wanted = walk.clone();
        wanted.join(&ahead);
        let tasks = self
            .terrain
            .plan(&wanted, MADE_AT_A_TIME.saturating_sub(self.on_the_way));
        self.on_the_way += tasks.len();
        for tile in self.terrain.let_go() {
            self.made.remove(&tile);
        }
        self.walked = Some((around.eye, around.reach));
        self.near.clone_from(&near.drawn);
        (walk, tasks)
    }

    /// Lists the tiles for the renderer.
    fn show(&self, walk: &Walk, near: &Near, tiles: &mut Vec<FarTile>) {
        let mut shown: HashMap<TileId, (u32, u32)> = HashMap::new();
        for piece in &walk.pieces {
            let Some(part) = self
                .made
                .get(&piece.tile)
                .and_then(|(_, ground)| ground.parts.get(piece.number))
            else {
                continue;
            };
            let bit = 1 << piece.number;
            let plot = crate::content::ground::square_of(part.centre);
            let (seen, under) = shown.entry(piece.tile).or_default();
            *seen |= bit;
            // a coarser tile reaches over many squares, and is never where near ground is
            if piece.tile.level() == FINEST_LEVEL && near.is_whole(plot) {
                *under |= bit;
            }
        }
        tiles.clear();
        tiles.extend(self.made.iter().map(|(id, (version, ground))| {
            let (shown, under) = shown.get(id).copied().unwrap_or_default();
            FarTile {
                id: id.raw(),
                version: *version,
                ground: Arc::clone(ground),
                shown,
                under,
            }
        }));
        tiles.sort_by_key(|tile| tile.id);
    }
}

impl Stage {
    /// Whether far ground is still on its way, for who waits until everything is there.
    pub fn waits_for_far_ground(&self) -> bool {
        self.far.is_coming()
    }

    /// Turns the far ground on or off, as the player wants it.
    pub(super) fn want_far(&mut self) {
        let (content, materials) = (Arc::clone(&self.content), Arc::clone(&self.ground_materials));
        self.far
            .want(self.reach.far, &content, &materials, self.form_cache.as_ref());
    }

    /// Brings the far ground to where the near one is now.
    pub(super) fn keep_far(&mut self, renderer: &rsz_render::Renderer, eye: DVec3, patient: bool) {
        let (ground, growth) = (&self.ground, &self.growth);
        let is_drawn = |plot: Plot| match ground.get(&plot) {
            Some(Kept::There(square)) => square
                .parts
                .iter()
                .all(|(model, .., section)| section.is_none() || renderer.resources.is_whole(*model)),
            Some(Kept::Asked) => false,
            // one of heights alone
            None => growth.has_heights(plot),
        };
        let around = Around {
            eye,
            reach: self.reach.ground * SLACK,
            is_drawn: &is_drawn,
            has_heights: &|plot| !growth.waits_for(plot),
        };
        let tasks = self.far.update(&around, patient);
        for (number, task) in tasks.into_iter().enumerate() {
            let soil = Arc::clone(self.far.soil());
            self.jobs.give(RANK + number as f32, move || {
                Some(Answer::Far(Box::new(make(&task, &soil))))
            });
        }
    }
}

#[cfg(test)]
#[path = "far_tests.rs"]
mod tests;
