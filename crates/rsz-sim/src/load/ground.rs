// SPDX-License-Identifier: MPL-2.0
//! The ground of a scenery: its triangles, packed, in squares of a kilometre. They are handed out for drawing as they are, and cut
//! into smaller squares, with the models and the tracks, for walking ([`super::footing`]).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

use rayon::prelude::*;
use rsz_core::glam::{DVec2, DVec3};
use rsz_physics::offtrack::ground::Triangle;
use rsz_scenery::cache::StoredScenery;
use rsz_scenery::heightmap::{Heightmap, water_triangles};
use rsz_scenery::{CELL, Name, Triangles};
use rsz_vehicle::world::Terrain as Slid;

/// A square of a kilometre, by its number to the west and to the north.
pub type Square = (i32, i32);

/// The size of a texture of water which says none \[m\].
const USUAL_SIZE: f32 = 8.0;

/// The square a place is in.
pub fn square_of(place: DVec3) -> Square {
    ((place.x / CELL).floor() as i32, (place.z / CELL).floor() as i32)
}

/// How much of the ground is kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GroundDetail {
    /// Nothing: a simulation without people on foot.
    None,
    /// What one stands on: the places of the corners.
    #[default]
    Walk,
    /// The normals and the places in the textures as well, for drawing.
    Draw,
}

/// How triangles of the ground look, and from where they are seen.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundSurface {
    /// The material, as the scenery names it.
    pub material: Option<Name>,
    /// Its colour without one, 0 to 1.
    pub colour: [f32; 3],
    /// Metres it isn't seen nearer than.
    pub nearest: f32,
    /// Metres it isn't seen farther than; infinite for no limit.
    pub farthest: f32,
}

/// The look of a corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shade {
    /// The unit normal.
    pub normal: [f32; 3],
    /// The place in the texture.
    pub uv: [f32; 2],
}

/// Triangles of one surface which are near each other.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundPiece {
    /// The number of its surface in [`GroundStore::surfaces`].
    pub surface: u32,
    /// What the corners are counted from, in the world.
    pub origin: DVec3,
    /// The corners \[m\].
    pub points: Vec<[f32; 3]>,
    /// How they look, one for each corner. Empty with [`GroundDetail::Walk`].
    pub shades: Vec<Shade>,
    /// Three for each triangle.
    pub indices: Vec<u32>,
    low: DVec2,
    high: DVec2,
}

impl GroundPiece {
    fn new(surface: u32, triangles: &Triangles, detail: GroundDetail) -> Option<Self> {
        let mut known: HashMap<[u32; 8], u32> = HashMap::with_capacity(triangles.vertices.len() / 3);
        let mut piece = Self {
            surface,
            origin: triangles.origin,
            points: Vec::with_capacity(triangles.vertices.len() / 3),
            shades: Vec::new(),
            indices: Vec::with_capacity(triangles.vertices.len()),
            low: DVec2::INFINITY,
            high: DVec2::NEG_INFINITY,
        };
        let is_drawn = detail == GroundDetail::Draw;
        for triangle in triangles.vertices.as_chunks::<3>().0 {
            let numbers = triangle
                .iter()
                .flat_map(|corner| corner.position.iter().chain(&corner.uv));
            if !numbers.into_iter().all(|value| value.is_finite()) {
                continue;
            }
            let corners = triangle.map(|corner| {
                let [x, y, z] = corner.position.map(f32::to_bits);
                let mut key = [x, y, z, 0, 0, 0, 0, 0];
                if is_drawn {
                    key[3..6].copy_from_slice(&corner.normal.map(f32::to_bits));
                    key[6..].copy_from_slice(&corner.uv.map(f32::to_bits));
                }
                *known.entry(key).or_insert_with(|| {
                    piece.points.push(corner.position);
                    if is_drawn {
                        piece.shades.push(Shade {
                            normal: corner.normal,
                            uv: corner.uv,
                        });
                    }
                    (piece.points.len() - 1) as u32
                })
            });
            if corners[0] != corners[1] && corners[1] != corners[2] && corners[0] != corners[2] {
                piece.indices.extend(corners);
            }
        }
        piece.points.shrink_to_fit();
        piece.shades.shrink_to_fit();
        piece.indices.shrink_to_fit();
        for point in &piece.points {
            let place = DVec2::new(
                piece.origin.x + f64::from(point[0]),
                piece.origin.z + f64::from(point[2]),
            );
            piece.low = piece.low.min(place);
            piece.high = piece.high.max(place);
        }
        (!piece.indices.is_empty()).then_some(piece)
    }

    /// The corners of its triangles, in the world.
    pub fn triangles(&self) -> impl Iterator<Item = [DVec3; 3]> + '_ {
        let corner = |index: u32| {
            let point = self.points.get(index as usize).copied().unwrap_or_default();
            self.origin + DVec3::new(point[0].into(), point[1].into(), point[2].into())
        };
        let triangles = self.indices.as_chunks::<3>().0.iter();
        triangles.map(move |corners| corners.map(corner))
    }

    fn bytes(&self) -> usize {
        self.points.len() * 12 + self.shades.len() * size_of::<Shade>() + self.indices.len() * 4
    }
}

