// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/heightlayer.cpp
//! Making the heights of a scenery out of its ground.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use rayon::prelude::*;
use rsz_core::glam::{DVec2, DVec3, Vec3};

use super::{
    COARSEST_LEVEL, FINEST_LEVEL, FINEST_SIDE, HEIGHTMAP_SPACING, HOLE, HeightTile, MOST_MATERIALS,
    PLANE_HALF, TRIANGLE_SPACING, corner_of, side_of,
};
use crate::heightmap::{TILE, Tile, TileKey};
use crate::planet::{FaceCell, PLANE_FACE, TileId};

/// The finest tiles along a side of the plane.
const FINEST_COUNT: i32 = 1 << FINEST_LEVEL;
/// How far beside a triangle or a square a point still counts as reached, against the rounding of its bounds \[m\].
const REACH: f64 = 1e-6;
/// How far outside of a triangle a point still counts as on it, as a part of the triangle: a point on an edge two triangles share is
/// on one of them, whichever way it is rounded.
const ON_EDGE: f64 = 1e-9;
/// How many tiles each thread makes at a time.
const TILES_PER_THREAD: usize = 4;

/// Triangles of one material, in the world.
#[derive(Clone, Debug, PartialEq)]
pub struct Surface {
    /// The number of the material in the list given to [`build`].
    pub material: u32,
    /// What the corners are counted from.
    pub origin: DVec3,
    /// Three corners for each triangle.
    pub corners: Vec<[f32; 3]>,
}

impl Surface {
    fn triangle(&self, number: u32) -> [DVec3; 3] {
        let corners = self.corners.as_chunks::<3>().0.get(number as usize);
        let corners = corners.copied().unwrap_or_default();
        corners.map(|corner| self.origin + Vec3::from(corner).as_dvec3())
    }
}

/// Reads a square of a terrain of heights.
type ReadSquare<'a> = dyn Fn(TileKey) -> Option<Arc<Tile>> + Sync + 'a;

/// The terrain of heights of a scenery.
#[derive(Clone, Copy)]
pub struct HeightSource<'a> {
    /// The squares there are.
    pub squares: &'a [TileKey],
    /// Reads a square; `None` for one which can't be read. Many threads ask at once.
    pub read: &'a ReadSquare<'a>,
    /// The material of each layer.
    pub layers: &'a [String],
}

/// Which of the finest tiles it is: along x and along z of the plane.
type Finest = (i32, i32);

/// A triangle, by the number of its surface and its own in it.
type TriangleRef = (u32, u32);

/// The finest tiles from one coordinate to another, those whose edges it only touches included.
fn finest_span(low: f64, high: f64) -> std::ops::RangeInclusive<i32> {
    let first = ((low + PLANE_HALF - REACH) / FINEST_SIDE).floor() as i32;
    let last = ((high + PLANE_HALF + REACH) / FINEST_SIDE).floor() as i32;
    first.max(0)..=last.min(FINEST_COUNT - 1)
}

fn finest_tile((i, j): Finest) -> Option<TileId> {
    let cell = FaceCell {
        face: PLANE_FACE,
        i: u32::try_from(i).ok()?,
        j: u32::try_from(j).ok()?,
    };
    TileId::from_cell(cell, FINEST_LEVEL)
}

fn finest_of(tile: TileId) -> Finest {
    let cell = tile.cell();
    (cell.i as i32, cell.j as i32)
}

/// The height of a triangle at a point. `None` beside it, and for one which stands upright.
fn triangle_height([a, b, c]: &[DVec3; 3], x: f64, z: f64) -> Option<f64> {
    let (ux, uz) = (b.x - a.x, b.z - a.z);
    let (vx, vz) = (c.x - a.x, c.z - a.z);
    let den = ux * vz - vx * uz;
    if den.abs() < 1e-9 {
        return None;
    }
    let (wx, wz) = (x - a.x, z - a.z);
    let s = (wx * vz - vx * wz) / den;
    let t = (ux * wz - wx * uz) / den;
    let is_on = s >= -ON_EDGE && t >= -ON_EDGE && s + t <= 1.0 + ON_EDGE;
    is_on.then_some(a.y + s * (b.y - a.y) + t * (c.y - a.y))
}

/// What is at a point of a tile being made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Cover {
    #[default]
    Nothing,
    Triangle,
    Heightmap,
}

#[derive(Clone, Copy, Debug, Default)]
struct Point {
    height: f64,
    material: u32,
    cover: Cover,
}

