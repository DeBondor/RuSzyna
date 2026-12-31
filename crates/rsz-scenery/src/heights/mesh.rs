// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/heightlayer.cpp (Pieces, SkirtDepth, BuildMesh, PaintOf)
//! The triangles of a tile of heights, and what is painted on them.
//!
//! A mesh takes every so many-th height, the *stride*. Skirts hang from its edges and hide the gaps to neighbours of another stride or level
//! and to the ground drawn from near.

use std::cmp::Reverse;

use rsz_core::glam::{DVec2, DVec3, Vec3};

use super::HeightTile;
use crate::Vertex;
use crate::heightmap::{Mesh, max_stride};

/// A part of a tile which is drawn on its own: the heights from one to another along both sides, by their numbers, both included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    /// The first ones, along x and along z.
    pub low: [usize; 2],
    /// The last ones.
    pub high: [usize; 2],
}

/// How the materials lie on a tile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Paint {
    /// Which materials of its palette, the most frequent first.
    pub entries: Vec<u8>,
    /// How many samples there are along a side of the tile.
    pub side: usize,
    /// For each of the materials the samples of the whole tile: 255 where it is that one. Empty where there is only one.
    pub weights: Vec<u8>,
}

/// The stride for a tile seen from a distance: its spacing grows as long as it stays within a part of the distance, `1 / detail`.
/// Two cells along a side are left at least.
pub fn draw_stride(cells: usize, spacing: f64, distance: f64, detail: f64) -> usize {
    let (edge, most) = (distance / detail, max_stride(cells));
    let mut stride = 1;
    while stride * 2 <= most && (stride * 2) as f64 * spacing <= edge {
        stride *= 2;
    }
    stride
}

/// The heights along a side at which a line at a multiple of so many metres falls on one, the ends included.
fn splits(corner: f64, spacing: f64, cells: usize, section: f64) -> Vec<usize> {
    let mut at = vec![0];
    if section > 0.0 {
        at.extend((1..cells).filter(|index| {
            let lines = (corner + *index as f64 * spacing) / section;
            (lines - lines.round()).abs() * section < 1e-3
        }));
    }
    at.push(cells);
    at
}

/// The grid of a piece at a stride.
struct Grid<'t> {
    tile: &'t HeightTile,
    piece: Piece,
    stride: usize,
    /// Cells along x and along z.
    count: [usize; 2],
}

impl<'t> Grid<'t> {
    fn new(tile: &'t HeightTile, piece: Piece, stride: usize) -> Self {
        let stride = stride.max(1);
        let count = |axis: usize| (piece.high[axis] - piece.low[axis]).div_ceil(stride);
        Self {
            tile,
            piece,
            stride,
            count: [count(0), count(1)],
        }
    }

    /// The number of a height of the tile, by its number in the grid.
    fn point(&self, axis: usize, index: usize) -> usize {
        (self.piece.low[axis] + index * self.stride).min(self.piece.high[axis])
    }

    /// The height, or that of `middle` for a hole and beyond the edge of the tile.
    fn height(&self, x: Option<usize>, z: Option<usize>, middle: f32) -> f64 {
        let found = x.zip(z).filter(|(x, z)| {
            let last = self.tile.cells();
            *x <= last && *z <= last && !self.tile.is_hole_at(*x, *z)
        });
        found.map_or(middle, |(x, z)| self.tile.at(x, z)).into()
    }

    /// From the differences over the stride, so that a coarse grid is lit as it is drawn; at the edges of the tile to one side only.
    fn normal(&self, x: usize, z: usize) -> Vec3 {
        let (last, middle) = (self.tile.cells(), self.tile.at(x, z));
        let slope = |at: usize, height: &dyn Fn(usize) -> f64| {
            let (first, end) = (at.saturating_sub(self.stride), (at + self.stride).min(last));
            if end > first {
                (height(end) - height(first)) / ((end - first) as f64 * f64::from(self.tile.spacing))
            } else {
                0.0
            }
        };
        let dx = slope(x, &|x| self.height(Some(x), Some(z), middle));
        let dz = slope(z, &|z| self.height(Some(x), Some(z), middle));
        Vec3::new(-dx as f32, 1.0, -dz as f32).normalize_or(Vec3::Y)
    }

