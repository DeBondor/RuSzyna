// SPDX-License-Identifier: MPL-2.0
//! What there is to walk on and against around a place: the ground, the tracks and the models of the scenery, cut into squares which come
//! and go with the people.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rsz_core::InstanceId;
use rsz_core::glam::{DVec2, DVec3, Vec3};
use rsz_model::eu07m::Rigged;
use rsz_model::{
    Animation, Conditions, LoadOptions, Material, MaterialFile, MaterialName, Passes, TEXTURE_EXTENSIONS,
    material_name, search_paths,
};
use rsz_text::Diagnostics;
use rsz_track::Network;
use rsz_track::mesh::{Mesher, RailProfile, TextureInfo};
use rsz_vfs::Vfs;
use rsz_walk::ground::GroundChunk;
use rsz_walk::mesh::{Surface, Triangle};

use super::ground::GroundStore;
use super::places::Places;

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

#[derive(Default)]
struct Shelf {
    solids: HashMap<Arc<str>, Solid>,
    order: VecDeque<Arc<str>>,
    triangles: usize,
}

/// Makes the squares. Shared by all threads.
pub struct Footing {
    files: Vfs,
    grid: HashMap<Cell, Vec<InstanceId>>,
    shelf: Mutex<Shelf>,
    holes: Mutex<HashMap<String, bool>>,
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
    /// Of the models of a scenery.
    pub fn new(files: Vfs, places: &Places) -> Self {
        let mut grid: HashMap<Cell, Vec<InstanceId>> = HashMap::new();
        for (number, model) in places.models.iter().enumerate() {
            let place = model.transform.w_axis.truncate();
            // what is only seen from afar isn't there for who stands before it
            if model.path.is_some() && place.is_finite() && model.nearest <= 0.0 {
                let cell = ((place.x / SORT).floor() as i32, (place.z / SORT).floor() as i32);
                grid.entry(cell).or_default().push(InstanceId::from(number));
            }
        }
        Self {
            files,
            grid,
            shelf: Mutex::default(),
            holes: Mutex::default(),
        }
    }

    fn models_near(&self, low: DVec2, high: DVec2) -> impl Iterator<Item = InstanceId> + '_ {
        let cell = |value: f64| (value / SORT).floor() as i32;
        let (x0, x1) = (cell(low.x - MODEL_REACH), cell(high.x + MODEL_REACH));
        let (z0, z1) = (cell(low.y - MODEL_REACH), cell(high.y + MODEL_REACH));
        (x0..=x1)
            .flat_map(move |x| (z0..=z1).map(move |z| (x, z)))
            .filter_map(|cell| self.grid.get(&cell))
            .flatten()
            .copied()
    }

    /// Puts a square together. Takes some milliseconds, and longer when models have to be read.
    pub fn build(&self, cell: Cell, ground: &GroundStore, network: &Network, places: &Places) -> GroundChunk {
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
        add_tracks(network, &mut builder);
        for id in self.models_near(low, high) {
            let Some(place) = places.models.get(id.index()) else {
                continue;
            };
            let Some(path) = &place.path else { continue };
            for triangle in self.solid(path, &place.folder).iter() {
                builder.add(triangle.map(|point| place.transform.transform_point3(point.as_dvec3())));
            }
        }
        GroundChunk::new(origin, builder.triangles)
    }

    /// The triangles of a model one can stand on or bump into.
    fn solid(&self, path: &Arc<str>, folder: &str) -> Solid {
        if let Some(known) = lock(&self.shelf).solids.get(path) {
            return Arc::clone(known);
        }
        let solid = Arc::new(self.read_solid(path, folder));
        let mut shelf = lock(&self.shelf);
        if shelf
            .solids
            .insert(Arc::clone(path), Arc::clone(&solid))
            .is_none()
        {
            shelf.order.push_back(Arc::clone(path));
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

    fn read_solid(&self, path: &str, folder: &str) -> Vec<[Vec3; 3]> {
        let faults = Diagnostics::default();
        let model = match Rigged::load(&self.files, path, &LoadOptions::scenery(), &faults) {
            Ok(rigged) => rigged.model,
            Err(error) => {
                tracing::warn!("{error}");
                return Vec::new();
            }
        };
        let parts = model.parts(|submodel| {
            submodel.visible
                && submodel.drawn_at(0.0)
                && submodel.passes != Passes::Translucent
                && !matches!(submodel.animation, Animation::Billboard)
        });
        let mut triangles = Vec::new();
        for part in parts {
            let is_seen_through = match part.surface() {
                rsz_model::Surface::Material(name) => self.has_holes(folder, name),
                _ => false,
            };
            if !is_seen_through {
                triangles.extend(part.triangles());
            }
        }
        if triangles.len() > MOST_TRIANGLES {
            tracing::debug!(path, "too many triangles to walk on");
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

fn add_tracks(network: &Network, builder: &mut Builder) {
    let tracks = network.near(builder.origin, SIDE);
    if tracks.is_empty() {
        return;
    }
    let info = |_: &str| TextureInfo::default();
    let mesher = Mesher::new(network, &info);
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
