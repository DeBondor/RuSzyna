// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/farterrain.cpp
//! The ground from where it is no longer drawn from near up to the horizon.
//!
//! [`FarTerrain`] knows which tiles of the [`heights`](crate::heights) of a scenery are drawn and which are still to be made. It makes nothing
//! itself: a [`FarTask`] can be done on any thread, and what comes of it, a [`FarTile`], is plain meshes with their bounds and materials.
//!
//! It is off unless the player wants it, as in the original: with [`FarSettings::enabled`] left alone [`FarCache::prepare`] gives nothing and
//! reads nothing.
//!
//! ```no_run
//! use std::ops::ControlFlow;
//!
//! use rsz_core::glam::DVec3;
//! use rsz_scenery::Sources;
//! use rsz_scenery::far::{FarCache, FarSettings, FarTerrain};
//! use rsz_scenery::heights::DrawnSections;
//!
//! # fn show(vfs: rsz_vfs::Vfs, folder: rsz_vfs::UserDir, camera: DVec3) -> Result<(), Box<dyn std::error::Error>> {
//! let settings = FarSettings { enabled: true, ..FarSettings::default() };
//! // once a scenery, on a thread of its own: the first time it reads the ground, later it opens a file
//! let cache = FarCache::new(&folder, &vfs, settings);
//! let Some(heights) = cache.prepare(&Sources::of_vfs(&vfs), "l053.scn", &mut |_| ControlFlow::Continue(()))? else { return Ok(()) };
//! let mut far = FarTerrain::new(heights);
//! // for each picture
//! let mut near = DrawnSections::around(camera, 2_500.0);
//! near.mark_square((0, 0)); // each square which is drawn from near
//! let walk = far.walk(camera, &near, &|_centre, _radius| true);
//! for piece in &walk.pieces { /* draw the mesh which was kept for it */ }
//! for task in far.plan(&walk, 4) {
//!     let made = task.run(&|_material| true); // on any thread
//!     far.take(&made); // keep its meshes for the pieces of the next pictures
//! }
//! for tile in far.let_go() { /* its meshes aren't needed any more */ }
//! # Ok(())
//! # }
//! ```

mod cache;
mod tile;

use std::collections::BTreeMap;
use std::sync::Arc;

pub use cache::{FarCache, FarSettings};
use rsz_core::glam::{DVec2, DVec3};
pub use tile::{FarPiece, FarTask, FarTile, MOST_MATERIALS_DRAWN};

use crate::heights::{
    COARSEST_LEVEL, DrawnSections, FINEST_LEVEL, HeightsFile, corner_of, draw_stride, side_of,
};
use crate::planet::TileId;

/// A tile is drawn as its quarters while the camera is nearer than this many times its side.
const SPLIT: f64 = 1.5;
/// How many metres away a metre of spacing is drawn from, as the squares of a height map are by default.
pub(crate) const DETAIL: f64 = 120.0;
/// The stride stays while the distance is another by less than this share, so that a camera which stands at a border doesn't make it flicker.
const STRIDE_MARGIN: f64 = 0.15;
/// For so many pictures a tile stays after it was last asked for.
const KEPT_PICTURES: u64 = 120;

/// A piece of the far terrain to be drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PieceId {
    /// Its tile.
    pub tile: TileId,
    /// Its number among the [`pieces`](FarTile::pieces) of the tile.
    pub number: usize,
}

/// A tile which is wanted.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Request {
    tile: TileId,
    /// From the camera \[m\].
    distance: f64,
}

/// What of the far terrain is seen from a place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Walk {
    /// What to draw.
    pub pieces: Vec<PieceId>,
    requests: Vec<Request>,
}

/// What is known of the meshes of a tile: where its pieces are.
#[derive(Clone, Debug)]
struct Made {
    stride: usize,
    cells: usize,
    spacing: f64,
    pieces: Vec<PieceBounds>,
}

#[derive(Clone, Copy, Debug)]
struct PieceBounds {
    low: DVec2,
    high: DVec2,
    centre: DVec3,
    radius: f64,
}

#[derive(Clone, Debug, Default)]
struct Known {
    made: Option<Made>,
    /// Somebody makes it now.
    is_made_now: bool,
    /// It can't be read.
    is_broken: bool,
    /// The picture it was last asked for in.
    asked: u64,
}