    fn add(&self, mesh: &mut Mesh, [i, j]: [usize; 2], drop: f32, texture: DVec2) {
        let (x, z) = (self.point(0, i), self.point(1, j));
        let at = DVec2::new(x as f64, z as f64) * f64::from(self.tile.spacing) + self.tile.corner();
        let world = DVec3::new(at.x, self.tile.at(x, z).into(), at.y);
        mesh.low = mesh.low.min(world - DVec3::new(0.0, drop.into(), 0.0));
        mesh.high = mesh.high.max(world);
        let mut position = (world - mesh.origin).as_vec3();
        position.y -= drop;
        mesh.vertices.push(Vertex {
            position: position.to_array(),
            normal: self.normal(x, z).to_array(),
            uv: [(world.x - texture.x) as f32, (texture.y - world.z) as f32],
        });
    }

    /// Whether a cell has ground at all of its corners.
    fn is_whole(&self, i: usize, j: usize) -> bool {
        let is_hole = |i, j| self.tile.is_hole_at(self.point(0, i), self.point(1, j));
        !(is_hole(i, j) || is_hole(i + 1, j) || is_hole(i, j + 1) || is_hole(i + 1, j + 1))
    }

    /// The cells with ground and the skirts beside them: those at the lowest z, at the highest z, at the lowest x and at the highest x.
    fn indices(&self) -> Vec<u32> {
        let [columns, rows] = self.count;
        let row = columns as u32 + 1;
        let at = |i: usize, j: usize| j as u32 * row + i as u32;
        let mut indices = Vec::with_capacity((columns * rows + 2 * (columns + rows)) * 6);
        for j in 0..rows {
            for i in 0..columns {
                if self.is_whole(i, j) {
                    let [a, b, c, d] = [at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1)];
                    indices.extend([a, c, b, d, b, c]);
                }
            }
        }
        let mut under = at(0, rows + 1);
        let mut skirt = |count: usize,
                         edge: &dyn Fn(usize) -> u32,
                         cell: &dyn Fn(usize) -> (usize, usize),
                         turned: bool| {
            for index in 0..count {
                let (i, j) = cell(index);
                if !self.is_whole(i, j) {
                    continue;
                }
                let (a, b) = (edge(index), edge(index + 1));
                let (under_a, under_b) = (under + index as u32, under + index as u32 + 1);
                indices.extend(if turned {
                    [under_a, b, a, under_a, under_b, b]
                } else {
                    [a, b, under_a, b, under_b, under_a]
                });
            }
            under += count as u32 + 1;
        };
        let (last_column, last_row) = (columns.saturating_sub(1), rows.saturating_sub(1));
        skirt(columns, &|k| at(k, 0), &|k| (k, 0), false);
        skirt(columns, &|k| at(k, rows), &|k| (k, last_row), true);
        skirt(rows, &|k| at(0, k), &|k| (0, k), true);
        skirt(rows, &|k| at(columns, k), &|k| (last_column, k), false);
        indices
    }
}

impl HeightTile {
    /// All of it.
    pub fn whole(&self) -> Piece {
        Piece {
            low: [0; 2],
            high: [self.cells(); 2],
        }
    }

    /// Its pieces between the lines at multiples of so many metres which fall on its heights, so that each lies in one square of the scenery.
    pub fn pieces(&self, section: f64) -> Vec<Piece> {
        let (corner, spacing) = (self.corner(), f64::from(self.spacing));
        let xs = splits(corner.x, spacing, self.cells(), section);
        let zs = splits(corner.y, spacing, self.cells(), section);
        let along_z = zs.windows(2).flat_map(|z| {
            xs.windows(2).filter_map(move |x| match (x, z) {
                (&[x0, x1], &[z0, z1]) => Some(Piece {
                    low: [x0, z0],
                    high: [x1, z1],
                }),
                _ => None,
            })
        });
        along_z.collect()
    }

    /// The rectangle (x, z) a piece covers.
    pub fn bounds(&self, piece: Piece) -> (DVec2, DVec2) {
        let at =
            |[x, z]: [usize; 2]| self.corner() + DVec2::new(x as f64, z as f64) * f64::from(self.spacing);
        (at(piece.low), at(piece.high))
    }

    /// The piece with its numbers within the tile.
    fn within(&self, piece: Piece) -> Piece {
        let high = piece.high.map(|high| high.min(self.cells()));
        let low = [piece.low[0].min(high[0]), piece.low[1].min(high[1])];
        Piece { low, high }
    }

