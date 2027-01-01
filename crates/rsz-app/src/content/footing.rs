// SPDX-License-Identifier: MPL-2.0
//! What there is to walk on and against around a place: the ground, the tracks and the models of the scenery, cut into squares
//! which come and go with the player. Beside the triangles there is a map of what the floor is made of, for the sound of steps.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rsz_core::InstanceId;
use rsz_core::glam::DVec3;
use rsz_track::mesh::{Mesher, Part, RailProfile};
use rsz_walk::ground::GroundChunk;
use rsz_walk::mesh::{Surface, Triangle};

use crate::content::Content;
use crate::content::ground::height_in;
use crate::content::models::{LoadedModel, Purpose, load, solid_triangles};
use crate::content::places::ModelPlace;
use crate::stage::line::swept::spec_of;

/// The side of a square, metres.
pub const SIDE: f64 = 80.0;
/// Models farther from a square than this aren't looked at, metres. Most reach less far.
const MODEL_REACH: f64 = 90.0;
/// The side of the squares the models are sorted into, metres.
const SORT: f64 = 100.0;
/// Heights kept for a square metre.
const LEVELS: usize = 4;
/// Models with more triangles than this are for looking at only.
const MOST_TRIANGLES: usize = 600_000;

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

/// What a floor is made of, as far as one hears it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Floor {
    /// Bare ground.
    #[default]
    Earth,
    /// Grass, leaves.
    Grass,
    /// The bed of a track, gravel.
    Gravel,
    /// Concrete, slabs, asphalt, tiles.
    Stone,
    /// Planks, sleepers.
    Wood,
    /// Sheets, gratings, rails.
    Metal,
}

const WORDS: [(Floor, &[&str]); 5] = [
    (
        Floor::Gravel,
        &[
            "tlucz", "podsyp", "ballast", "zwir", "gravel", "szuter", "kamien", "tluczen", "trackbed",
        ],
    ),
    (
        Floor::Grass,
        &["traw", "grass", "meadow", "forest", "field", "krzak", "zboz"],
    ),
    (
        Floor::Stone,
        &[
            "beton", "concrete", "peron", "platform", "plyt", "asfalt", "asphalt", "bruk", "kostk",
            "chodnik", "road", "droga", "cegl", "brick", "kafel", "tile", "schod",
        ],
    ),
    (
        Floor::Wood,
        &["drew", "wood", "desk", "plank", "podklad", "sleeper"],
    ),
    (
        Floor::Metal,
        &[
            "metal", "stal", "steel", "blach", "rail", "szyn", "krat", "zelaz", "rdza",
        ],
    ),
];

impl Floor {
    /// By the name of a material. The first word found in the name of the file counts.
    pub fn of_material(name: &str) -> Self {
        let name = name.rsplit('/').next().unwrap_or(name).to_lowercase();
        let found = WORDS.iter().flat_map(|(floor, words)| {
            let name = &name;
            words
                .iter()
                .filter_map(move |word| name.find(word).map(|at| (at, usize::MAX - word.len(), *floor)))
        });
        found
            .min_by_key(|(at, short, _)| (*at, *short))
            .map_or(Floor::Earth, |(_, _, floor)| floor)
    }
}

/// What the floors of a square are made of, metre by metre.
#[derive(Clone, Debug)]
pub struct Footing {
    corner: DVec3,
    /// For each square metre the floors over each other, the highest first.
    metres: Vec<[(f32, Floor); LEVELS]>,
}

const METRES: usize = SIDE as usize;
const NOTHING: (f32, Floor) = (f32::NEG_INFINITY, Floor::Earth);

impl Footing {
    fn new(cell: Cell) -> Self {
        Self {
            corner: DVec3::new(f64::from(cell.0) * SIDE, 0.0, f64::from(cell.1) * SIDE),
            metres: vec![[NOTHING; LEVELS]; METRES * METRES],
        }
    }