/// All triangles of a scenery.
#[derive(Default)]
pub struct GroundStore {
    /// How they look.
    pub surfaces: Vec<GroundSurface>,
    detail: GroundDetail,
    known: HashMap<SurfaceKey, u32>,
    squares: BTreeMap<Square, Vec<Arc<GroundPiece>>>,
    /// The ground which is given as heights: their triangles are made when they are asked for.
    heights: Vec<Heightmap>,
    /// The ground which stays in the cache of the scenery, and its squares opened last.
    stored: Option<Arc<StoredScenery>>,
    open: Mutex<VecDeque<(Square, Pieces)>>,
}

type Pieces = Arc<[Arc<GroundPiece>]>;

/// So many squares of a stored ground are kept open.
const OPEN: usize = 24;

impl std::fmt::Debug for GroundStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GroundStore")
            .field("surfaces", &self.surfaces.len())
            .field("squares", &self.squares.len())
            .field("bytes", &self.bytes())
            .finish_non_exhaustive()
    }
}

/// Whether a triangle reaches into a rectangle seen from above.
fn reaches(triangle: &[DVec3; 3], low: DVec2, high: DVec2) -> bool {
    let least = triangle[0].min(triangle[1]).min(triangle[2]);
    let most = triangle[0].max(triangle[1]).max(triangle[2]);
    most.x >= low.x && least.x <= high.x && most.z >= low.y && least.z <= high.y
}

type SurfaceKey = (Option<Name>, [u32; 3], u32, u32);

fn key_of(surface: &rsz_scenery::Surface) -> SurfaceKey {
    (
        surface.material.clone(),
        surface.diffuse.map(f32::to_bits),
        surface.range_min.max(0.0).to_bits(),
        surface.range_max.unwrap_or(f32::INFINITY).to_bits(),
    )
}

impl GroundStore {
    /// An empty one.
    pub fn new(detail: GroundDetail) -> Self {
        Self {
            detail,
            ..Self::default()
        }
    }

    /// One whose triangles stay in the cache of the scenery and are read square by square when something is near.
    pub fn stored(detail: GroundDetail, stored: Arc<StoredScenery>) -> Self {
        let mut store = Self::new(detail);
        if detail != GroundDetail::None {
            for surface in stored.surfaces() {
                store.surface(surface);
            }
            store.stored = Some(stored);
        }
        store
    }