/// A tile being made.
struct Grid {
    side: usize,
    spacing: f64,
    low: DVec2,
    points: Vec<Point>,
}

impl Grid {
    fn new(tile: TileId, side: usize) -> Self {
        Self {
            side,
            spacing: side_of(tile.level()) / (side - 1) as f64,
            low: corner_of(tile),
            points: vec![Point::default(); side * side],
        }
    }

    /// The points from one coordinate to another, the corner of the tile being at the third.
    fn span(&self, low: f64, high: f64, corner: f64) -> std::ops::Range<usize> {
        let first = ((low - corner) / self.spacing - REACH).ceil().max(0.0);
        let last = ((high - corner) / self.spacing + REACH).floor();
        if last < 0.0 {
            return 0..0;
        }
        first as usize..(last as usize + 1).min(self.side)
    }

    /// Lays a triangle over the points it covers, where it is the highest one and no height map is.
    fn add(&mut self, triangle: &[DVec3; 3], material: u32) {
        let [a, b, c] = triangle;
        let (low, high) = (a.min(*b).min(*c), a.max(*b).max(*c));
        let columns = self.span(low.x, high.x, self.low.x);
        for row in self.span(low.z, high.z, self.low.y) {
            let z = self.low.y + row as f64 * self.spacing;
            for column in columns.clone() {
                let x = self.low.x + column as f64 * self.spacing;
                let Some(point) = self.points.get_mut(row * self.side + column) else {
                    continue;
                };
                if point.cover == Cover::Heightmap {
                    continue;
                }
                let Some(height) = triangle_height(triangle, x, z) else {
                    continue;
                };
                if point.cover == Cover::Nothing || height > point.height {
                    *point = Point {
                        height,
                        material,
                        cover: Cover::Triangle,
                    };
                }
            }
        }
    }

    /// The materials of the points, the most frequent first, and which of them each point has. Those there is no room for take the first.
    fn palette(&self) -> (Vec<u32>, Vec<u8>) {
        let covered = |point: &&Point| point.cover != Cover::Nothing;
        let mut counts: BTreeMap<u32, usize> = BTreeMap::new();
        for point in self.points.iter().filter(covered) {
            *counts.entry(point.material).or_default() += 1;
        }
        let mut ranking: Vec<(u32, usize)> = counts.into_iter().collect();
        ranking.sort_by_key(|(material, count)| (Reverse(*count), *material));
        ranking.truncate(MOST_MATERIALS);
        let palette: Vec<u32> = ranking.into_iter().map(|(material, _)| material).collect();
        let numbers: HashMap<u32, u8> = palette.iter().copied().zip(0..=u8::MAX).collect();
        let colour = self.points.iter().map(|point| {
            let known = covered(&point).then(|| numbers.get(&point.material));
            known.flatten().copied().unwrap_or(0)
        });
        let colour = colour.collect();
        (palette, colour)
    }

    /// The tile. `None` without any ground.
    fn finish(self, id: TileId) -> Option<HeightTile> {
        let first = self.points.iter().find(|point| point.cover != Cover::Nothing)?;
        // a hole takes the height before it, so that it makes neither the range nor the steps between the heights larger
        let mut before = first.height as f32;
        let (mut low, mut high) = (before, before);
        let mut holes = Vec::new();
        if self.points.iter().any(|point| point.cover == Cover::Nothing) {
            holes.resize(self.points.len(), 0);
        }
        let mut heights = Vec::with_capacity(self.points.len());
        for (index, point) in self.points.iter().enumerate() {
            if point.cover == Cover::Nothing {
                if let Some(hole) = holes.get_mut(index) {
                    *hole = HOLE;
                }
            } else {
                before = point.height as f32;
                (low, high) = (low.min(before), high.max(before));
            }
            heights.push(before);
        }
        let (palette, colour) = self.palette();
        Some(HeightTile {
            id,
            side: self.side,
            spacing: self.spacing as f32,
            heights,
            palette,
            colour,
            holes,
            low,
            high,
        })
    }
}

/// The layer painted the most at the sample nearest to a point, as its place among the layers of the square.
fn painted_slot(tile: &Tile, point: DVec2) -> usize {
    let Some(paint) = &tile.paint else { return 0 };
    let last = paint.side.saturating_sub(1);
    let sample = |along: f64| (along / TILE * last as f64).round().clamp(0.0, last as f64) as usize;
    let local = point - tile.key.corner();
    let at = sample(local.y) * paint.side + sample(local.x);
    let weight = |slot: usize| {
        let index = slot * paint.side * paint.side + at;
        paint.weights.get(index).copied().unwrap_or(0)
    };
    let mut best = 0;
    for slot in 1..tile.layers.len() {
        if weight(slot) > weight(best) {
            best = slot;
        }
    }
    best
}