    /// Notes a triangle, if it can be stood on.
    fn add(&mut self, triangle: &[DVec3; 3], floor: Floor) {
        let across = (triangle[1] - triangle[0]).cross(triangle[2] - triangle[0]);
        if across.y.abs() < 0.5 * across.length() {
            return;
        }
        let low = triangle[0].min(triangle[1]).min(triangle[2]) - self.corner;
        let high = triangle[0].max(triangle[1]).max(triangle[2]) - self.corner;
        let range = |low: f64, high: f64| {
            let clamped = |value: f64| value.clamp(0.0, METRES as f64) as usize;
            clamped((low - 0.5).ceil())..clamped((high - 0.5).floor() + 1.0)
        };
        for x in range(low.x, high.x) {
            for z in range(low.z, high.z) {
                let place = self.corner + DVec3::new(x as f64 + 0.5, 0.0, z as f64 + 0.5);
                let Some(height) = height_in(triangle, place) else {
                    continue;
                };
                let levels = &mut self.metres[x * METRES + z];
                let at = levels.partition_point(|level| f64::from(level.0) > height);
                if at < LEVELS {
                    levels[at..].rotate_right(1);
                    levels[at] = (height as f32, floor);
                }
            }
        }
    }

    /// The floor under feet at a place in the world.
    pub fn floor(&self, feet: DVec3) -> Option<Floor> {
        self.level(feet).map(|level| level.1)
    }

    /// The height of the floor under feet at a place in the world.
    pub fn height(&self, feet: DVec3) -> Option<f64> {
        self.level(feet).map(|level| f64::from(level.0))
    }

    fn level(&self, feet: DVec3) -> Option<(f32, Floor)> {
        let local = feet - self.corner;
        if local.x < 0.0 || local.z < 0.0 {
            return None;
        }
        let levels = self
            .metres
            .get((local.x as usize).checked_mul(METRES)? + (local.z as usize).min(METRES - 1))?;
        // the middle of the metre may lie a little higher on a slope
        let level = levels.iter().find(|level| f64::from(level.0) <= feet.y + 0.35)?;
        (level.0 > f32::NEG_INFINITY).then_some(*level)
    }
}

/// The models of a scenery by where they stand.
#[derive(Debug, Default)]
pub struct ModelGrid(HashMap<Cell, Vec<InstanceId>>);

impl ModelGrid {
    /// Sorts them.
    pub fn new(models: &[ModelPlace]) -> Self {
        let mut grid: HashMap<Cell, Vec<InstanceId>> = HashMap::new();
        for (number, model) in models.iter().enumerate() {
            let place = model.transform.w_axis.truncate();
            if model.path.is_some() && place.is_finite() {
                let cell = ((place.x / SORT).floor() as i32, (place.z / SORT).floor() as i32);
                grid.entry(cell).or_default().push(InstanceId::from(number));
            }
        }
        Self(grid)
    }

    /// Those whose origin is within some metres of a box seen from above.
    pub fn near(&self, low: DVec3, high: DVec3, reach: f64) -> impl Iterator<Item = InstanceId> {
        let cell = |value: f64| (value / SORT).floor() as i32;
        let (x0, x1) = (cell(low.x - reach), cell(high.x + reach));
        let (z0, z1) = (cell(low.z - reach), cell(high.z + reach));
        (x0..=x1)
            .flat_map(move |x| (z0..=z1).map(move |z| (x, z)))
            .filter_map(|cell| self.0.get(&cell))
            .flatten()
            .copied()
    }
}

/// A square ready to be walked in.
#[derive(Clone, Debug)]
pub struct WalkPiece {
    /// Which one.
    pub cell: Cell,
    /// What one stands on and bumps into.
    pub chunk: Arc<GroundChunk>,
    /// What it is made of.
    pub footing: Arc<Footing>,
}

struct Builder {
    low: DVec3,
    high: DVec3,
    origin: DVec3,
    triangles: Vec<Triangle>,
    footing: Footing,
}

impl Builder {
    fn add(&mut self, triangle: [DVec3; 3], floor: Floor) {
        let least = triangle[0].min(triangle[1]).min(triangle[2]);
        let most = triangle[0].max(triangle[1]).max(triangle[2]);
        let outside =
            most.x < self.low.x || least.x > self.high.x || most.z < self.low.z || least.z > self.high.z;
        if outside || !least.is_finite() || !most.is_finite() {
            return;
        }
        self.footing.add(&triangle, floor);
        self.triangles.push(Triangle::new(
            triangle.map(|point| point - self.origin),
            Surface::Floor,
        ));
    }
}

