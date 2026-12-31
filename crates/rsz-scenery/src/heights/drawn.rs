// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/heightlayer.cpp (DrawnSections), rendering/common/scenewalk.cpp (renderFarTerrain, leftOutSections)
//! Where the near ground is drawn, so that far terrain leaves it out.

use rsz_core::glam::{DVec2, DVec3};

use crate::CELL;
use crate::near::Square;

/// The squares of a kilometre around the player, and which of them the far terrain leaves out: those drawn from near, and those nobody
/// can see now.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnSections {
    low: DVec2,
    side: usize,
    size: f64,
    /// By rows along z, then along x.
    marked: Vec<bool>,
}

impl Default for DrawnSections {
    /// None: nothing is left out.
    fn default() -> Self {
        Self::new(DVec2::ZERO, 0, 1.0)
    }
}

impl DrawnSections {
    /// The most squares along a side: the ground is never drawn from near as far as that.
    const MOST_SIDE: usize = 1024;

    /// So many squares along a side, `size` metres wide, from the corner with the lowest coordinates (x, z).
    pub fn new(low: DVec2, side: usize, size: f64) -> Self {
        let side = side.min(Self::MOST_SIDE);
        Self {
            low,
            side,
            size,
            marked: vec![false; side * side],
        }
    }

    /// Those of [`CELL`] metres the ground is drawn in around a place, up to a distance.
    pub fn around(place: DVec3, distance: f64) -> Self {
        let reach = (distance / CELL).ceil().max(0.0);
        let low = (DVec2::new(place.x, place.z) / CELL).floor() - DVec2::splat(reach);
        Self::new(low * CELL, 2 * reach as usize + 1, CELL)
    }

    /// The corner with the lowest coordinates (x, z).
    pub fn low(&self) -> DVec2 {
        self.low
    }

    /// The corner with the highest ones.
    pub fn high(&self) -> DVec2 {
        self.low + DVec2::splat(self.side as f64 * self.size)
    }

    /// Leaves out the square with the point (x, z) in it, if there is one.
    pub fn mark(&mut self, point: DVec2) {
        let at = ((point - self.low) / self.size).floor();
        let inside = at.cmpge(DVec2::ZERO).all() && at.cmplt(DVec2::splat(self.side as f64)).all();
        let index = at.y as usize * self.side + at.x as usize;
        if let Some(marked) = self.marked.get_mut(index).filter(|_| inside) {
            *marked = true;
        }
    }

    /// Leaves out a square of a kilometre, by its numbers along x and z.
    pub fn mark_square(&mut self, (x, z): Square) {
        self.mark((DVec2::new(x.into(), z.into()) + DVec2::splat(0.5)) * CELL);
    }

    /// Whether everything in the rectangle is left out. One which reaches out of the squares isn't.
    pub fn covers(&self, low: DVec2, high: DVec2) -> bool {
        // one which ends at the edge of a square doesn't reach the next
        const EDGE: f64 = 1e-6;
        let first = ((low - self.low) / self.size + EDGE).floor();
        let end = ((high - self.low) / self.size - EDGE).ceil();
        let inside = first.cmpge(DVec2::ZERO).all()
            && end.cmple(DVec2::splat(self.side as f64)).all()
            && end.cmpgt(first).all();
        inside
            && (first.y as usize..end.y as usize).all(|row| {
                let row = row * self.side;
                let squares = self.marked.get(row + first.x as usize..row + end.x as usize);
                squares.is_some_and(|squares| squares.iter().all(|marked| *marked))
            })
    }

    /// Whether the rectangle reaches any of the squares, drawn or not.
    pub(crate) fn crosses(&self, low: DVec2, high: DVec2) -> bool {
        low.cmplt(self.high()).all() && high.cmpgt(self.low).all()
    }
}