struct Builder<'a> {
    surfaces: &'a [Surface],
    terrain: Option<HeightSource<'a>>,
    /// The materials of the layers of the terrain of heights.
    layers: Vec<u32>,
    triangles: HashMap<Finest, Vec<TriangleRef>>,
    squares: HashMap<Finest, Vec<TileKey>>,
    /// The finest tiles with something in them, in the order the levels are gone through.
    order: Vec<TileId>,
    /// How many of them were made, and those not used yet, the next one last.
    made: usize,
    waiting: Vec<(TileId, Option<HeightTile>)>,
}

impl Builder<'_> {
    fn sort_triangles(&mut self) {
        for (surface, number) in self.surfaces.iter().zip(0_u32..) {
            for triangle in 0..(surface.corners.len() / 3) as u32 {
                let [a, b, c] = surface.triangle(triangle);
                let (low, high) = (a.min(b).min(c), a.max(b).max(c));
                if !(low.is_finite() && high.is_finite()) {
                    continue;
                }
                for j in finest_span(low.z, high.z) {
                    for i in finest_span(low.x, high.x) {
                        self.triangles.entry((i, j)).or_default().push((number, triangle));
                    }
                }
            }
        }
    }

    fn sort_squares(&mut self) {
        for key in self.terrain.iter().flat_map(|terrain| terrain.squares) {
            let low = key.corner();
            for j in finest_span(low.y, low.y + TILE) {
                for i in finest_span(low.x, low.x + TILE) {
                    self.squares.entry((i, j)).or_default().push(*key);
                }
            }
        }
    }

    fn is_reached(&self, tile: TileId) -> bool {
        let key = finest_of(tile);
        self.squares.contains_key(&key) || self.triangles.contains_key(&key)
    }

    fn list(&mut self, tile: TileId) {
        if tile.level() < FINEST_LEVEL {
            for child in tile.children().into_iter().flatten() {
                self.list(child);
            }
        } else if self.is_reached(tile) {
            self.order.push(tile);
        }
    }

    /// The finest tiles come in the order they were listed in, so the next one is made with others on all threads.
    fn take(&mut self, tile: TileId) -> Option<HeightTile> {
        if self.waiting.is_empty() {
            let most = rayon::current_num_threads() * TILES_PER_THREAD;
            let end = (self.made + most).min(self.order.len());
            let next = self.order.get(self.made..end).unwrap_or_default();
            let this = &*self;
            let mut made: Vec<_> = next.par_iter().map(|tile| (*tile, this.sample(*tile))).collect();
            made.reverse();
            (self.waiting, self.made) = (made, end);
        }
        let (made, heights) = self.waiting.pop()?;
        debug_assert_eq!(
            made, tile,
            "the tiles are asked for in the order they were listed in"
        );
        heights
    }

    /// Gives all tiles below this one, and hands this one back.
    fn build(&mut self, tile: TileId, give: &mut dyn FnMut(HeightTile)) -> Option<HeightTile> {
        if tile.level() == FINEST_LEVEL {
            return if self.is_reached(tile) {
                self.take(tile)
            } else {
                None
            };
        }
        let children = tile.children()?.map(|child| self.build(child, give));
        let whole = halve(tile, &children);
        children.into_iter().flatten().for_each(give);
        whole
    }

    /// One of the finest tiles: the height map where it reaches, triangles elsewhere.
    fn sample(&self, tile: TileId) -> Option<HeightTile> {
        let key = finest_of(tile);
        let squares = self.squares.get(&key);
        let spacing = if squares.is_some() {
            HEIGHTMAP_SPACING
        } else {
            TRIANGLE_SPACING
        };
        let mut grid = Grid::new(tile, (FINEST_SIDE / spacing).round() as usize + 1);
        if let (Some(squares), Some(terrain)) = (squares, &self.terrain) {
            self.lay_heights(&mut grid, squares, terrain);
        }
        for (surface, triangle) in self.triangles.get(&key).into_iter().flatten() {
            if let Some(surface) = self.surfaces.get(*surface as usize) {
                grid.add(&surface.triangle(*triangle), surface.material);
            }
        }
        grid.finish(tile)
    }

    fn lay_heights(&self, grid: &mut Grid, keys: &[TileKey], terrain: &HeightSource<'_>) {
        let read = keys.iter().filter_map(|key| Some((*key, (terrain.read)(*key)?)));
        let squares: HashMap<TileKey, Arc<Tile>> = read.collect();
        let (side, spacing, low) = (grid.side, grid.spacing, grid.low);
        for (index, point) in grid.points.iter_mut().enumerate() {
            let place = low + DVec2::new((index % side) as f64, (index / side) as f64) * spacing;
            // the square it is in, or the first of those whose edge it is on
            let TileKey { x, z } = TileKey::at(place);
            let around = [(x, z), (x - 1, z), (x, z - 1), (x - 1, z - 1)];
            let found = around.iter().find_map(|(x, z)| {
                let square = squares.get(&TileKey { x: *x, z: *z })?;
                square.contains(place).then_some(square)
            });
            // one cut out there leaves the point to the triangles
            let Some((square, height)) = found.and_then(|square| Some((square, square.height(place)?)))
            else {
                continue;
            };
            let layer = square.layers.get(painted_slot(square, place));
            let material = layer.and_then(|layer| self.layers.get(usize::from(*layer)));
            *point = Point {
                height,
                material: material.or(self.layers.first()).copied().unwrap_or(0),
                cover: Cover::Heightmap,
            };
        }
    }
}