/// Reads a model of the scenery, or takes it from the shelf.
pub fn scenery_model(content: &Content, path: &str, folder: &str) -> Option<LoadedModel> {
    if let Some(known) = content.shelf.get(path) {
        return Some(known);
    }
    let grown = content.trees.as_ref().and_then(|trees| trees.load(path));
    if let Some(loaded) = grown {
        content.shelf.put(path, &loaded);
        return Some(loaded);
    }
    let loaded = load(
        &content.files,
        &content.materials,
        path,
        folder,
        Purpose::Made(&content.making),
        &content.diagnostics,
    );
    match loaded {
        Ok(mut loaded) => {
            if let Some(names) = content.places.moved.get(path) {
                loaded.let_move(names);
            }
            content.shelf.put(path, &loaded);
            Some(loaded)
        }
        Err(error) => {
            tracing::warn!("{error}");
            None
        }
    }
}

/// Puts a square together. Takes some milliseconds, and longer when models have to be read.
pub fn build(content: &Content, grid: &ModelGrid, cell: Cell) -> WalkPiece {
    build_without(content, grid, cell, &HashSet::new(), &HashSet::new())
}

/// Whether a model at a place may be a part of a square.
pub fn may_have(cell: Cell, place: DVec3) -> bool {
    let reaches = |cell: i32, at: f64| {
        let low = f64::from(cell) * SIDE;
        (low - MODEL_REACH..=low + SIDE + MODEL_REACH).contains(&at)
    };
    reaches(cell.0, place.x) && reaches(cell.1, place.z)
}

/// The same without the models of the numbers in `hidden`, and with nothing to bump into of those in `changing`: these come by
/// themselves, as [`crate::world::Scene::things`], and only what their floors sound like is noted here.
pub fn build_without(
    content: &Content,
    grid: &ModelGrid,
    cell: Cell,
    hidden: &HashSet<InstanceId>,
    changing: &HashSet<InstanceId>,
) -> WalkPiece {
    let low = DVec3::new(f64::from(cell.0) * SIDE, 0.0, f64::from(cell.1) * SIDE);
    let high = low + DVec3::new(SIDE, 0.0, SIDE);
    let origin = low + DVec3::new(0.5 * SIDE, 0.0, 0.5 * SIDE);
    let mut builder = Builder {
        low,
        high,
        origin,
        triangles: Vec::new(),
        footing: Footing::new(cell),
    };
    let floors: Vec<Floor> = content
        .ground
        .surfaces
        .iter()
        .map(|surface| Floor::of_material(surface.material.as_deref().unwrap_or("")))
        .collect();
    let far = |surface: u32| {
        content
            .ground
            .surfaces
            .get(surface as usize)
            .is_some_and(|s| s.nearest > 0.0)
    };
    content.ground.near(low, high, |surface, triangle| {
        // what is only seen from afar isn't there for who stands on it
        if !far(surface) {
            builder.add(
                triangle,
                floors.get(surface as usize).copied().unwrap_or_default(),
            );
        }
    });
    add_tracks(content, &mut builder);
    add_swept(content, &mut builder);
    type SolidKey = (Arc<str>, Option<rsz_scenery::Name>);
    type SolidTriangles = Vec<([DVec3; 3], Floor)>;
    let mut solids: HashMap<SolidKey, SolidTriangles> = HashMap::new();
    for id in grid.near(low, high, MODEL_REACH) {
        if hidden.contains(&id) {
            continue;
        }
        let Some(place) = content.places.models.get(id.index()) else {
            continue;
        };
        let Some(path) = place.path.as_ref().filter(|_| place.nearest <= 0.0) else {
            continue;
        };
        let key = (Arc::clone(path), place.skin.clone());
        let solid = solids.entry(key).or_insert_with(|| {
            let Some(loaded) = scenery_model(content, path, &place.folder) else {
                return Vec::new();
            };
            let skin = place
                .skin
                .as_deref()
                .and_then(|skin| content.materials.find(&place.folder, skin));
            let triangles = solid_triangles(&loaded, &content.materials, skin.as_ref());
            if triangles.len() > MOST_TRIANGLES {
                return Vec::new();
            }
            let floor_of = |spec: &Option<Arc<crate::content::materials::MaterialSpec>>| {
                spec.as_ref().map_or(Floor::Stone, |spec| floor_made(&spec.name))
            };
            triangles
                .iter()
                .map(|(triangle, spec)| (triangle.map(|point| point.as_dvec3()), floor_of(spec)))
                .collect()
        });
        let triangles = solid.iter().map(|(triangle, floor)| {
            let corners = triangle.map(|point| place.transform.transform_point3(point));
            (corners, *floor)
        });
        if changing.contains(&id) {
            triangles.for_each(|(triangle, floor)| builder.footing.add(&triangle, floor));
        } else {
            triangles.for_each(|(triangle, floor)| builder.add(triangle, floor));
        }
    }
    WalkPiece {
        cell,
        chunk: Arc::new(GroundChunk::new(origin, builder.triangles)),
        footing: Arc::new(builder.footing),
    }
}