/// The far terrain of a scenery.
#[derive(Debug)]
pub struct FarTerrain {
    heights: Arc<HeightsFile>,
    /// The coarsest tiles.
    roots: Vec<TileId>,
    tiles: BTreeMap<TileId, Known>,
    /// How many pictures there were.
    pictures: u64,
}

/// From a place to a box.
fn distance_to(place: DVec3, low: DVec3, high: DVec3) -> f64 {
    (low - place).max(place - high).max(DVec3::ZERO).length()
}

struct Walker<'w> {
    camera: DVec3,
    near: &'w DrawnSections,
    is_seen: &'w dyn Fn(DVec3, f64) -> bool,
    walk: Walk,
}

impl FarTerrain {
    /// Of these heights. Nothing of it is made yet.
    pub fn new(heights: Arc<HeightsFile>) -> Self {
        let roots = heights.tiles().filter(|tile| tile.level() == COARSEST_LEVEL);
        Self {
            roots: roots.collect(),
            heights,
            tiles: BTreeMap::new(),
            pictures: 0,
        }
    }

    /// Its heights.
    pub fn heights(&self) -> &Arc<HeightsFile> {
        &self.heights
    }

    /// Finds what to draw from a place, and what should be made for it. `near` is what is drawn from near and so left out. `is_seen` tells
    /// whether a ball, by its middle and its radius, may be in the picture: ask the four sides of the view only, not how far it
    /// reaches. Several views of one picture can be walked one after another.
    pub fn walk(&self, camera: DVec3, near: &DrawnSections, is_seen: &dyn Fn(DVec3, f64) -> bool) -> Walk {
        let mut walker = Walker {
            camera,
            near,
            is_seen,
            walk: Walk::default(),
        };
        for root in &self.roots {
            self.visit(*root, &mut walker);
        }
        walker.walk
    }

    fn made(&self, tile: TileId) -> Option<&Made> {
        let known = self.tiles.get(&tile)?;
        known.made.as_ref().filter(|_| !known.is_broken)
    }

    /// How far a tile is from the camera. `None` if there is no such tile.
    fn distance(&self, tile: TileId, camera: DVec3) -> Option<f64> {
        let (low, high) = self.heights.range(tile)?;
        let (corner, side) = (corner_of(tile), side_of(tile.level()));
        let low = DVec3::new(corner.x, low.into(), corner.y);
        let high = DVec3::new(corner.x + side, high.into(), corner.y + side);
        Some(distance_to(camera, low, high))
    }

    fn is_covered(tile: TileId, near: &DrawnSections) -> bool {
        let corner = corner_of(tile);
        near.covers(corner, corner + DVec2::splat(side_of(tile.level())))
    }

    fn visit(&self, tile: TileId, walker: &mut Walker<'_>) {
        let Some(distance) = self.distance(tile, walker.camera) else {
            return;
        };
        if Self::is_covered(tile, walker.near) {
            return;
        }
        let (corner, side) = (corner_of(tile), side_of(tile.level()));
        let crosses = walker.near.crosses(corner, corner + DVec2::splat(side));
        let made = self.made(tile);
        let request = Request { tile, distance };
        let children = tile.children().filter(|_| tile.level() < FINEST_LEVEL);
        let Some(children) = children.filter(|_| crosses || distance < SPLIT * side) else {
            walker.walk.requests.push(request);
            if let Some(made) = made {
                Self::draw(tile, made, walker);
            } else {
                self.stand_in(tile, walker);
            }
            return;
        };
        let is_ready = |child: &TileId| {
            self.heights.range(*child).is_none()
                || Self::is_covered(*child, walker.near)
                || self.made(*child).is_some()
        };
        let waits = !crosses && !children.iter().all(is_ready);
        if waits || made.is_some() {
            // it is asked for while its quarters are to come, and stays while they are drawn, to stand in for one of them that goes
            walker.walk.requests.push(request);
        }
        if let Some(made) = made.filter(|_| waits) {
            Self::draw(tile, made, walker);
            for tile in children {
                if let Some(distance) = self.distance(tile, walker.camera) {
                    walker.walk.requests.push(Request { tile, distance });
                }
            }
            return;
        }
        for child in children {
            self.visit(child, walker);
        }
    }