/// A tile of its quarters with every other of their heights; a hole where they have one, or aren't there. Along the edges between them the
/// first which has ground gives it.
fn halve(tile: TileId, children: &[Option<HeightTile>; 4]) -> Option<HeightTile> {
    let side = children.iter().flatten().map(|child| child.side).max()?;
    let parent = tile.cell();
    // by their place, 2 z + x
    let mut quarters: [Option<&HeightTile>; 4] = [None; 4];
    for child in children.iter().flatten() {
        let cell = child.id.cell();
        let place = 2 * (cell.j - 2 * parent.j) + (cell.i - 2 * parent.i);
        if let Some(quarter) = quarters.get_mut(place as usize) {
            *quarter = Some(child);
        }
    }
    let mut grid = Grid::new(tile, side);
    let half = (side - 1) / 2;
    for (index, point) in grid.points.iter_mut().enumerate() {
        let (x, z) = (index % side, index / side);
        let found = quarters.iter().enumerate().find_map(|(place, quarter)| {
            let child = (*quarter)?;
            let x = x.checked_sub((place % 2) * half).filter(|x| *x <= half)?;
            let z = z.checked_sub((place / 2) * half).filter(|z| *z <= half)?;
            // it has as many heights as the whole tile, or half as many at the same spacing
            let ratio = child.cells() / half;
            let at = child.index(x * ratio, z * ratio);
            let material = child.palette.get(usize::from(*child.colour.get(at)?))?;
            (!child.is_hole(at)).then_some(Point {
                height: f64::from(*child.heights.get(at)?),
                material: *material,
                cover: Cover::Triangle,
            })
        });
        *point = found.unwrap_or_default();
    }
    grid.finish(tile)
}

/// Makes the heights of all levels and gives them tile by tile, the four of a level before the one they make up. The materials of the terrain
/// of heights are added to the list the surfaces count theirs in.
///
/// It runs on the threads of rayon it is called on; what comes out is the same on any number of them.
pub fn build(
    surfaces: &[Surface],
    terrain: Option<HeightSource<'_>>,
    materials: &mut Vec<String>,
    give: &mut dyn FnMut(HeightTile),
) {
    let layers = terrain.iter().flat_map(|terrain| terrain.layers);
    let layers = layers.map(|layer| {
        let known = materials.iter().position(|material| material == layer);
        known.unwrap_or_else(|| {
            materials.push(layer.clone());
            materials.len() - 1
        }) as u32
    });
    let layers = layers.collect();
    let mut builder = Builder {
        surfaces,
        terrain,
        layers,
        triangles: HashMap::new(),
        squares: HashMap::new(),
        order: Vec::new(),
        made: 0,
        waiting: Vec::new(),
    };
    builder.sort_triangles();
    builder.sort_squares();
    let finest = builder.triangles.keys().chain(builder.squares.keys());
    let tops = finest.filter_map(|key| finest_tile(*key)?.parent_at(COARSEST_LEVEL));
    let tops: std::collections::BTreeSet<TileId> = tops.collect();
    for top in &tops {
        builder.list(*top);
    }
    for top in tops {
        if let Some(tile) = builder.build(top, give) {
            give(tile);
        }
    }
}
