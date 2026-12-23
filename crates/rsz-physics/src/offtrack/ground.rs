// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/derailmotion.h, vehicle/derailmotion.cpp
//! The ground a vehicle off the rails finds: the triangles of a terrain, the bed of the track, and both together.

use glam::{DVec2, DVec3};

use super::Ground;
use super::vector::{clamp, left_of, level, max};

/// Three corners of a piece of the terrain (`mesh_ground::triangle`).
pub type Triangle = [DVec3; 3];

/// A million cells at most, as the original has it.
const MOST_CELLS: f64 = 1e6;
/// And a long thin area no more than this many: the original would run out of memory for one.
const MOST_CELLS_OF_A_STRIP: f64 = 4e6;
/// So many entries of triangles in cells at most: a few triangles over all of a large area would fill the memory otherwise.
const MOST_ENTRIES: usize = 1 << 24;

/// The triangles of the terrain of the scenery, kept in square cells for the lookup (`mesh_ground`).
#[derive(Clone, Debug, PartialEq)]
pub struct MeshGround {
    triangles: Vec<Triangle>,
    /// The triangles reaching into each cell.
    cells: Vec<Vec<u32>>,
    min: DVec2,
    max: DVec2,
    cell: f64,
    columns: usize,
    rows: usize,
}

/// The height of a triangle over a point, if it is over it in the plan (`height_in`).
fn height_in(triangle: &Triangle, x: f64, z: f64) -> Option<f64> {
    const EDGE: f64 = -1e-9;
    let [a, b, c] = triangle;
    let determinant = (b.z - c.z) * (a.x - c.x) + (c.x - b.x) * (a.z - c.z);
    if determinant.abs() < 1e-12 {
        // standing on its edge, a wall
        return None;
    }
    let u = ((b.z - c.z) * (x - c.x) + (c.x - b.x) * (z - c.z)) / determinant;
    let v = ((c.z - a.z) * (x - c.x) + (a.x - c.x) * (z - c.z)) / determinant;
    let w = 1.0 - u - v;
    if u < EDGE || v < EDGE || w < EDGE {
        return None;
    }
    Some(u * a.y + v * b.y + w * c.y)
}

/// The index of the cell a place lies in, held within them.
fn index_of(place: f64, from: f64, cell: f64, count: usize) -> usize {
    clamp(
        ((place - from) / cell).floor(),
        0.0,
        count.saturating_sub(1) as f64,
    ) as usize
}

impl MeshGround {
    /// The size of a cell the original takes \[m\].
    pub const CELL: f64 = 8.0;

    /// The ground of the triangles which reach into the rectangle from `low` to `high` (x, z), in cells of a size \[m\]. A
    /// rectangle which isn't finite has no ground at all.
    pub fn new(triangles: &[Triangle], low: DVec2, high: DVec2, cell: f64) -> Self {
        let high = high.max(low + DVec2::ONE);
        let mut ground = Self {
            triangles: Vec::new(),
            cells: Vec::new(),
            min: low,
            max: high,
            cell: max(cell, 1.0),
            columns: 0,
            rows: 0,
        };
        let size = high - low;
        if !(size.is_finite() && low.is_finite() && ground.cell.is_finite()) {
            return ground;
        }
        ground.cell = max(ground.cell, (size.x * size.y / MOST_CELLS).sqrt());
        ground.triangles = triangles
            .iter()
            .filter(|corners| corners.iter().all(|corner| corner.is_finite()))
            .filter(|corners| {
                let (least, most) = bounds(corners);
                !(most.x < low.x || least.x > high.x || most.z < low.y || least.z > high.y)
            })
            .take(MOST_ENTRIES)
            .copied()
            .collect();
        // the sizes of the original, unless they are out of all bounds
        loop {
            let (columns, rows) = ((size.x / ground.cell).ceil(), (size.y / ground.cell).ceil());
            if columns * rows <= MOST_CELLS_OF_A_STRIP {
                ground.columns = columns as usize;
                ground.rows = rows as usize;
                if ground.entries() <= MOST_ENTRIES || ground.columns * ground.rows <= 1 {
                    break;
                }
            }
            ground.cell *= 2.0;
        }
        let mut cells = vec![Vec::new(); ground.columns * ground.rows];
        for (index, corners) in ground.triangles.iter().enumerate() {
            let (columns, rows) = ground.reach(corners);
            for row in rows {
                for column in columns.clone() {
                    if let Some(cell) = cells.get_mut(row * ground.columns + column) {
                        cell.push(index as u32);
                    }
                }
            }
        }
        ground.cells = cells;
        ground
    }

    /// The columns and the rows of the cells a triangle reaches into.
    fn reach(
        &self,
        corners: &Triangle,
    ) -> (std::ops::RangeInclusive<usize>, std::ops::RangeInclusive<usize>) {
        let (least, most) = bounds(corners);
        let column = |x| index_of(x, self.min.x, self.cell, self.columns);
        let row = |z| index_of(z, self.min.y, self.cell, self.rows);
        (column(least.x)..=column(most.x), row(least.z)..=row(most.z))
    }

    /// How many entries of triangles the cells would have.
    fn entries(&self) -> usize {
        self.triangles.iter().fold(0_usize, |sum, corners| {
            let (columns, rows) = self.reach(corners);
            sum.saturating_add((columns.end() + 1 - columns.start()) * (rows.end() + 1 - rows.start()))
        })
    }

    /// Whether a point is inside the rectangle the triangles were taken for (`covers`).
    pub fn covers(&self, x: f64, z: f64) -> bool {
        x >= self.min.x && x <= self.max.x && z >= self.min.y && z <= self.max.y
    }