/// What is laid along curves: platforms, walls. As with the models, what has holes lets everybody through.
fn add_swept(content: &Content, builder: &mut Builder) {
    let mut covers: HashMap<String, Option<Floor>> = HashMap::new();
    let (low, high) = (builder.low, builder.high);
    for square in content.swept() {
        square.triangles_near(low, high, |look, triangle| {
            let key = || format!("{:?} {:?}", look.surface, look.skin);
            let floor = *covers.entry(key()).or_insert_with(|| {
                let spec = spec_of(look, &content.materials);
                match spec {
                    Some(spec) if content.materials.has_holes(&spec) => None,
                    Some(spec) => Some(floor_made(&spec.name)),
                    None => Some(Floor::Stone),
                }
            });
            if let Some(floor) = floor {
                builder.add(triangle, floor);
            }
        });
    }
}

/// The floor of something people made, by the name of its material: what tells nothing is of stone.
fn floor_made(material: &str) -> Floor {
    match Floor::of_material(material) {
        Floor::Earth => Floor::Stone,
        floor => floor,
    }
}

fn add_tracks(content: &Content, builder: &mut Builder) {
    let tracks = content.network.near(builder.origin, SIDE);
    if tracks.is_empty() {
        return;
    }
    let info = |name: &str| content.texture_info(name);
    let mesher = Mesher::new(&content.network, &info);
    let usual = RailProfile::default();
    for id in tracks {
        let Some(track) = content.network.track(id) else {
            continue;
        };
        let profile = track
            .rail_profile
            .as_ref()
            .and_then(|name| content.profiles.get(name));
        for piece in mesher.track(id, profile.unwrap_or(&usual), builder.origin) {
            let floor = match piece.part {
                Part::Rail | Part::Blade => Floor::Metal,
                Part::Ballast => Floor::Gravel,
                Part::Surface | Part::Side => {
                    Floor::of_material(piece.texture.as_deref().unwrap_or("asfalt"))
                }
            };
            for corners in piece.triangles().as_chunks::<3>().0 {
                let points = corners.map(|corner| {
                    let vertex = piece.vertices.get(corner as usize);
                    builder.origin + vertex.map_or(DVec3::NAN, |vertex| vertex.position.as_dvec3())
                });
                builder.add(points, floor);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floors_by_the_names_of_materials() {
        for (name, floor) in [
            ("textures/testowo/podsypka", Floor::Gravel),
            ("textures/testowo/trawa", Floor::Grass),
            ("peron_plyty2", Floor::Stone),
            ("drewno", Floor::Wood),
            ("blacha_ryflowana", Floor::Metal),
            ("xyz", Floor::Earth),
        ] {
            assert_eq!(Floor::of_material(name), floor, "{name}");
        }
    }

    #[test]
    fn the_floor_under_the_feet_and_not_the_roof() {
        let mut footing = Footing::new((2, -1));
        let square = |y: f64| {
            let at = |x: f64, z: f64| DVec3::new(160.0 + x, y, -80.0 + z);
            [
                [at(0.0, 0.0), at(0.0, 80.0), at(80.0, 80.0)],
                [at(0.0, 0.0), at(80.0, 80.0), at(80.0, 0.0)],
            ]
        };
        for (height, floor) in [(5.0, Floor::Metal), (0.0, Floor::Grass), (1.0, Floor::Stone)] {
            for triangle in square(height) {
                footing.add(&triangle, floor);
            }
        }
        let at = |y: f64| footing.floor(DVec3::new(170.5, y, -33.0));
        assert_eq!(at(1.0), Some(Floor::Stone));
        assert_eq!(at(0.1), Some(Floor::Grass));
        assert_eq!(at(9.0), Some(Floor::Metal));
        assert_eq!(at(-3.0), None);
        assert_eq!(footing.floor(DVec3::new(100.0, 1.0, -33.0)), None);
    }

    #[test]
    fn a_platform_laid_along_a_curve_is_stood_on() {
        let folder = tempfile::tempdir().expect("a folder");
        let write = |name: &str, text: &str| {
            let path = folder.path().join(name);
            std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder in it");
            std::fs::write(path, text).expect("a file");
        };
        write("models/slab.t3d", &SLAB.replace('\n', "\r\n"));
        write(
            "scenery/halt.scn",
            "node -1 0 none sweep slab.t3d none offset -3 0.5 piece 0 0 0 0  0 0 0  0 0 0  0 0 40 0  0 endsweep
             FirstInit",
        );
        let files = crate::content::files::mount(folder.path(), None, None, false).expect("its files");
        let wish = crate::content::Wish {
            scenery: "halt.scn".into(),
            ..Default::default()
        };
        let watch = crate::content::Watch::default();
        let content = Content::load(files, &wish, &watch).expect("it can be read");
        let grid = ModelGrid::new(&content.places.models);
        let piece = build(&content, &grid, cell_of(DVec3::new(3.0, 0.0, 20.0)));
        for x in [2.5, 3.5] {
            let height = piece.footing.height(DVec3::new(x, 1.5, 20.5));
            assert!(
                height.is_some_and(|height| (height - 0.7).abs() < 0.01),
                "{height:?}"
            );
        }
        assert!(!piece.chunk.mesh().is_empty());
        assert_eq!(
            piece.footing.floor(DVec3::new(3.5, 1.5, 20.5)),
            Some(Floor::Stone)
        );
        assert_eq!(piece.footing.height(DVec3::new(6.5, 1.5, 20.5)), None);
    }

    /// A plate of 2 by 2 m, 20 cm over its origin.
    const SLAB: &str = "parent: none
type: mesh
name: slab
anim: false
ambient: 255 255 255
diffuse: 255 255 255
specular: 0 0 0
selfillum: false
wire: false
wiresize: 1
opacity: 100
map: -1
maxdistance: -1
mindistance: 0
transform:
1 0 0 0
0 1 0 0
0 0 1 0
0 0 0 1
numverts: 6
0
-1 -1 0.2 0 0
1 -1 0.2 0 0
1 1 0.2 0 0
0
-1 -1 0.2 0 0
1 1 0.2 0 0
-1 1 0.2 0 0
";

    #[test]
    fn walls_are_no_floor() {
        let mut footing = Footing::new((0, 0));
        footing.add(
            &[
                DVec3::new(1.0, 0.0, 1.0),
                DVec3::new(9.0, 0.0, 1.0),
                DVec3::new(9.0, 8.0, 1.2),
            ],
            Floor::Stone,
        );
        assert_eq!(footing.floor(DVec3::new(8.5, 9.0, 1.1)), None);
    }

    #[test]
    fn every_square_has_its_own_number() {
        assert_ne!(chunk_id((0, -1)), chunk_id((-1, 0)));
        assert_eq!(cell_of(DVec3::new(-0.1, 0.0, 80.0)), (-1, 1));
    }
}