    /// The pieces of a square of a stored ground.
    fn open(&self, square: Square) -> Pieces {
        let Some(stored) = &self.stored else {
            return Arc::from([]);
        };
        let lock = || self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, known)) = lock().iter().find(|(other, _)| *other == square) {
            return Arc::clone(known);
        }
        let shapes = stored.read_square(square).unwrap_or_else(|error| {
            tracing::error!("the ground can't be read back: {error}");
            Default::default()
        });
        let pieces = shapes.triangles.par_iter().filter_map(|triangles| {
            let surface = *self.known.get(&key_of(&triangles.surface))?;
            GroundPiece::new(surface, triangles, self.detail).map(Arc::new)
        });
        let pieces: Vec<_> = pieces.collect();
        let pieces: Pieces = pieces.into();
        let mut open = lock();
        if open.len() >= OPEN {
            open.pop_front();
        }
        open.push_back((square, Arc::clone(&pieces)));
        pieces
    }

    fn surface(&mut self, surface: &rsz_scenery::Surface) -> u32 {
        let key = key_of(surface);
        *self.known.entry(key).or_insert_with(|| {
            self.surfaces.push(GroundSurface {
                material: surface.material.clone(),
                colour: surface.diffuse,
                nearest: surface.range_min.max(0.0),
                farthest: surface.range_max.unwrap_or(f32::INFINITY),
            });
            (self.surfaces.len() - 1) as u32
        })
    }

    /// Takes triangles of the scenery.
    pub fn add(&mut self, triangles: &Triangles) {
        if self.detail == GroundDetail::None {
            return;
        }
        let surface = self.surface(&triangles.surface);
        if let Some(piece) = GroundPiece::new(surface, triangles, self.detail) {
            self.squares
                .entry(square_of(triangles.origin))
                .or_default()
                .push(Arc::new(piece));
        }
    }

    /// Takes ground given as heights, with its waters.
    pub fn add_heights(&mut self, map: Heightmap) {
        if self.detail == GroundDetail::None {
            return;
        }
        let manifest = map.manifest();
        for water in &manifest.water {
            let size = water.size.filter(|size| *size > 0.0).unwrap_or(USUAL_SIZE);
            let (origin, vertices) = water_triangles(water, size.into());
            let material = water.material.as_ref().unwrap_or(&manifest.water_material);
            self.add(&Triangles {
                surface: rsz_scenery::Surface {
                    material: Some(Name::from(material.as_str())),
                    ..Default::default()
                },
                origin,
                vertices,
                at: rsz_text::Location::new(format!("terrain/{}", map.name()), 0),
            });
        }
        self.heights.push(map);
    }

    /// The pieces of a square which are in memory, for drawing; those of a stored ground aren't. Ground given as heights isn't among them: see [`GroundStore::heights`].
    pub fn pieces(&self, square: Square) -> &[Arc<GroundPiece>] {
        self.squares.get(&square).map_or(&[], Vec::as_slice)
    }

    /// The squares there is anything in.
    pub fn squares(&self) -> impl Iterator<Item = Square> + '_ {
        self.squares.keys().copied()
    }

    /// The ground given as heights.
    pub fn heights(&self) -> &[Heightmap] {
        &self.heights
    }

    /// How many triangles there are, those of heights left out.
    pub fn triangle_count(&self) -> usize {
        self.squares
            .values()
            .flatten()
            .map(|piece| piece.indices.len() / 3)
            .sum::<usize>()
            + self
                .stored
                .as_ref()
                .map_or(0, |stored| stored.summary().triangles as usize)
    }

    /// How much memory they take.
    pub fn bytes(&self) -> usize {
        self.squares.values().flatten().map(|piece| piece.bytes()).sum()
    }

    /// Calls `visit` with the number of the surface and the corners of every triangle which reaches into a rectangle seen from
    /// above, `x` and `z`. What is only seen from afar isn't there for who stands on it, so it is left out.
    pub fn near(&self, low: DVec2, high: DVec2, mut visit: impl FnMut(Option<u32>, [DVec3; 3])) {
        // a piece belongs to the square of its middle and may reach over its edge
        let first = square_of(DVec3::new(low.x - CELL, 0.0, low.y - CELL));
        let last = square_of(DVec3::new(high.x + CELL, 0.0, high.y + CELL));
        let squares = (first.0..=last.0).flat_map(|x| (first.1..=last.1).map(move |z| (x, z)));
        let mut near = |piece: &GroundPiece| {
            let outside =
                piece.low.x > high.x || piece.high.x < low.x || piece.low.y > high.y || piece.high.y < low.y;
            let is_far = self
                .surfaces
                .get(piece.surface as usize)
                .is_some_and(|surface| surface.nearest > 0.0);
            if outside || is_far {
                return;
            }
            for triangle in piece.triangles().filter(|triangle| reaches(triangle, low, high)) {
                visit(Some(piece.surface), triangle);
            }
        };
        for square in squares {
            self.pieces(square).iter().for_each(|piece| near(piece));
            self.open(square).iter().for_each(|piece| near(piece));
        }
        for map in &self.heights {
            for triangle in map.triangles(low, high) {
                visit(None, triangle);
            }
        }
    }
}

impl Slid for GroundStore {
    fn triangles(&self, low: DVec2, high: DVec2, into: &mut Vec<Triangle>) {
        self.near(low, high, |_, corners| into.push(corners));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_scenery::Vertex;
    use rsz_text::Location;

    fn square(origin: DVec3, material: &str, nearest: f32) -> Triangles {
        let corner = |x: f32, z: f32| Vertex {
            position: [x, 2.0, z],
            normal: [0.0, 1.0, 0.0],
            uv: [x, z],
        };
        let (a, b, c, d) = (
            corner(0.0, 0.0),
            corner(0.0, 10.0),
            corner(10.0, 10.0),
            corner(10.0, 0.0),
        );
        Triangles {
            surface: rsz_scenery::Surface {
                material: Some(material.into()),
                range_min: nearest,
                ..Default::default()
            },
            origin,
            vertices: vec![a, b, c, a, c, d],
            at: Location::new("test.scn", 1),
        }
    }

    fn found(store: &GroundStore, x: f64, z: f64) -> usize {
        let mut count = 0;
        store.near(DVec2::new(x, z), DVec2::new(x + 1.0, z + 1.0), |_, _| count += 1);
        count
    }

    #[test]
    fn what_reaches_into_a_rectangle_is_found_over_the_edge_of_a_square() {
        let mut store = GroundStore::new(GroundDetail::Walk);
        store.add(&square(DVec3::new(995.0, 0.0, 500.0), "grass", 0.0));
        assert_eq!(store.triangle_count(), 2);
        assert_eq!(
            (found(&store, 1002.0, 501.0), found(&store, 1010.0, 501.0)),
            (2, 0)
        );
        assert_eq!(store.pieces((0, 0)).len(), 1);
        assert_eq!(store.pieces((0, 0))[0].points.len(), 4);
    }

    #[test]
    fn what_is_seen_from_afar_only_carries_nobody() {
        let mut store = GroundStore::new(GroundDetail::Draw);
        store.add(&square(DVec3::ZERO, "far", 300.0));
        assert_eq!(found(&store, 1.0, 1.0), 0);
        assert_eq!(store.pieces((0, 0))[0].shades.len(), 4);
        let mut nothing = GroundStore::new(GroundDetail::None);
        nothing.add(&square(DVec3::ZERO, "grass", 0.0));
        assert_eq!(nothing.triangle_count(), 0);
    }
}
