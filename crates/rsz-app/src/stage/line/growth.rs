// SPDX-License-Identifier: MPL-2.0
//! The ground given as heights, with its painted materials, and what grows: the grass of that ground, grass on the sceneries of plain
//! triangles if the player wants it, and what goes through it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rsz_core::glam::{DQuat, DVec2, DVec3, Vec3};
use rsz_render::MaterialId;
use rsz_render::nature::{
    CLASSIC_SIDE, ClassicGrass, ClassicSquare, ClassicTriangle, GrassKind, Ground, GroundLayer, GroundTile,
    Plant, Pusher, Strip,
};
use rsz_scenery::heightmap::{TILE, TileKey};
use rsz_scenery::{CELL, Way};

use crate::content::Content;
use crate::content::footing::{ModelGrid, scenery_model};
use crate::content::ground::Square;
use crate::content::models::solid_triangles;
use crate::stage::land::distance_to;
use crate::world::scene::Scene;

/// Squares of a kilometre nearer than this are of small ones, metres.
const SMALL: f64 = 700.0;
/// So much farther away what is there stays.
const SLACK: f64 = 1.15;
/// The most kinds there may be.
const MOST_KINDS: usize = 64;
/// The half width of what belongs to a track of rails beside the ends of its ballast, metres.
const VERGE: f64 = 0.3;
/// Vehicles and people this near bend the grass, metres.
const PUSHES: f64 = 45.0;
/// The size a texture repeats at which says none, metres.
const USUAL_SIZE: f32 = 8.0;
/// Models with their origin farther from a square than this aren't looked at for its grass, metres.
const MODEL_REACH: f64 = 90.0;
/// Models with more triangles than this neither carry grass nor keep it away.
const MOST_TRIANGLES: usize = 200_000;

/// A piece of the ground which is made on another thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Piece {
    /// A small square of a terrain of heights.
    Small(u8, TileKey),
    /// A large one, a kilometre wide.
    Large(u8, Square),
    /// The grass on a square of plain triangles.
    Classic(ClassicSquare),
}

impl Piece {
    fn tile(self, ground: Arc<Ground>) -> GroundTile {
        let number =
            |x: i32, z: i32| u64::from(x as u32 & 0xfff_ffff) << 28 | u64::from(z as u32 & 0xfff_ffff);
        let (id, corner, size) = match self {
            Self::Small(map, key) => (
                1 << 62 | u64::from(map) << 56 | number(key.x, key.z),
                key.corner(),
                TILE,
            ),
            Self::Large(map, (x, z)) => (
                1 << 61 | u64::from(map & 0x1f) << 56 | number(x, z),
                DVec2::new(f64::from(x), f64::from(z)) * CELL,
                CELL,
            ),
            Self::Classic(square) => (square.id(), square.corner(), CLASSIC_SIDE),
        };
        GroundTile {
            id,
            version: 0,
            corner,
            size,
            ground,
        }
    }
}

enum Held {
    Asked,
    /// Nothing is there.
    Empty,
    There(GroundTile),
}

/// What the other threads need.
pub struct Soil {
    /// The materials of each terrain, and the number of its first kind of grass.
    terrains: Vec<(Vec<GroundLayer>, u16)>,
    /// The kind of grass on each surface of the ground, and on materials of models by their names.
    surfaces: Vec<Option<u16>>,
}

/// The ground of heights and the grass.
pub struct Growth {
    soil: Arc<Soil>,
    kinds: Vec<GrassKind>,
    squares: Vec<HashMap<Square, Vec<TileKey>>>,
    held: HashMap<Piece, Held>,
    tiles: Vec<GroundTile>,
    pushers: Vec<Pusher>,
    can_grow: bool,
}

fn kind_of(own: &rsz_scenery::heightmap::GrassKind) -> GrassKind {
    use rsz_scenery::heightmap::Plant as Named;
    GrassKind {
        base: own.base.into(),
        tip: own.tip.into(),
        dry: own.dry.into(),
        height: own.height,
        variation: own.variation,
        width: own.width,
        density: own.density,
        bend: own.bend,
        seasonal: own.seasonal,
        plant: match own.plant {
            Named::Blade => Plant::Blade,
            Named::Cereal => Plant::Cereal,
            Named::Awned => Plant::Awned,
            Named::Panicle => Plant::Panicle,
            Named::Rape => Plant::Rape,
            Named::Stubble => Plant::Stubble,
            Named::Straw => Plant::Straw,
        },
        head: own.head.into(),
        head_length: own.head_length,
        head_width: own.head_width,
        head_droop: own.head_droop,
        awns: own.awns,
        translucency: own.translucency,
        sheen: own.sheen,
        reach: own.reach,
        ground: None,
    }
}