    /// Whether a rectangle is inside the one the triangles were taken for (`covers`).
    pub fn covers_area(&self, low: DVec2, high: DVec2) -> bool {
        low.x >= self.min.x && low.y >= self.min.y && high.x <= self.max.x && high.y <= self.max.y
    }

    /// The ground of a smaller area: the triangles which reach into it (`cropped`).
    pub fn cropped(&self, low: DVec2, high: DVec2) -> Self {
        Self::new(&self.triangles, low, high, self.cell)
    }

    /// How many triangles it has (`size`).
    pub fn len(&self) -> usize {
        self.triangles.len()
    }

    /// It has no triangle.
    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty()
    }

    /// The corner of the rectangle with the smallest x and z (`minimum`).
    pub fn minimum(&self) -> DVec2 {
        self.min
    }

    /// The corner of the rectangle with the largest x and z (`maximum`).
    pub fn maximum(&self) -> DVec2 {
        self.max
    }
}

/// The least and the most of the corners.
fn bounds(corners: &Triangle) -> (DVec3, DVec3) {
    let [a, b, c] = corners;
    (a.min(*b).min(*c), a.max(*b).max(*c))
}

impl Ground for MeshGround {
    fn height(&self, x: f64, z: f64, ceiling: f64) -> Option<f64> {
        if !self.covers(x, z) {
            return None;
        }
        let column = index_of(x, self.min.x, self.cell, self.columns);
        let row = index_of(z, self.min.y, self.cell, self.rows);
        let mut highest: Option<f64> = None;
        for index in self.cells.get(row * self.columns + column)? {
            let found = self
                .triangles
                .get(*index as usize)
                .and_then(|triangle| height_in(triangle, x, z))
                .filter(|height| *height <= ceiling);
            if let Some(found) = found
                && highest.is_none_or(|highest| found > highest)
            {
                highest = Some(found);
            }
        }
        highest
    }
}

/// The bed of the track at the place nearest to the vehicle: the top of the ballast under the rails, level out to the edge of the
/// formation, then the slope of the embankment going down (`formation`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Formation {
    /// On the axis of the track, at the height of the rails.
    pub point: DVec3,
    /// Of the axis.
    pub direction: DVec3,
    /// Of the top of the ballast under the rails \[m\].
    pub depth: f64,
    /// From the axis to the edge of the top \[m\].
    pub half_width: f64,
    /// The run of the slope per metre of fall: 1:1.5, of an embankment.
    pub slope: f64,
    /// How far down below the top of the ballast \[m\] the slope is taken for ground where the terrain has none.
    pub toe: f64,
}

impl Default for Formation {
    fn default() -> Self {
        Self {
            point: DVec3::ZERO,
            direction: DVec3::Z,
            depth: 0.2,
            half_width: 2.0,
            slope: 1.5,
            toe: 3.0,
        }
    }
}

impl Formation {
    /// How far a place is from the axis \[m\].
    fn across(&self, x: f64, z: f64) -> f64 {
        let offset = DVec3::new(x, 0.0, z) - DVec3::new(self.point.x, 0.0, self.point.z);
        offset.dot(left_of(level(self.direction, DVec3::Z))).abs()
    }

    /// The height of the bed at a place, its slope going down for ever \[m\] (`height`).
    pub fn height(&self, x: f64, z: f64) -> f64 {
        let across = self.across(x, z);
        let top = self.point.y - self.depth;
        if across <= self.half_width {
            return top;
        }
        top - (across - self.half_width) / max(self.slope, 0.1)
    }

    /// Whether a place lies on the top or on the slope of the bed, down to its toe (`reaches`).
    pub fn reaches(&self, x: f64, z: f64) -> bool {
        self.across(x, z) <= self.half_width + max(self.toe, 0.0) * max(self.slope, 0.1)
    }

    /// Whether a place lies on the top of the bed, out to its edge (`OnTop`).
    pub fn is_on_top(&self, x: f64, z: f64) -> bool {
        self.across(x, z) <= self.half_width
    }
}

/// The ground as the vehicle finds it: the terrain of the scenery where it has any, level with the top of the ballast where the
/// scenery has none at all, and the bed of the track over it (`site`).
///
/// Where the scenery has terrain but none under the place (a hole in it, past the edge of what was gathered), the bed only as far
/// as its slope reaches and nothing further: the vehicle keeps its height there. With the slope going down for ever it fell
/// through under the terrain, which was over it then and never found again.
#[derive(Clone, Copy, Default)]
pub struct Site<'a> {
    /// The terrain, none in a scenery without one.
    pub terrain: Option<&'a dyn Ground>,
    /// The bed, which moves along the track with the vehicle.
    pub bed: Formation,
}

impl Ground for Site<'_> {
    fn height(&self, x: f64, z: f64, ceiling: f64) -> Option<f64> {
        let bed = self.bed.height(x, z);
        let result = match self.terrain {
            // no terrain: level with the top of the ballast
            None => Some(self.bed.point.y - self.bed.depth),
            Some(terrain) => {
                let found = terrain.height(x, z, ceiling);
                if found.is_none() && !self.bed.reaches(x, z) {
                    // terrain, but none here, and past the toe of the bed: nothing says where the ground is. where the
                    // terrain has ground, the slope goes on under it, so a field deeper than the toe is found
                    return None;
                }
                found
            }
        };
        if bed <= ceiling && result.is_none_or(|ground| bed > ground) {
            return Some(bed);
        }
        result
    }

    /// The top of the bed is firm (under a road vehicle: the road), the terrain past it soft; with no terrain all of it is firm.
    fn is_firm(&self, x: f64, z: f64) -> bool {
        self.terrain.is_none() || self.bed.is_on_top(x, z)
    }
}
