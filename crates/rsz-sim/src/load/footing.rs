// SPDX-License-Identifier: MPL-2.0
//! What there is to walk on and against around a place: the ground, the tracks and the models of the scenery, cut into squares which come
//! and go with the people. The models which events hide or move, as the barriers of a crossing, aren't in the squares: each is a piece by
//! itself, made anew when it changes.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use rsz_core::InstanceId;
use rsz_core::glam::{DVec2, DVec3, Vec3};
use rsz_events::Program;
use rsz_model::eu07m::Rigged;
use rsz_model::{
    Animation, Conditions, LoadOptions, Material, MaterialFile, MaterialName, Model, Motion, Part, Passes,
    Submodel, SubmodelId, Surroundings, TEXTURE_EXTENSIONS, material_name, search_paths,
};
use rsz_scenery::Name;
use rsz_text::Diagnostics;
use rsz_track::mesh::{Mesher, RailProfile, TextureInfo};
use rsz_track::sweep::{Sweep, Sweeps};
use rsz_track::{Described, Network};
use rsz_vfs::Vfs;
use rsz_walk::ground::GroundChunk;
use rsz_walk::mesh::{Surface, Triangle};

use super::ground::GroundStore;
use super::places::{Models, Places, material_folder, model_file};
use crate::objects::{ObjectState, PartPose};

/// The side of a square \[m\].
pub const SIDE: f64 = 80.0;
/// Models farther from a square than this aren't looked at \[m\]. Most reach less far.
const MODEL_REACH: f64 = 90.0;
/// The side of the squares the models are sorted into \[m\].
const SORT: f64 = 100.0;
/// Models with more triangles than this are for looking at only.
const MOST_TRIANGLES: usize = 600_000;
/// Triangles of models kept for the next square, by how many there are.
const KEPT: usize = 2_000_000;
/// What is laid along a curve farther from a square than this isn't looked at \[m\].
const SWEEP_REACH: f64 = 40.0;
/// Triangles of what is laid along curves kept for the next square.
const KEPT_SWEPT: usize = 300_000;
/// The side of the small picture holes are looked for in, pixels.
const SMALL: u32 = 32;

/// A square, by its number to the west and to the north.
pub type Cell = (i32, i32);

/// The square a place is in.
pub fn cell_of(place: DVec3) -> Cell {
    ((place.x / SIDE).floor() as i32, (place.z / SIDE).floor() as i32)
}

/// The number of a square for the walkers.
pub fn chunk_id(cell: Cell) -> u64 {
    (u64::from(cell.0 as u32) << 32) | u64::from(cell.1 as u32)
}

/// The number of a model by itself for the walkers. No square has it: that would be the one farthest to the west there can be.
pub fn thing_id(model: InstanceId) -> u64 {
    chunk_id((i32::MIN, 0)) | u64::from(model.0)
}

/// The squares within a distance of a place.
pub fn cells_near(place: DVec3, distance: f64) -> impl Iterator<Item = Cell> {
    let reach = DVec3::new(distance, 0.0, distance);
    let (first, last) = (cell_of(place - reach), cell_of(place + reach));
    let near = move |(x, z): &Cell| {
        let low = DVec2::new(f64::from(*x), f64::from(*z)) * SIDE;
        let point = DVec2::new(place.x, place.z);
        point.distance(point.clamp(low, low + DVec2::splat(SIDE))) <= distance
    };
    (first.0..=last.0)
        .flat_map(move |x| (first.1..=last.1).map(move |z| (x, z)))
        .filter(near)
}

/// The triangles of a model, in its frame.
type Solid = Arc<Vec<[Vec3; 3]>>;
type SolidKey = (Arc<str>, Option<Name>);
/// The triangles of something laid along a curve, in the world.
type Laid = Arc<Vec<[DVec3; 3]>>;

#[derive(Default)]
struct Shelf {
    solids: HashMap<SolidKey, Solid>,
    order: VecDeque<SolidKey>,
    triangles: usize,
}