impl Growth {
    /// Gets ready. `materials` are those of the surfaces of the ground, by their numbers.
    pub fn new(content: &Content, materials: &[MaterialId]) -> Self {
        let mut kinds: Vec<GrassKind> = Vec::new();
        let mut terrains = Vec::new();
        for heights in &content.ground.heights {
            let manifest = heights.map.manifest();
            let first = kinds.len();
            kinds.extend(manifest.grass.iter().map(kind_of));
            kinds.truncate(MOST_KINDS);
            let layers = manifest.layers.iter().enumerate().filter_map(|(number, layer)| {
                Some(GroundLayer {
                    material: *materials.get(heights.first as usize + number)?,
                    size: layer.size.filter(|size| *size > 0.0).unwrap_or(USUAL_SIZE),
                    rotation: layer.rotation,
                })
            });
            terrains.push((layers.collect(), first as u16));
        }
        let mut surfaces = Vec::new();
        // each texture has a kind of its own, which takes the colour of the texture
        for (surface, material) in content.ground.surfaces.iter().zip(materials) {
            let grass = surface
                .material
                .as_deref()
                .and_then(ClassicGrass::of_material)
                .filter(|_| surface.nearest <= 0.0);
            let known = kinds.iter().position(|kind| kind.ground == Some(*material));
            surfaces.push(match (grass, known) {
                (None, _) => None,
                (Some(_), Some(known)) => Some(known as u16),
                (Some(_), None) if kinds.len() >= MOST_KINDS => None,
                (Some(grass), None) => {
                    kinds.push(GrassKind {
                        ground: Some(*material),
                        ..grass.kind()
                    });
                    Some(kinds.len() as u16 - 1)
                }
            });
        }
        let can_grow =
            surfaces.iter().any(Option::is_some) && content.conditions.season != rsz_model::Season::Winter;
        Self {
            soil: Arc::new(Soil { terrains, surfaces }),
            kinds,
            squares: content
                .ground
                .heights
                .iter()
                .map(|heights| heights.squares())
                .collect(),
            held: HashMap::new(),
            tiles: Vec::new(),
            pushers: Vec::new(),
            can_grow,
        }
    }

    /// What the other threads need.
    pub fn soil(&self) -> &Arc<Soil> {
        &self.soil
    }

    /// The squares which are there.
    pub fn tiles(&self) -> &[GroundTile] {
        &self.tiles
    }

    /// The kinds of grass.
    pub fn kinds(&self) -> &[GrassKind] {
        &self.kinds
    }

    /// What goes through the grass.
    pub fn pushers(&self) -> &[Pusher] {
        &self.pushers
    }

    /// Decides what is there with the camera at a place, the ground up to `reach` and grass on plain triangles up to `grass` metres. Returns what is to
    /// be made, with how far away it is.
    pub fn plan(&mut self, eye: DVec3, reach: f64, grass: f64) -> Vec<(Piece, f32)> {
        let mut wanted: HashMap<Piece, f64> = HashMap::new();
        // what stands in for something which isn't there yet
        let mut kept: HashSet<Piece> = HashSet::new();
        for (map, squares) in self.squares.iter().enumerate() {
            let map = map as u8;
            for (square, tiles) in squares {
                let corner = (f64::from(square.0) * CELL, f64::from(square.1) * CELL);
                let away = distance_to(corner, CELL, eye);
                let large = Piece::Large(map, *square);
                let small = || tiles.iter().map(move |key| Piece::Small(map, *key));
                let is_there =
                    |piece: Piece| matches!(self.held.get(&piece), Some(Held::There(_) | Held::Empty));
                let is_small = small().next().is_some_and(|piece| self.held.contains_key(&piece));
                if away < if is_small { SMALL * SLACK } else { SMALL } {
                    for (piece, key) in small().zip(tiles) {
                        let corner = key.corner();
                        wanted.insert(piece, distance_to((corner.x, corner.y), TILE, eye));
                    }
                    if !small().all(is_there) {
                        kept.insert(large);
                    }
                } else if away
                    < if self.held.contains_key(&large) {
                        reach * SLACK
                    } else {
                        reach
                    }
                {
                    wanted.insert(large, away);
                    if !is_there(large) {
                        kept.extend(small());
                    }
                }
            }
        }
        if self.can_grow && grass > 0.0 {
            let place = DVec2::new(eye.x, eye.z);
            for square in ClassicSquare::near(place, grass * SLACK) {
                let corner = square.corner();
                let away = distance_to((corner.x, corner.y), CLASSIC_SIDE, eye);
                let piece = Piece::Classic(square);
                if away < grass || self.held.contains_key(&piece) {
                    wanted.insert(piece, away);
                }
            }
        }
        self.held.retain(|piece, held| {
            wanted.contains_key(piece) || kept.contains(piece) && !matches!(held, Held::Asked)
        });
        let mut build: Vec<(Piece, f32)> = Vec::new();
        for (piece, away) in wanted {
            self.held.entry(piece).or_insert_with(|| {
                build.push((piece, away as f32));
                Held::Asked
            });
        }
        self.gather();
        build
    }

