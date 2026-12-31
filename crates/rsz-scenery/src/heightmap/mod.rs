// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/heightmapterrain.h
//! Ground as a grid of heights: `heightmap_terrain <name> endheightmap_terrain`.
//!
//! The folder `terrain/<name>/` has a description, `terrain.yaml`, and packs of 16 x 16 squares, `<x>_<z>.tch`. A square is 250 m
//! wide, with its own spacing between the points, up to eight materials painted over it, holes for the mouths of tunnels, and
//! grass.
//!
//! - [`Heightmap`] opens such a folder and reads the squares one at a time; the packs stay on the disk.
//! - [`Tile`] is one square: its heights, materials, holes and grass.
//! - [`Mesh`] is what is drawn of a square at a level of detail, with skirts which hide the gaps to its neighbours.
//! - [`Heightmap::height`] is the height at a point, for those who walk; it keeps the squares it read last.
//! - [`Manifest`] has the materials, the waters, the [`Patch`]es with a surface of their own, the [`Corridor`]s of tracks and roads, and
//!   the kinds of grass.
//!
//! The heights in the packs have the corridors cut into them already. [`carve`] does it again, for corridors the packs don't have.
//!
//! ```
//! use rsz_core::glam::DVec2;
//! use rsz_scenery::heightmap::{Tile, TileKey};
//!
//! // a square of its own, sloping up to the east side
//! let mut tile = Tile::flat(TileKey::at(DVec2::new(10.0, 10.0)), 5.0, 100.0);
//! let side = tile.side();
//! for (index, height) in tile.heights.iter_mut().enumerate() {
//!     *height += (index % side) as f32;
//! }
//! assert_eq!(tile.height(DVec2::new(12.5, 200.0)), Some(102.5));
//! ```

mod corridor;
mod folder;
mod manifest;
mod mesh;
mod noise;
mod outline;
mod pack;
mod patch;
mod tile;
mod yaml;

pub use corridor::{Corridor, CorridorPoint, CorridorShape, Effect, NaturalShape, carve};
pub use folder::Heightmap;
pub use manifest::{GrassKind, Layer, Manifest, Plant, WaterBody};
pub use mesh::{Mesh, max_stride, wanted_stride};
pub use noise::natural_noise;
pub use outline::triangulate;
pub(crate) use pack::decode_heights;
#[cfg(test)]
pub(crate) use pack::tests::write as write_pack;
pub use pack::{Pack, PackError};
pub use patch::{Patch, PatchGrass, PatchGround, flat_triangles, patch_triangles, water_triangles};
pub use tile::{Tile, TileGrass, TileHoles, TilePaint};

use rsz_core::glam::DVec2;

/// The side of a square, metres.
pub const TILE: f64 = 250.0;
/// Squares along the side of a pack.
pub const PACK_SIDE: i32 = 16;
/// The spacings a square may have between its points, metres, the finest first.
pub const SPACINGS: [f32; 4] = [0.5, 1.0, 2.0, 5.0];
/// The spacing of new squares where the description doesn't say one.
pub const USUAL_SPACING: f32 = 2.0;
/// The most materials painted over a square.
pub const MOST_LAYERS: usize = 8;
/// The most kinds of grass on a square.
pub const MOST_GRASS: usize = 4;

/// Which square it is: its number to the west (x) and to the north (z).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileKey {
    /// Along x.
    pub x: i32,
    /// Along z.
    pub z: i32,
}

/// Which pack it is, counted in packs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackKey {
    /// Along x.
    pub x: i32,
    /// Along z.
    pub z: i32,
}

impl TileKey {
    /// The square a point (x, z) is in.
    pub fn at(point: DVec2) -> Self {
        let number = |along: f64| (along / TILE).floor() as i32;
        Self {
            x: number(point.x),
            z: number(point.y),
        }
    }

    /// Its corner with the lowest coordinates (x, z).
    pub fn corner(self) -> DVec2 {
        DVec2::new(f64::from(self.x), f64::from(self.z)) * TILE
    }

    /// The pack it is in.
    pub fn pack(self) -> PackKey {
        PackKey {
            x: self.x.div_euclid(PACK_SIDE),
            z: self.z.div_euclid(PACK_SIDE),
        }
    }

    /// Its place in its pack.
    fn index(self) -> usize {
        (self.z.rem_euclid(PACK_SIDE) * PACK_SIDE + self.x.rem_euclid(PACK_SIDE)) as usize
    }
}

impl PackKey {
    /// Its corner with the lowest coordinates (x, z). The textures of the ground are counted from it.
    pub fn corner(self) -> DVec2 {
        DVec2::new(f64::from(self.x), f64::from(self.z)) * (TILE * f64::from(PACK_SIDE))
    }

    /// The name of its file.
    pub fn file_name(self) -> String {
        format!("{}_{}.tch", self.x, self.z)
    }

    /// By the name of its file.
    pub fn from_file_name(name: &str) -> Option<Self> {
        let (x, z) = name
            .to_ascii_lowercase()
            .strip_suffix(".tch")?
            .split_once('_')
            .map(|(x, z)| (x.parse(), z.parse()))?;
        Some(Self {
            x: x.ok()?,
            z: z.ok()?,
        })
    }
}

/// The allowed spacing closest to the one given.
pub fn valid_spacing(spacing: f32) -> f32 {
    let mut best = (f32::MAX, USUAL_SPACING);
    for known in SPACINGS {
        let apart = (known - spacing).abs();
        if apart < best.0 {
            best = (apart, known);
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squares_and_packs() {
        let key = TileKey::at(DVec2::new(-0.1, 4000.0));
        assert_eq!(key, TileKey { x: -1, z: 16 });
        assert_eq!(key.corner(), DVec2::new(-250.0, 4000.0));
        assert_eq!(key.pack(), PackKey { x: -1, z: 1 });
        assert_eq!(key.index(), 15);
        assert_eq!(key.pack().corner(), DVec2::new(-4000.0, 4000.0));
        let name = key.pack().file_name();
        assert_eq!(name, "-1_1.tch");
        assert_eq!(PackKey::from_file_name(&name), Some(key.pack()));
        assert_eq!(PackKey::from_file_name("a_1.tch"), None);
        assert_eq!(PackKey::from_file_name("terrain.yaml"), None);
        assert_eq!([0.1, 1.4, 1.6, 100.0].map(valid_spacing), [0.5, 1.0, 2.0, 5.0]);
        assert_eq!(valid_spacing(f32::NAN), USUAL_SPACING);
    }
}
