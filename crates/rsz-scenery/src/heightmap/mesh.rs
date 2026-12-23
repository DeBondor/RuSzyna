// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/heightmapterrain.cpp, editor/editorTerrainStreamer.cpp
//! What is drawn of a square, at a level of detail.
//!
//! A mesh takes every so many-th point of the grid, the *stride*. Along the edges hang skirts, which hide the gaps to neighbours
//! drawn with another stride.

use rsz_core::glam::{DVec2, DVec3, Vec3};

use super::TILE;
use super::tile::Tile;
use crate::Vertex;

/// The triangles of a square.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    /// What the vertices are relative to, in the world: the middle of the square, at height 0.
    pub origin: DVec3,
    /// The points of the grid, then those of the four skirts. The place in the texture is in metres from the corner of the pack,
    /// `v` against z; divided by the size of the material it is seamless for sizes which divide 4000 m. The tangent is
    /// the x axis, laid along the ground.
    pub vertices: Vec<Vertex>,
    /// Three for each triangle, counterclockwise as seen from the front.
    pub indices: Vec<u32>,
    /// The box around it, in the world, the skirts included.
    pub low: DVec3,
    /// See `low`.
    pub high: DVec3,
}

/// The largest stride a square with so many cells can be drawn with: two cells along a side are left at least.
pub fn max_stride(cells: usize) -> usize {
    let mut stride = 1;
    while stride * 4 <= cells {
        stride *= 2;
    }
    stride
}

/// The stride to draw a square with from a distance in metres. `detail` is how many times farther than its cells are large it is
/// looked at, 120 in the original; less is coarser. The stride it is drawn with now stays while it is nearly right, so that
/// a camera which stands at a border doesn't make it flicker.
pub fn wanted_stride(tile: &Tile, distance: f64, detail: f64, now: Option<usize>) -> usize {
    let (spacing, most) = (tile.spacing(), max_stride(tile.cells));
    let stride = |distance: f64| {
        let mut stride = 1;
        while stride * 2 <= most && (stride * 2) as f64 * spacing <= distance / detail.max(10.0) {
            stride *= 2;
        }
        stride
    };
    match now {
        Some(now) if (stride(distance * 0.85)..=stride(distance * 1.15)).contains(&now) => now,
        _ => stride(distance),
    }
}

impl Tile {
    /// The mesh with every `stride`-th point. `outside` tells the height at a point of another square, for the light along the
    /// edges; where it knows none, that of the edge is taken.
    pub fn mesh(&self, stride: usize, outside: &dyn Fn(DVec2) -> Option<f64>) -> Mesh {
        let builder = Builder {
            tile: self,
            stride: stride.clamp(1, max_stride(self.cells)),
            outside,
        };
        builder.build()
    }
}

struct Builder<'t> {
    tile: &'t Tile,
    stride: usize,
    outside: &'t dyn Fn(DVec2) -> Option<f64>,
}