/// How a model which events hide or move is now, as far as one can bump into it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stance {
    /// It isn't seen, so it isn't there.
    hidden: bool,
    /// Its submodels which aren't as at first.
    parts: Vec<PartPose>,
}

impl Stance {
    /// That of a model in this state; as the scenery has it for none.
    pub fn of(state: Option<&ObjectState>) -> Self {
        state.map_or_else(Self::default, |state| Self {
            hidden: state.visible == Some(false),
            parts: state.parts.clone(),
        })
    }

    /// Whether it is still the one of this state.
    pub fn is_of(&self, state: Option<&ObjectState>) -> bool {
        match state {
            Some(state) => {
                self.hidden == (state.visible == Some(false))
                    && self.parts.len() == state.parts.len()
                    && self.parts.iter().zip(&state.parts).all(|(own, now)| {
                        // nobody runs into what moves, wherever it is just then
                        own == now || (own.moving && now.moving && own.submodel == now.submodel)
                    })
            }
            None => *self == Self::default(),
        }
    }
}

/// Makes the squares. Shared by all threads.
pub struct Footing {
    files: Vfs,
    grid: HashMap<Cell, Vec<InstanceId>>,
    /// The models which events hide or move, in squares of the same size.
    things: HashMap<Cell, Vec<InstanceId>>,
    changing: Arc<HashSet<InstanceId>>,
    /// The submodels events move, by the files of the models.
    moved: HashMap<Arc<str>, HashSet<Name>>,
    /// The files of the models which events hide or move, as they were read.
    models: Mutex<HashMap<Arc<str>, Option<Arc<Model>>>>,
    shelf: Mutex<Shelf>,
    holes: Mutex<HashMap<String, bool>>,
    /// The textures of the ballast of all tracks, found once: that looks at every track.
    ballast: OnceLock<Arc<[Option<Name>]>>,
    /// What is laid along curves.
    sweeps: Sweeps,
    /// The triangles of some of these, by their numbers, the last used last, and the models they are made of.
    swept: Mutex<Vec<(usize, Laid)>>,
    laid: Mutex<HashMap<String, Option<Arc<Model>>>>,
}

impl std::fmt::Debug for Footing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Footing")
            .field("cells", &self.grid.len())
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The triangles of a square put together.
struct Builder {
    low: DVec2,
    high: DVec2,
    origin: DVec3,
    triangles: Vec<Triangle>,
}

impl Builder {
    fn add(&mut self, triangle: [DVec3; 3]) {
        let least = triangle[0].min(triangle[1]).min(triangle[2]);
        let most = triangle[0].max(triangle[1]).max(triangle[2]);
        let is_outside =
            most.x < self.low.x || least.x > self.high.x || most.z < self.low.y || least.z > self.high.y;
        if is_outside || !least.is_finite() || !most.is_finite() {
            return;
        }
        let corners = triangle.map(|point| point - self.origin);
        self.triangles.push(Triangle::new(corners, Surface::Floor));
    }
}

impl Footing {
    /// Of the models of a scenery, some of which its events hide or move.
    pub fn new(files: Vfs, places: &Places, program: &Program) -> Self {
        let mut changing: HashSet<InstanceId> = program.hidden_models().collect();
        let mut moved: HashMap<Arc<str>, HashSet<Name>> = HashMap::new();
        for (model, submodel) in program.moved_submodels() {
            changing.insert(model);
            if let Some(path) = places
                .models
                .get(model.index())
                .and_then(|place| place.path.as_ref())
            {
                let names = moved.entry(Arc::clone(path)).or_default();
                names.insert(submodel.clone());
            }
        }
        let mut grid: HashMap<Cell, Vec<InstanceId>> = HashMap::new();
        let mut things: HashMap<Cell, Vec<InstanceId>> = HashMap::new();
        for (number, model) in places.models.iter().enumerate() {
            let place = model.transform.w_axis.truncate();
            // what is only seen from afar isn't there for who stands before it
            if model.path.is_some() && place.is_finite() && model.nearest <= 0.0 {
                let cell = ((place.x / SORT).floor() as i32, (place.z / SORT).floor() as i32);
                let id = InstanceId::from(number);
                let list = if changing.contains(&id) {
                    &mut things
                } else {
                    &mut grid
                };
                list.entry(cell).or_default().push(id);
            }
        }
        Self {
            files,
            grid,
            things,
            changing: Arc::new(changing),
            moved,
            models: Mutex::default(),
            shelf: Mutex::default(),
            holes: Mutex::default(),
            ballast: OnceLock::new(),
            sweeps: Sweeps::default(),
            swept: Mutex::default(),
            laid: Mutex::default(),
        }
    }

