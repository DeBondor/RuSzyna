// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/farterrain.cpp (FarTerrainTiles::make)
//! Making the meshes of a tile of far terrain.

use std::sync::Arc;

use rsz_core::glam::{DVec2, DVec3};

use super::DETAIL;
use crate::CELL;
use crate::cache::CacheError;
use crate::heightmap::{Mesh, TileKey};
use crate::heights::{FINEST_LEVEL, HeightsFile, draw_stride, side_of};
use crate::planet::TileId;

/// The most materials painted over a tile.
pub const MOST_MATERIALS_DRAWN: usize = 8;

/// A piece of a tile. One of the finest tiles lies in one square of [`CELL`] metres, so that it can be left out where that is drawn from near.
#[derive(Clone, Debug, PartialEq)]
pub struct FarPiece {
    /// The rectangle (x, z) it covers: the corner with the lowest coordinates.
    pub low: DVec2,
    /// The other corner.
    pub high: DVec2,
    /// Its triangles, its box with the skirts in it.
    pub mesh: Mesh,
}

impl FarPiece {
    /// The middle of its box, in the world.
    pub fn centre(&self) -> DVec3 {
        (self.mesh.low + self.mesh.high) * 0.5
    }

    /// Half of the diagonal of its box \[m\].
    pub fn radius(&self) -> f64 {
        (self.mesh.high - self.mesh.low).length() * 0.5
    }
}

/// The meshes of a tile. All its pieces have one paint.
#[derive(Debug)]
pub struct FarTile {
    /// Which one it is.
    pub id: TileId,
    /// Every so many-th height is drawn; 0 if the tile couldn't be read.
    pub stride: usize,
    /// Cells of the heights along a side.
    pub cells: usize,
    /// From one height to the next \[m\].
    pub spacing: f64,
    /// Its corner with the lowest coordinates (x, z), and its side \[m\]: what the paint is stretched over.
    pub corner: DVec2,
    /// See `corner`.
    pub side: f64,
    /// The corner (x, z) the places in the textures are counted from. It is that of a pack of a height map, so the textures go on into the
    /// near ground where that is one.
    pub texture_base: DVec2,
    /// The materials, as the scenery names them, the most frequent first; no more than [`MOST_MATERIALS_DRAWN`]. Without any there are no
    /// pieces either: nothing on the tile can be drawn.
    pub materials: Vec<String>,
    /// Samples of the paint along a side.
    pub paint_side: usize,
    /// For each material the samples of the whole tile, rows of growing z, 255 where it is that one. Empty for a single material.
    pub weights: Vec<u8>,
    /// The meshes.
    pub pieces: Vec<FarPiece>,
    /// Why it couldn't be read.
    pub fault: Option<CacheError>,
}

impl FarTile {
    /// How much memory its meshes and its paint take.
    pub fn bytes(&self) -> usize {
        let meshes = self.pieces.iter().map(|piece| {
            size_of_val(piece.mesh.vertices.as_slice()) + size_of_val(piece.mesh.indices.as_slice())
        });
        meshes.sum::<usize>() + self.weights.len()
    }

    /// How many triangles its pieces have, the skirts included.
    pub fn triangles(&self) -> usize {
        self.pieces.iter().map(|piece| piece.mesh.indices.len() / 3).sum()
    }
}

/// A tile to be made.
#[derive(Debug)]
pub struct FarTask {
    heights: Arc<HeightsFile>,
    tile: TileId,
    distance: f64,
}

impl FarTask {
    pub(super) fn new(heights: Arc<HeightsFile>, tile: TileId, distance: f64) -> Self {
        Self {
            heights,
            tile,
            distance,
        }
    }

    /// Which tile it is.
    pub fn tile(&self) -> TileId {
        self.tile
    }

    /// Reads the tile and makes its meshes, on the thread it is called on. `is_usable` tells whether a material can be drawn; a surface without
    /// a material never can.
    pub fn run(&self, is_usable: &dyn Fn(&str) -> bool) -> FarTile {
        let level = self.tile.level();
        let (corner, side) = (crate::heights::corner_of(self.tile), side_of(level));
        let texture_base = TileKey::at(corner).pack().corner();
        let mut made = FarTile {
            id: self.tile,
            stride: 0,
            cells: 0,
            spacing: 0.0,
            corner,
            side,
            texture_base,
            materials: Vec::new(),
            paint_side: 0,
            weights: Vec::new(),
            pieces: Vec::new(),
            fault: None,
        };
        let tile = match self.heights.read(self.tile) {
            Ok(tile) => tile,
            Err(fault) => {
                made.fault = Some(fault);
                return made;
            }
        };
        made.cells = tile.cells();
        made.spacing = tile.spacing.into();
        made.stride = draw_stride(made.cells, made.spacing, self.distance, DETAIL);
        let name = |entry: u8| {
            let number = *tile.palette.get(usize::from(entry))?;
            self.heights.materials().get(number as usize)
        };
        let usable = |entry: u8| name(entry).is_some_and(|name| !name.is_empty() && is_usable(name));
        // asked once for each: it may mean looking for a file
        let usable: Vec<bool> = (0..=u8::MAX).take(tile.palette.len()).map(usable).collect();
        let usable = |entry: u8| usable.get(usize::from(entry)).copied().unwrap_or(false);
        let paint = tile.paint(made.stride, &usable, MOST_MATERIALS_DRAWN);
        made.materials = paint
            .entries
            .iter()
            .filter_map(|entry| name(*entry).cloned())
            .collect();
        (made.paint_side, made.weights) = (paint.side, paint.weights);
        if made.materials.is_empty() {
            return made;
        }
        let middle = corner + DVec2::splat(side * 0.5);
        let height = (f64::from(tile.low) + f64::from(tile.high)) * 0.5;
        let origin = DVec3::new(middle.x, height, middle.y);
        let section = if level == FINEST_LEVEL { CELL } else { 0.0 };
        for piece in tile.pieces(section) {
            let depth = tile.skirt_depth(made.stride, piece);
            let mesh = tile.mesh(made.stride, piece, depth, origin, texture_base);
            if !mesh.indices.is_empty() {
                let (low, high) = tile.bounds(piece);
                made.pieces.push(FarPiece { low, high, mesh });
            }
        }
        made
    }
}