impl Builder<'_> {
    /// Cells of the mesh along a side.
    fn count(&self) -> usize {
        self.tile.cells.div_ceil(self.stride)
    }

    /// The number of a point of the mesh in the grid.
    fn point(&self, index: usize) -> usize {
        (index * self.stride).min(self.tile.cells)
    }

    fn build(&self) -> Mesh {
        let count = self.count();
        let skirt = self.skirt();
        let corner = self.tile.key.corner();
        let middle = corner + DVec2::splat(TILE / 2.0);
        let mut mesh = Mesh {
            origin: DVec3::new(middle.x, 0.0, middle.y),
            vertices: Vec::with_capacity((count + 1) * (count + 5)),
            indices: self.indices(),
            low: DVec3::MAX,
            high: DVec3::MIN,
        };
        for z in 0..=count {
            for x in 0..=count {
                self.add(&mut mesh, self.point(x), self.point(z), 0.0);
            }
        }
        let last = self.tile.cells;
        for index in 0..=count {
            self.add(&mut mesh, self.point(index), 0, skirt);
        }
        for index in 0..=count {
            self.add(&mut mesh, self.point(index), last, skirt);
        }
        for index in 0..=count {
            self.add(&mut mesh, 0, self.point(index), skirt);
        }
        for index in 0..=count {
            self.add(&mut mesh, last, self.point(index), skirt);
        }
        mesh.low.y -= f64::from(skirt);
        mesh
    }

    fn add(&self, mesh: &mut Mesh, x: usize, z: usize, drop: f32) {
        let spacing = self.tile.spacing();
        let place = self.tile.key.corner() + DVec2::new(x as f64, z as f64) * spacing;
        let world = DVec3::new(place.x, f64::from(self.tile.at(x, z)), place.y);
        mesh.low = mesh.low.min(world);
        mesh.high = mesh.high.max(world);
        let mut position = (world - mesh.origin).as_vec3();
        position.y -= drop;
        let pack = self.tile.key.pack().corner();
        mesh.vertices.push(Vertex {
            position: position.to_array(),
            normal: self.normal(x as i64, z as i64).to_array(),
            uv: [(place.x - pack.x) as f32, (pack.y - place.y) as f32],
        });
    }

    /// The height at a point of the grid, which may be on a neighbour.
    fn height(&self, x: i64, z: i64) -> f64 {
        let last = self.tile.cells as i64;
        if (0..=last).contains(&x) && (0..=last).contains(&z) {
            return f64::from(self.tile.at(x as usize, z as usize));
        }
        let place = self.tile.key.corner() + DVec2::new(x as f64, z as f64) * self.tile.spacing();
        (self.outside)(place).unwrap_or_else(|| {
            f64::from(
                self.tile
                    .at(x.clamp(0, last) as usize, z.clamp(0, last) as usize),
            )
        })
    }

    /// From the differences over the stride, so that a coarse grid is lit as it is drawn.
    fn normal(&self, x: i64, z: i64) -> Vec3 {
        let stride = self.stride as i64;
        let run = 2.0 * self.stride as f64 * self.tile.spacing();
        let dx = (self.height(x + stride, z) - self.height(x - stride, z)) / run;
        let dz = (self.height(x, z + stride) - self.height(x, z - stride)) / run;
        Vec3::new(-dx as f32, 1.0, -dz as f32).normalize_or(Vec3::Y)
    }

    /// How deep the skirts hang: below the edge of a neighbour with a coarser grid.
    fn skirt(&self) -> f32 {
        let (tile, cells) = (self.tile, self.tile.cells);
        let coarse = (self.stride * 4).min(cells).max(1);
        let mut apart = 0.0_f64;
        let mut edge = |height: &dyn Fn(usize) -> f32| {
            for start in (0..cells).step_by(coarse) {
                let end = (start + coarse).min(cells);
                let (a, b) = (f64::from(height(start)), f64::from(height(end)));
                for index in start + 1..end {
                    let straight = a + (b - a) * (index - start) as f64 / (end - start) as f64;
                    apart = apart.max((f64::from(height(index)) - straight).abs());
                }
            }
        };
        edge(&|index| tile.at(index, 0));
        edge(&|index| tile.at(index, cells));
        edge(&|index| tile.at(0, index));
        edge(&|index| tile.at(cells, index));
        (0.5 + 2.0 * apart + 0.05 * self.stride as f64 * tile.spacing()) as f32
    }

    /// The triangles, without those of the cells which are cut out as a whole and of the skirts beside them.
    fn indices(&self) -> Vec<u32> {
        let count = self.count();
        let row = count as u32 + 1;
        let at = |x: usize, z: usize| z as u32 * row + x as u32;
        let is_cut = |x: usize, z: usize| {
            let from = (self.point(x), self.point(z));
            self.tile.is_cut(from, (self.point(x + 1), self.point(z + 1)))
        };
        let mut indices = Vec::with_capacity(count * count * 6 + count * 24);
        for z in 0..count {
            for x in 0..count {
                if is_cut(x, z) {
                    continue;
                }
                let [a, b, c, d] = [at(x, z), at(x + 1, z), at(x, z + 1), at(x + 1, z + 1)];
                indices.extend([a, c, b, d, b, c]);
            }
        }
        let mut skirt = |number: u32, edge: &dyn Fn(usize) -> u32, cell: &dyn Fn(usize) -> (usize, usize)| {
            let first = row * row + number * row;
            for index in 0..count {
                let (x, z) = cell(index);
                if is_cut(x, z) {
                    continue;
                }
                let (a, b) = (edge(index), edge(index + 1));
                let (under_a, under_b) = (first + index as u32, first + index as u32 + 1);
                indices.extend(match number {
                    0 | 3 => [a, b, under_a, b, under_b, under_a],
                    _ => [under_a, b, a, under_a, under_b, b],
                });
            }
        };
        let last = count.saturating_sub(1);
        skirt(0, &|index| at(index, 0), &|index| (index, 0));
        skirt(1, &|index| at(index, count), &|index| (index, last));
        skirt(2, &|index| at(0, index), &|index| (0, index));
        skirt(3, &|index| at(count, index), &|index| (last, index));
        indices
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heightmap::{TileHoles, TileKey};

    fn hills(key: TileKey) -> Tile {
        let mut tile = Tile::flat(key, 5.0, 0.0);
        let side = tile.side();
        for (index, height) in tile.heights.iter_mut().enumerate() {
            let place = key.corner() + DVec2::new((index % side) as f64, (index / side) as f64) * 5.0;
            *height = (place.x * 0.1 + (place.y * 0.02).sin() * 4.0) as f32;
        }
        tile
    }

    fn corners(mesh: &Mesh) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        let triangles = mesh.indices.as_chunks::<3>().0.iter();
        triangles.map(|triangle| triangle.map(|index| Vec3::from(mesh.vertices[index as usize].position)))
    }

    #[test]
    fn a_mesh_covers_its_square_at_every_level() {
        let tile = hills(TileKey { x: 2, z: -3 });
        assert_eq!(max_stride(tile.cells), 16);
        assert_eq!([1, 3, 4, 125].map(max_stride), [1, 1, 2, 32]);
        for stride in [1, 2, 4, 8, 16, 99] {
            let mesh = tile.mesh(stride, &|_| None);
            let count = 50_usize.div_ceil(stride.min(16));
            assert_eq!(mesh.vertices.len(), (count + 1) * (count + 5));
            assert_eq!(mesh.indices.len(), count * count * 6 + count * 24);
            let grid = corners(&mesh).take(count * count * 2);
            let area: f32 = grid
                .map(|[a, b, c]| {
                    let across = (b - a).cross(c - a);
                    assert!(across.y > 0.0);
                    across.y / 2.0
                })
                .sum();
            assert!((area - 62_500.0).abs() < 1.0, "{area}");
            // the skirts face outwards
            for [a, b, c] in corners(&mesh).skip(count * count * 2) {
                let middle = (a + b + c) / 3.0;
                assert!((b - a).cross(c - a).dot(Vec3::new(middle.x, 0.0, middle.z)) > 0.0);
            }
            assert_eq!((mesh.low.x, mesh.high.z), (500.0, -500.0));
        }
        let fine = tile.mesh(1, &|_| None);
        assert_eq!(fine.vertices[51 + 1].uv, [505.0, -3255.0]);
        assert_eq!(fine.origin, DVec3::new(625.0, 0.0, -625.0));
    }

    #[test]
    fn neighbours_are_lit_alike_along_their_edge() {
        let (west, east) = (hills(TileKey { x: 0, z: 0 }), hills(TileKey { x: 1, z: 0 }));
        let on = |tile: Tile| move |place| tile.contains(place).then(|| tile.height_of_grid(place));
        let a = west.mesh(2, &on(east.clone()));
        let b = east.mesh(2, &on(west));
        for row in 1..25 {
            let (a, b) = (a.vertices[row * 26 + 25], b.vertices[row * 26]);
            assert_eq!(a.position[1], b.position[1]);
            for (a, b) in a.normal.iter().zip(b.normal) {
                assert!((a - b).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn holes_are_left_out_with_their_skirts() {
        let mut tile = Tile::flat(TileKey::default(), 5.0, 0.0);
        let side = 51;
        // two cells at the southern edge
        let cut = |index: usize| (10..=12).contains(&(index % side)) && index / side <= 1;
        tile.holes = Some(TileHoles {
            side,
            mask: (0..side * side).map(|index| if cut(index) { 255 } else { 0 }).collect(),
        });
        let full = 50 * 50 * 6 + 50 * 24;
        assert_eq!(tile.mesh(1, &|_| None).indices.len(), full - 2 * 6 - 2 * 6);
        // a coarser cell which is cut in part stays
        assert_eq!(tile.mesh(2, &|_| None).indices.len(), 25 * 25 * 6 + 25 * 24);
    }

    #[test]
    fn the_stride_grows_with_the_distance_and_does_not_flicker() {
        let tile = Tile::flat(TileKey::default(), 2.0, 0.0);
        let stride = |distance, now| wanted_stride(&tile, distance, 120.0, now);
        assert_eq!(stride(0.0, None), 1);
        assert_eq!(stride(479.0, None), 1);
        assert_eq!(stride(480.0, None), 2);
        assert_eq!(stride(1e9, None), 32);
        assert_eq!((stride(500.0, Some(1)), stride(460.0, Some(2))), (1, 2));
        assert_eq!((stride(600.0, Some(1)), stride(400.0, Some(2))), (2, 1));
    }
}