    /// With what the scenery lays along curves: platforms, walls.
    pub fn with_swept(mut self, sweeps: Sweeps) -> Self {
        self.sweeps = sweeps;
        self
    }

    /// The models which events hide or move: they are in no square.
    pub fn changing(&self) -> &Arc<HashSet<InstanceId>> {
        &self.changing
    }

    /// The models which events hide or move and which may reach within a distance of a place.
    pub fn things_near(&self, place: DVec3, distance: f64) -> impl Iterator<Item = InstanceId> + '_ {
        let (place, reach) = (DVec2::new(place.x, place.z), DVec2::splat(distance));
        near(&self.things, place - reach, place + reach)
    }

    /// A model which events hide or move, as it stands now; nothing when there is nothing to bump into. What moves lets everybody
    /// through: a barrier which comes down on somebody holds them only once it is down, and then they are let out to a side.
    pub fn thing(&self, id: InstanceId, models: &Models, stance: &Stance) -> Option<GroundChunk> {
        if stance.hidden {
            return None;
        }
        let place = models.get(id.index())?;
        let model = self.model_of(place.path.as_ref()?)?;
        let parts: Vec<(SubmodelId, &PartPose)> = stance
            .parts
            .iter()
            .filter_map(|part| Some((model.find(&part.submodel)?, part)))
            .collect();
        let part_of = |id: SubmodelId| parts.iter().find(|(own, _)| *own == id).map(|(_, part)| *part);
        let motion = |id: SubmodelId| match part_of(id) {
            Some(part) => Motion::RotateXyz {
                degrees: part.angles,
                offset: part.shift.as_vec3(),
            },
            None => Motion::None,
        };
        let is_moving = |submodel: &Submodel| {
            let mut moving = parts.iter().filter(|(_, part)| part.moving);
            moving.any(|(id, _)| std::ptr::eq(&model[*id], submodel))
        };
        let pose = model.pose(&Surroundings::default(), motion);
        let keep = |submodel: &Submodel| is_solid(submodel) && !is_moving(submodel);
        let solid = self.triangles_of(
            model.parts_posed(&pose, keep),
            &place.folder,
            place.skin.as_deref(),
        );
        let origin = place.transform.w_axis.truncate();
        let triangles = solid.into_iter().filter_map(|corners| {
            let corners = corners.map(|point| place.transform.transform_point3(point.as_dvec3()) - origin);
            let is_sound = corners.iter().all(|corner| corner.is_finite());
            is_sound.then(|| Triangle::new(corners, Surface::Floor))
        });
        let chunk = GroundChunk::new(origin, triangles.collect());
        (!chunk.mesh().is_empty()).then_some(chunk)
    }

    /// Reads the file of a model which events hide or move, so that nobody waits for it later.
    pub fn prepare(&self, id: InstanceId, models: &Models) {
        if let Some(path) = models.get(id.index()).and_then(|place| place.path.as_ref()) {
            self.model_of(path);
        }
    }

    /// How far a model of the scenery goes from its origin \[m\], read anew. Nothing when it can't be read.
    pub(crate) fn radius_of(&self, path: &str) -> Option<f32> {
        self.read(path).map(|model| model.radius())
    }

    fn model_of(&self, path: &Arc<str>) -> Option<Arc<Model>> {
        if let Some(known) = lock(&self.models).get(path) {
            return known.clone();
        }
        let model = self.read(path).map(|mut model| {
            // the original moves these also when their file doesn't say that they can
            for name in self.moved.get(path).into_iter().flatten() {
                if let Some(id) = model.find(name) {
                    model[id].animated = true;
                }
            }
            Arc::new(model)
        });
        lock(&self.models)
            .entry(Arc::clone(path))
            .or_insert(model)
            .clone()
    }

    /// Puts a square together. Takes some milliseconds, and longer when models have to be read.
    pub fn build(&self, cell: Cell, ground: &GroundStore, network: &Network, models: &Models) -> GroundChunk {
        let low = DVec2::new(f64::from(cell.0), f64::from(cell.1)) * SIDE;
        let high = low + DVec2::splat(SIDE);
        let origin = DVec3::new(low.x + 0.5 * SIDE, 0.0, low.y + 0.5 * SIDE);
        let mut builder = Builder {
            low,
            high,
            origin,
            triangles: Vec::new(),
        };
        ground.near(low, high, |_, triangle| builder.add(triangle));
        add_tracks(network, self.ballast_of(network), &mut builder);
        for (number, sweep) in self.sweeps.all.iter().enumerate() {
            let Some((least, most)) = sweep.what.bounds() else {
                continue;
            };
            let is_apart = most.x + SWEEP_REACH < low.x
                || least.x - SWEEP_REACH > high.x
                || most.z + SWEEP_REACH < low.y
                || least.z - SWEEP_REACH > high.y;
            if !is_apart {
                self.swept_of(number, sweep)
                    .iter()
                    .for_each(|triangle| builder.add(*triangle));
            }
        }
        for id in near(&self.grid, low, high) {
            let Some(place) = models.get(id.index()) else {
                continue;
            };
            let Some(path) = &place.path else { continue };
            for triangle in self.solid(path, &place.folder, place.skin.as_ref()).iter() {
                builder.add(triangle.map(|point| place.transform.transform_point3(point.as_dvec3())));
            }
        }
        GroundChunk::new(origin, builder.triangles)
    }

    /// The triangles of what is laid along a curve one can't see through. A long platform is a part of many squares, so the last ones are kept.
    fn swept_of(&self, number: usize, sweep: &Described<Sweep>) -> Laid {
        {
            let mut kept = lock(&self.swept);
            if let Some(at) = kept.iter().position(|(own, _)| *own == number) {
                let own = kept.remove(at);
                let triangles = Arc::clone(&own.1);
                kept.push(own);
                return triangles;
            }
        }
        let find = |name: &str| {
            if let Some(known) = lock(&self.laid).get(name) {
                return known.clone();
            }
            let model = model_file(&self.files, name).and_then(|path| self.read(&path));
            let model = model.map(|mut model| {
                // a template may lay models of several folders
                let folder = material_folder(name);
                let ids: Vec<SubmodelId> = model.iter().map(|(id, _)| id).collect();
                for id in ids {
                    if let rsz_model::Surface::Material(name) = &mut model[id].surface {
                        *name = format!("{folder}|{name}");
                    }
                }
                Arc::new(model)
            });
            lock(&self.laid).insert(name.to_owned(), model.clone());
            model
        };
        // who draws the scenery tells of its faults
        let shapes = sweep.shapes(&find, &self.files, &Diagnostics::default());
        let solid = shapes.iter().filter(|shape| match &shape.look.surface {
            rsz_model::Surface::Material(whole) => {
                let (folder, name) = whole.split_once('|').unwrap_or(("textures/", whole));
                !self.has_holes(folder, name)
            }
            rsz_model::Surface::Skin(_) => {
                let skin = shape.look.skin.as_deref();
                !skin.is_some_and(|name| self.has_holes("textures/", name))
            }
            rsz_model::Surface::Colour => true,
        });
        let triangles = solid.flat_map(|shape| {
            let corners = shape.vertices.as_chunks::<3>().0.iter();
            corners.map(|corners| corners.map(|corner| corner.position))
        });
        let triangles: Laid = Arc::new(triangles.collect());
        let mut kept = lock(&self.swept);
        kept.push((number, Arc::clone(&triangles)));
        while kept.len() > 1 && kept.iter().map(|(_, own)| own.len()).sum::<usize>() > KEPT_SWEPT {
            kept.remove(0);
        }
        triangles
    }

    /// The textures of the ballast of all tracks as the scenery has them.
    pub(crate) fn ballast_of(&self, network: &Network) -> &Arc<[Option<Name>]> {
        self.ballast
            .get_or_init(|| Mesher::new(network, &|_| TextureInfo::default()).into_ballast())
    }

    /// The triangles of a model one can stand on or bump into.
    fn solid(&self, path: &Arc<str>, folder: &str, skin: Option<&Name>) -> Solid {
        let key = (Arc::clone(path), skin.cloned());
        if let Some(known) = lock(&self.shelf).solids.get(&key) {
            return Arc::clone(known);
        }
        let solid = Arc::new(self.read_solid(path, folder, skin.map(AsRef::as_ref)));
        let mut shelf = lock(&self.shelf);
        if shelf.solids.insert(key.clone(), Arc::clone(&solid)).is_none() {
            shelf.order.push_back(key);
            shelf.triangles += solid.len();
        }
        while shelf.triangles > KEPT && shelf.order.len() > 1 {
            if let Some(oldest) = shelf.order.pop_front()
                && let Some(gone) = shelf.solids.remove(&oldest)
            {
                shelf.triangles -= gone.len();
            }
        }
        solid
    }

    fn read(&self, path: &str) -> Option<Model> {
        match Rigged::load(
            &self.files,
            path,
            &LoadOptions::scenery(),
            &Diagnostics::default(),
        ) {
            Ok(rigged) => Some(rigged.model),
            Err(error) => {
                tracing::warn!("{error}");
                None
            }
        }
    }

    fn read_solid(&self, path: &str, folder: &str, skin: Option<&str>) -> Vec<[Vec3; 3]> {
        let triangles = self
            .read(path)
            .map(|model| self.triangles_of(model.parts(is_solid), folder, skin));
        triangles.unwrap_or_default()
    }

    /// The triangles of the parts of a model one can't see through.
    fn triangles_of(&self, parts: Vec<Part<'_>>, folder: &str, skin: Option<&str>) -> Vec<[Vec3; 3]> {
        let mut triangles = Vec::new();
        for part in parts {
            let is_seen_through = match part.surface() {
                rsz_model::Surface::Material(name) => self.has_holes(folder, name),
                rsz_model::Surface::Skin(_) => skin.is_some_and(|name| self.has_holes(folder, name)),
                rsz_model::Surface::Colour => false,
            };
            if !is_seen_through {
                triangles.extend(part.triangles());
            }
        }
        if triangles.len() > MOST_TRIANGLES {
            tracing::debug!(folder, "a model with too many triangles to walk on");
            return Vec::new();
        }
        triangles
    }

    fn texture(&self, folder: &str, name: &str) -> Option<String> {
        let MaterialName::File(name) = material_name(name) else {
            return None;
        };
        search_paths(folder, &name).iter().find_map(|path| {
            let mut files = TEXTURE_EXTENSIONS.iter().map(|ending| format!("{path}.{ending}"));
            files.find(|file| self.files.find(file).is_some())
        })
    }

    /// Whether one can see through a good part of what a material covers: leaves, wire fences, painted figures.
    fn has_holes(&self, folder: &str, name: &str) -> bool {
        let MaterialName::File(name) = material_name(name) else {
            return false;
        };
        let key = format!("{folder}|{name}");
        if let Some(known) = lock(&self.holes).get(&key) {
            return *known;
        }
        let holes = self.look_for_holes(folder, &name);
        lock(&self.holes).insert(key, holes);
        holes
    }

    fn look_for_holes(&self, folder: &str, name: &str) -> bool {
        let found = MaterialFile::find(&self.files, folder, name, &Diagnostics::default());
        let texture = match found.ok().flatten() {
            Some((path, file)) => {
                let material: Material = file.resolve(&Conditions::default(), None);
                let beside = path.rfind('/').map_or("", |slash| &path[..=slash]);
                let binding = material
                    .texture(0, "diffuse")
                    .or_else(|| material.textures.first());
                binding.and_then(|binding| {
                    let name = binding.names.first()?;
                    self.texture(folder, name).or_else(|| self.texture(beside, name))
                })
            }
            None => self.texture(folder, name),
        };
        let small = texture.and_then(|path| self.files.find(&path)).and_then(|file| {
            rsz_texture::thumbnail_file(&file.disk_path(), SMALL, &rsz_texture::Options::default()).ok()
        });
        small.is_some_and(|image| {
            let texels = image.rgba.as_chunks::<4>().0;
            let clear = texels.iter().filter(|texel| texel[3] < 100).count();
            clear * 6 > texels.len()
        })
    }
}

