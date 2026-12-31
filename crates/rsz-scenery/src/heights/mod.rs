// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/heightlayer.h
//! The ground of a scenery as heights, in seven levels, each half as fine as the one below it: what [`far`](crate::far) terrain is made of.
//!
//! The finest tiles are 1024 m wide and have a height every 4 m where the ground is made of triangles, every 2 m where it is a
//! [`Heightmap`](crate::heightmap::Heightmap); the coarsest are 65 km wide. A height is that of the highest surface there, the material the
//! one on top. Where there is nothing is a hole. Neighbours share the heights along their edges.
//!
//! [`build`] makes the levels of the triangles of the terrain files ([`is_terrain_file`]) and of a terrain of heights, on the threads of
//! rayon the caller runs it on; the result doesn't depend on how many there are. [`HeightsFile`] keeps them in a file and reads them
//! tile by tile, [`HeightTile::mesh`] makes them into triangles.

mod build;
mod code;
mod drawn;
mod file;
mod mesh;

pub use build::{HeightSource, Surface, build};
pub use drawn::DrawnSections;
pub(crate) use file::VERSION as HEIGHTS_VERSION;
pub use file::{HeightsFile, LevelSummary, Summary, write_heights};
pub use mesh::{Paint, Piece, draw_stride};

use rsz_core::glam::DVec2;

use crate::planet::{PLANE_SIDE, SURROUNDINGS_LEVEL, TileId};

/// The level of the finest tiles, 1024 m wide.
pub const FINEST_LEVEL: u8 = SURROUNDINGS_LEVEL;
/// The level of the coarsest tiles, 65 km wide.
pub const COARSEST_LEVEL: u8 = 7;
/// How many levels there are.
pub const LEVELS: u8 = FINEST_LEVEL - COARSEST_LEVEL + 1;
/// From one height to the next in the finest tiles made of triangles \[m\].
pub const TRIANGLE_SPACING: f64 = 4.0;
/// The same where a terrain of heights reaches into the tile.
pub const HEIGHTMAP_SPACING: f64 = 2.0;
/// The most materials of a tile, for a byte tells which it is.
pub const MOST_MATERIALS: usize = 256;

/// Half of the side of the plane, and the side of the finest tiles \[m\].
const PLANE_HALF: f64 = (PLANE_SIDE / 2 / 1_000_000) as f64;
const FINEST_SIDE: f64 = 1024.0;
/// What stands for a hole.
const HOLE: u8 = 255;

/// A tile of the heights. Its rows go along x from the corner with the lowest coordinates, one after another along z.
#[derive(Clone, Debug, PartialEq)]
pub struct HeightTile {
    /// Which one it is, one of the plane.
    pub id: TileId,
    /// How many heights there are along a side, those of both edges included; two at least.
    pub side: usize,
    /// From one to the next \[m\].
    pub spacing: f32,
    /// The heights \[m\]. One in a hole has no meaning.
    pub heights: Vec<f32>,
    /// The materials on it, numbers of [`HeightsFile::materials`], the most frequent first.
    pub palette: Vec<u32>,
    /// The material on top at each height, a number of the palette.
    pub colour: Vec<u8>,
    /// 255 where there is no ground, 0 elsewhere; empty for a tile without holes.
    pub holes: Vec<u8>,
    /// The lowest height.
    pub low: f32,
    /// The highest one.
    pub high: f32,
}

/// Whether the shapes of a file are ground the heights are made of: those of `_ter.scm` and `.txtf`, and of the `.btf` which stands for a
/// `.txtf` where that is gone. Shapes in other files never are, for buildings among them would turn into hills.
pub fn is_terrain_file(name: &str) -> bool {
    let ends = |end: &str| {
        let from = name.len().checked_sub(end.len());
        from.and_then(|from| name.as_bytes().get(from..))
            .is_some_and(|tail| tail.eq_ignore_ascii_case(end.as_bytes()))
    };
    ends("_ter.scm") || ends(".txtf") || ends(".btf")
}

/// The side of the tiles of a level \[m\].
pub fn side_of(level: u8) -> f64 {
    FINEST_SIDE * 2.0_f64.powi(i32::from(FINEST_LEVEL) - i32::from(level))
}

/// The corner of a tile of the plane with the lowest coordinates (x, z).
pub fn corner_of(tile: TileId) -> DVec2 {
    let (cell, side) = (tile.cell(), side_of(tile.level()));
    DVec2::new(f64::from(cell.i), f64::from(cell.j)) * side - DVec2::splat(PLANE_HALF)
}

impl HeightTile {
    /// Its corner with the lowest coordinates (x, z).
    pub fn corner(&self) -> DVec2 {
        corner_of(self.id)
    }

    /// How many cells there are along a side.
    pub fn cells(&self) -> usize {
        self.side.saturating_sub(1)
    }

    fn index(&self, x: usize, z: usize) -> usize {
        z * self.side + x
    }

    fn at(&self, x: usize, z: usize) -> f32 {
        self.heights.get(self.index(x, z)).copied().unwrap_or(0.0)
    }

    /// Whether there is no ground at a height, by its number.
    pub fn is_hole(&self, index: usize) -> bool {
        self.holes.get(index).is_some_and(|hole| *hole != 0)
    }

    fn is_hole_at(&self, x: usize, z: usize) -> bool {
        self.is_hole(self.index(x, z))
    }

    /// The height at a point (x, z), on the triangles between the heights. `None` outside of the tile, and where a corner of the triangle
    /// is a hole.
    pub fn height(&self, point: DVec2) -> Option<f64> {
        let cells = self.cells();
        let at = (point - self.corner()) / f64::from(self.spacing);
        let inside = at.cmpge(DVec2::ZERO).all() && at.cmple(DVec2::splat(cells as f64)).all();
        if cells == 0 || !inside {
            return None;
        }
        let (x, z) = ((at.x as usize).min(cells - 1), (at.y as usize).min(cells - 1));
        let t = at - DVec2::new(x as f64, z as f64);
        let height = |x: usize, z: usize| (!self.is_hole_at(x, z)).then(|| f64::from(self.at(x, z)));
        // a cell is cut from its corner (x, z + 1) to (x + 1, z), as the squares of a height map are
        Some(if t.x + t.y <= 1.0 {
            let near = height(x, z)?;
            near + t.x * (height(x + 1, z)? - near) + t.y * (height(x, z + 1)? - near)
        } else {
            let far = height(x + 1, z + 1)?;
            far + (1.0 - t.x) * (height(x, z + 1)? - far) + (1.0 - t.y) * (height(x + 1, z)? - far)
        })
    }
}

#[cfg(test)]
mod tests;