    /// A piece was made.
    pub fn put(&mut self, piece: Piece, ground: Option<Arc<Ground>>) {
        let Some(held) = self.held.get_mut(&piece) else {
            return;
        };
        *held = ground.map_or(Held::Empty, |ground| Held::There(piece.tile(ground)));
        self.gather();
    }

    /// Whether a square of a kilometre has ground of heights.
    pub fn has_heights(&self, square: Square) -> bool {
        self.squares.iter().any(|own| own.contains_key(&square))
    }

    /// Whether ground of heights in a square of a kilometre isn't made, neither as a whole nor in small ones.
    pub fn waits_for(&self, square: Square) -> bool {
        let is_there = |piece: Piece| matches!(self.held.get(&piece), Some(Held::There(_) | Held::Empty));
        (0..).zip(&self.squares).any(|(map, own)| {
            own.get(&square).is_some_and(|tiles| {
                !is_there(Piece::Large(map, square))
                    && !tiles.iter().all(|key| is_there(Piece::Small(map, *key)))
            })
        })
    }

    /// Whether something is still being made.
    pub fn is_waiting(&self) -> bool {
        self.held.values().any(|held| matches!(held, Held::Asked))
    }

    fn gather(&mut self) {
        self.tiles.clear();
        let is_there = |piece: &Piece| matches!(self.held.get(piece), Some(Held::There(_) | Held::Empty));
        for (piece, held) in &self.held {
            let Held::There(tile) = held else { continue };
            // a large square and the small ones in its place are never seen together
            let shown = match piece {
                Piece::Classic(_) => true,
                Piece::Large(map, square) => {
                    let tiles = self
                        .squares
                        .get(usize::from(*map))
                        .and_then(|own| own.get(square));
                    !tiles.is_some_and(|tiles| tiles.iter().all(|key| is_there(&Piece::Small(*map, *key))))
                }
                Piece::Small(map, key) => {
                    let middle = key.corner() + DVec2::splat(TILE * 0.5);
                    let square = ((middle.x / CELL).floor() as i32, (middle.y / CELL).floor() as i32);
                    let tiles = self
                        .squares
                        .get(usize::from(*map))
                        .and_then(|own| own.get(&square));
                    let whole = tiles
                        .is_some_and(|tiles| tiles.iter().all(|key| is_there(&Piece::Small(*map, *key))));
                    whole || !is_there(&Piece::Large(*map, square))
                }
            };
            if shown {
                self.tiles.push(tile.clone());
            }
        }
        self.tiles.sort_by_key(|tile| tile.id);
    }

    /// What goes through the grass near the camera: people, and the air which trains drag along.
    pub fn push(&mut self, scene: &Scene, eye: DVec3) {
        self.pushers.clear();
        if self.kinds.is_empty() {
            return;
        }
        for vehicle in &scene.vehicles {
            let pose = &vehicle.motion.pose;
            let half = vehicle.kind.length() * 0.5;
            if pose.position.distance(eye) > PUSHES + half || vehicle.motion.velocity.length_squared() < 0.25
            {
                continue;
            }
            let (width, height) = vehicle.kind.cross();
            self.pushers.push(Pusher {
                centre: pose.position + pose.rotation * DVec3::Y * (height * 0.5),
                rotation: pose.rotation,
                half: DVec3::new(width * 0.5, height * 0.5, half).as_vec3(),
                velocity: vehicle.motion.velocity.as_vec3(),
                weight: 0.0,
            });
        }
        let mut step = |feet: DVec3| {
            if feet.distance(eye) < PUSHES {
                self.pushers.push(Pusher {
                    centre: feet + DVec3::Y * 0.15,
                    rotation: DQuat::IDENTITY,
                    half: Vec3::new(0.18, 0.2, 0.22),
                    velocity: Vec3::ZERO,
                    weight: 1.0,
                });
            }
        };
        if let Some(player) = scene.player
            && let Some(pose) = scene.pose(player.frame)
        {
            step(pose.to_parent(player.feet));
        }
        for person in &scene.people {
            if let Some(pose) = scene.pose(person.state.frame) {
                step(pose.to_parent(person.state.position));
            }
        }
    }
}