/// The models of a list which may reach into a box seen from above.
fn near(
    list: &HashMap<Cell, Vec<InstanceId>>,
    low: DVec2,
    high: DVec2,
) -> impl Iterator<Item = InstanceId> + '_ {
    let cell = |value: f64| (value / SORT).floor() as i32;
    let (x0, x1) = (cell(low.x - MODEL_REACH), cell(high.x + MODEL_REACH));
    let (z0, z1) = (cell(low.y - MODEL_REACH), cell(high.y + MODEL_REACH));
    (x0..=x1)
        .flat_map(move |x| (z0..=z1).map(move |z| (x, z)))
        .filter_map(|cell| list.get(&cell))
        .flatten()
        .copied()
}

/// Whether one can stand on a submodel or bump into it, as far as it tells itself.
fn is_solid(submodel: &Submodel) -> bool {
    submodel.visible
        && submodel.drawn_at(0.0)
        && submodel.passes != Passes::Translucent
        && !matches!(submodel.animation, Animation::Billboard)
}

fn add_tracks(network: &Network, ballast: &Arc<[Option<Name>]>, builder: &mut Builder) {
    let tracks = network.near(builder.origin, SIDE);
    if tracks.is_empty() {
        return;
    }
    let info = |_: &str| TextureInfo::default();
    let mesher = Mesher::with_ballast(network, &info, Arc::clone(ballast));
    // the shape of the rails doesn't matter to feet
    let profile = RailProfile::default();
    for id in tracks {
        for piece in mesher.track(id, &profile, builder.origin) {
            for corners in piece.triangles().as_chunks::<3>().0 {
                let points = corners.map(|corner| {
                    let vertex = piece.vertices.get(corner as usize);
                    builder.origin + vertex.map_or(DVec3::NAN, |vertex| vertex.position.as_dvec3())
                });
                builder.add(points);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squares_near_a_place() {
        let near: Vec<Cell> = cells_near(DVec3::new(1.0, 5.0, 40.0), 10.0).collect();
        assert_eq!(near, [(-1, 0), (0, 0)]);
        assert_eq!(cells_near(DVec3::new(40.0, 0.0, 40.0), 10.0).count(), 1);
        // the corner square is farther than the ones beside
        assert_eq!(cells_near(DVec3::new(9.0, 0.0, 9.0), 10.0).count(), 3);
        assert_ne!(chunk_id((0, -1)), chunk_id((-1, 0)));
    }
}