    /// How deep the skirts of a piece hang \[m\]: half a metre, twice as far as its edges leave those of a grid four times as coarse,
    /// and a twentieth of the spacing.
    pub fn skirt_depth(&self, stride: usize, piece: Piece) -> f32 {
        let Piece { low, high } = self.within(piece);
        let coarse = (stride * 4).max(1);
        let mut apart = 0.0_f64;
        let mut edge = |first: usize, last: usize, at: &dyn Fn(usize) -> usize| {
            let height = |k: usize| {
                let index = at(k);
                let known = self.heights.get(index).filter(|_| !self.is_hole(index));
                known.map(|height| f64::from(*height))
            };
            for start in (first..last).step_by(coarse) {
                let end = (start + coarse).min(last);
                let Some((a, b)) = height(start).zip(height(end)) else {
                    continue;
                };
                for k in start + 1..end {
                    let straight = a + (b - a) * (k - start) as f64 / (end - start) as f64;
                    apart = height(k).map_or(apart, |height| apart.max((height - straight).abs()));
                }
            }
        };
        edge(low[0], high[0], &|k| self.index(k, low[1]));
        edge(low[0], high[0], &|k| self.index(k, high[1]));
        edge(low[1], high[1], &|k| self.index(low[0], k));
        edge(low[1], high[1], &|k| self.index(high[0], k));
        (0.5 + 2.0 * apart + 0.05 * stride as f64 * f64::from(self.spacing)) as f32
    }

    /// The mesh of a piece with every `stride`-th height and the last ones, counted from `origin`, with skirts so deep. A cell with a hole at a
    /// corner is left out with the skirts beside it. The place in the texture is in metres from `texture` (x, z), `v` against z, as on a
    /// [`Heightmap`](crate::heightmap::Heightmap). There are no indices where nothing but holes is.
    pub fn mesh(&self, stride: usize, piece: Piece, depth: f32, origin: DVec3, texture: DVec2) -> Mesh {
        let grid = Grid::new(self, self.within(piece), stride);
        let [columns, rows] = grid.count;
        let mut mesh = Mesh {
            origin,
            vertices: Vec::with_capacity((columns + 1) * (rows + 1) + 2 * (columns + rows + 2)),
            indices: grid.indices(),
            low: DVec3::MAX,
            high: DVec3::MIN,
        };
        for j in 0..=rows {
            for i in 0..=columns {
                grid.add(&mut mesh, [i, j], 0.0, texture);
            }
        }
        for j in [0, rows] {
            for i in 0..=columns {
                grid.add(&mut mesh, [i, j], depth, texture);
            }
        }
        for i in [0, columns] {
            for j in 0..=rows {
                grid.add(&mut mesh, [i, j], depth, texture);
            }
        }
        mesh
    }

    /// What is painted on the tile drawn at a stride, with `most` materials at most. Those which can't be drawn are left out: `usable` tells by
    /// the number in the palette. Their places, and holes, take the first one. Without any which can be drawn there is no paint.
    pub fn paint(&self, stride: usize, usable: &dyn Fn(u8) -> bool, most: usize) -> Paint {
        let cells = self.cells();
        let stride = stride.max(1);
        let side = cells.div_ceil(stride) + 1;
        let samples = move || {
            let along = move |index: usize| (index * stride).min(cells);
            (0..side).flat_map(move |j| (0..side).map(move |i| self.index(along(i), along(j))))
        };
        // the material of a sample, `None` for a hole
        let material = |index: usize| {
            let colour = self.colour.get(index).copied();
            colour.filter(|_| !self.is_hole(index))
        };
        let mut counts = [0_usize; 256];
        for colour in samples().filter_map(material) {
            counts[usize::from(colour)] += 1;
        }
        let count = |entry: u8| counts[usize::from(entry)];
        let mut entries: Vec<u8> = (0..=u8::MAX)
            .filter(|entry| count(*entry) > 0 && usable(*entry))
            .collect();
        entries.sort_by_key(|entry| Reverse(count(*entry)));
        entries.truncate(most);
        let mut weights = Vec::new();
        if entries.len() >= 2 {
            let plane = side * side;
            weights.resize(plane * entries.len(), 0);
            for (sample, index) in samples().enumerate() {
                let slot =
                    material(index).and_then(|colour| entries.iter().position(|entry| *entry == colour));
                if let Some(weight) = weights.get_mut(slot.unwrap_or(0) * plane + sample) {
                    *weight = 255;
                }
            }
        }
        Paint {
            entries,
            side,
            weights,
        }
    }
}