/// Makes a piece, on any thread.
pub fn make(content: &Content, soil: &Soil, grid: &ModelGrid, piece: Piece) -> Option<Ground> {
    match piece {
        Piece::Small(map, key) => {
            let (layers, kinds) = soil.terrains.get(usize::from(map))?;
            content
                .ground
                .heights
                .get(usize::from(map))?
                .small(key, layers, *kinds)
        }
        Piece::Large(map, square) => {
            let (layers, _) = soil.terrains.get(usize::from(map))?;
            let heights = content.ground.heights.get(usize::from(map))?;
            let corner = DVec2::new(f64::from(square.0), f64::from(square.1)) * CELL;
            let keys = (0..16).map(|at| {
                TileKey::at(corner + (DVec2::new(f64::from(at % 4), f64::from(at / 4)) + 0.5) * TILE)
            });
            let keys: Vec<TileKey> = keys.collect();
            heights.large(square, &keys, layers)
        }
        Piece::Classic(square) => classic(content, soil, grid, square),
    }
}

fn classic(content: &Content, soil: &Soil, grid: &ModelGrid, square: ClassicSquare) -> Option<Ground> {
    let corner = square.corner();
    let (low, high) = (
        DVec3::new(corner.x - 1.0, 0.0, corner.y - 1.0),
        DVec3::new(corner.x + CLASSIC_SIDE + 1.0, 0.0, corner.y + CLASSIC_SIDE + 1.0),
    );
    let mut triangles: Vec<ClassicTriangle> = Vec::new();
    content.ground.near(low, high, |surface, points| {
        let is_near = |surface: &crate::content::ground::GroundSurface| surface.nearest <= 0.0;
        if content.ground.surfaces.get(surface as usize).is_some_and(is_near) {
            let grass = soil.surfaces.get(surface as usize).copied().flatten();
            triangles.push(ClassicTriangle { points, grass });
        }
    });
    if !triangles.iter().any(|triangle| triangle.grass.is_some()) {
        return None;
    }
    // platforms, yards and floors of models keep the grass under them away
    for id in grid.near(low, high, MODEL_REACH) {
        let Some(place) = content.places.models.get(id.index()) else {
            continue;
        };
        let Some(path) = place.path.as_ref().filter(|_| place.nearest <= 0.0) else {
            continue;
        };
        if rsz_render::nature::is_tree(path) {
            continue;
        }
        let Some(loaded) = scenery_model(content, path, &place.folder) else {
            continue;
        };
        let skin = place
            .skin
            .as_deref()
            .and_then(|skin| content.materials.find(&place.folder, skin));
        let solid = solid_triangles(&loaded, &content.materials, skin.as_ref());
        if solid.len() > MOST_TRIANGLES {
            continue;
        }
        for (triangle, _) in solid {
            let points = triangle.map(|point| place.transform.transform_point3(point.as_dvec3()));
            let (least, most) = (
                points[0].min(points[1]).min(points[2]),
                points[0].max(points[1]).max(points[2]),
            );
            if most.x >= low.x && least.x <= high.x && most.z >= low.z && least.z <= high.z {
                triangles.push(ClassicTriangle { points, grass: None });
            }
        }
    }
    square.ground(&triangles, &strips(content, low, high))
}

/// The tracks and roads around a square as strips.
fn strips(content: &Content, low: DVec3, high: DVec3) -> Vec<Strip> {
    /// Metres of a strip.
    const STEP: f64 = 8.0;
    let middle = (low + high) * 0.5;
    let mut strips = Vec::new();
    for id in content.network.near(middle, CLASSIC_SIDE) {
        let Some(track) = content.network.track(id).filter(|track| track.look.is_some()) else {
            continue;
        };
        let look = track.look.as_ref();
        let beside = look.map_or(0.0, |look| {
            f64::from(look.width.abs()) + f64::from(look.slope.abs())
        });
        let half_width = f64::from(track.width.abs()) * 0.5
            + if track.way == Way::Rail {
                beside + VERGE
            } else {
                beside
            };
        for path in &track.paths {
            let length = path.length();
            if !length.is_finite() || length <= 0.0 {
                continue;
            }
            let count = (length / STEP).ceil().clamp(1.0, 2000.0) as usize;
            let mut from = path.point_at(0.0);
            for part in 1..=count {
                let to = path.point_at(length * part as f64 / count as f64);
                let near = from.min(to).x < high.x + half_width
                    && from.max(to).x > low.x - half_width
                    && from.min(to).z < high.z + half_width
                    && from.max(to).z > low.z - half_width;
                if near {
                    strips.push(Strip { from, to, half_width });
                }
                from = to;
            }
        }
    }
    strips
}