    /// Draws what there is of the finer tiles in the place of one which isn't made yet: the camera goes away from it.
    fn stand_in(&self, tile: TileId, walker: &mut Walker<'_>) {
        if tile.level() >= FINEST_LEVEL {
            return;
        }
        for finer in self.tiles.keys().filter(|finer| finer.level() > tile.level()) {
            // of two which lie over each other the coarser one
            let mut between = tile.level() + 1..finer.level();
            let mut is_hidden =
                || between.any(|level| finer.parent_at(level).is_some_and(|it| self.made(it).is_some()));
            if finer.parent_at(tile.level()) == Some(tile)
                && let Some(made) = self.made(*finer)
                && !is_hidden()
            {
                Self::draw(*finer, made, walker);
            }
        }
    }

    fn draw(tile: TileId, made: &Made, walker: &mut Walker<'_>) {
        for (number, piece) in made.pieces.iter().enumerate() {
            if !walker.near.covers(piece.low, piece.high) && (walker.is_seen)(piece.centre, piece.radius) {
                walker.walk.pieces.push(PieceId { tile, number });
            }
        }
    }

    /// What to make next for the picture: the nearest first, no more than `most`. For several views of it join their walks before, see
    /// [`Walk::join`]. Call it once for each picture. Every task has to come back, by [`take`](Self::take) or
    /// [`give_up`](Self::give_up).
    pub fn plan(&mut self, walk: &Walk, most: usize) -> Vec<FarTask> {
        self.pictures += 1;
        let mut wanted: BTreeMap<TileId, f64> = BTreeMap::new();
        for request in &walk.requests {
            let distance = wanted.entry(request.tile).or_insert(request.distance);
            *distance = distance.min(request.distance);
        }
        let mut wanted: Vec<(TileId, f64)> = wanted.into_iter().collect();
        wanted.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut tasks = Vec::new();
        for (tile, distance) in wanted {
            let known = self.tiles.entry(tile).or_default();
            known.asked = self.pictures;
            if tasks.len() >= most || known.is_made_now || known.is_broken {
                continue;
            }
            let is_good = known.made.as_ref().is_some_and(|made| {
                let stride = |share: f64| draw_stride(made.cells, made.spacing, distance * share, DETAIL);
                (stride(1.0 - STRIDE_MARGIN)..=stride(1.0 + STRIDE_MARGIN)).contains(&made.stride)
            });
            if !is_good {
                known.is_made_now = true;
                tasks.push(FarTask::new(Arc::clone(&self.heights), tile, distance));
            }
        }
        tasks
    }

    /// Takes what a task made; from now on its pieces are among those to be drawn, in the place of those the tile had. False if nobody wants the
    /// tile any more, or it can't be read: then there is nothing to keep of it.
    pub fn take(&mut self, tile: &FarTile) -> bool {
        let Some(known) = self.tiles.get_mut(&tile.id) else {
            return false;
        };
        known.is_made_now = false;
        if tile.fault.is_some() {
            // the meshes it had are still kept by whoever draws them, until it is let go
            known.is_broken = true;
            return false;
        }
        let pieces = tile.pieces.iter().map(|piece| PieceBounds {
            low: piece.low,
            high: piece.high,
            centre: piece.centre(),
            radius: piece.radius(),
        });
        known.made = Some(Made {
            stride: tile.stride,
            cells: tile.cells,
            spacing: tile.spacing,
            pieces: pieces.collect(),
        });
        true
    }

    /// A task won't be done after all: its tile may be asked for again.
    pub fn give_up(&mut self, tile: TileId) {
        if let Some(known) = self.tiles.get_mut(&tile) {
            known.is_made_now = false;
        }
    }

    /// Forgets the tiles nobody asked for in the last pictures and tells which of them had meshes.
    pub fn let_go(&mut self) -> Vec<TileId> {
        let mut gone = Vec::new();
        self.tiles.retain(|tile, known| {
            let stays = self.pictures - known.asked <= KEPT_PICTURES;
            if !stays && known.made.is_some() {
                gone.push(*tile);
            }
            stays
        });
        gone
    }
}

impl Walk {
    /// Adds what another view of the same picture wants made. What it draws stays its own.
    pub fn join(&mut self, other: &Self) {
        self.requests.extend(&other.requests);
    }
}

#[cfg(test)]
mod tests;
