// SPDX-License-Identifier: MPL-2.0
//! The triangles of a vehicle on a grid seen from above: for every cell the heights which are taken and the floors.

use super::{PartRole, Soup};
use crate::body::FIRM;
use crate::geom::{Aabb, heights_over, up_normal};
use crate::mesh::Surface;
use rsz_core::glam::{DVec2, DVec3};

/// The edge of a cell, m.
pub(super) const CELL: f64 = 0.05;
/// The grid reaches this far around the hull.
const MARGIN: f64 = 0.8;

/// A floor over a cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct FloorAt {
    pub height: f32,
    /// Made by the builder to fill a gap.
    pub filled: bool,
    /// Of a model of the inside.
    pub inner: bool,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Column {
    /// Heights which something takes, from low to high, not touching each other.
    pub taken: Vec<(f32, f32)>,
    /// From low to high.
    pub floors: Vec<FloorAt>,
}

impl Column {
    /// Whether anything is between two heights.
    pub fn blocked(&self, low: f64, high: f64) -> bool {
        self.taken
            .iter()
            .any(|(a, b)| f64::from(*a) < high && f64::from(*b) > low)
    }
}

/// The grid.
#[derive(Clone, Debug)]
pub(super) struct Raster {
    pub origin: DVec2,
    pub size: [usize; 2],
    pub columns: Vec<Column>,
}

impl Raster {
    pub fn new(soup: &Soup) -> Self {
        let hull = &soup.hull;
        let origin = DVec2::new(hull.min.x - MARGIN, hull.min.z - MARGIN);
        let far = DVec2::new(hull.max.x + MARGIN, hull.max.z + MARGIN);
        // a hull is at most 100 m, so this is at most a few million cells even for nonsense
        let size = ((far - origin) / CELL)
            .ceil()
            .clamp(DVec2::ONE, DVec2::splat(2100.0));
        let size = [size.x as usize, size.y as usize];
        let mut raster = Self {
            origin,
            size,
            columns: vec![Column::default(); size[0] * size[1]],
        };
        for p in &soup.pieces {
            if p.t.surface != Surface::Barrier {
                raster.draw(&p.t.corners(), p.t.surface, p.role != PartRole::Exterior);
            }
        }
        for c in &mut raster.columns {
            c.tidy();
        }
        raster
    }

    fn cells(&self, low: f64, high: f64, axis: usize) -> std::ops::Range<usize> {
        let to = |v: f64| ((v - self.origin[axis]) / CELL).floor().max(0.0) as usize;
        if high < self.origin[axis] {
            return 0..0;
        }
        to(low)..(to(high) + 1).min(self.size[axis])
    }

    fn draw(&mut self, t: &[DVec3; 3], surface: Surface, inner: bool) {
        let Some(normal) = up_normal(t) else {
            return;
        };
        let b = Aabb::of(*t);
        let floor = surface == Surface::Floor && normal.y >= FIRM;
        for z in self.cells(b.min.z, b.max.z, 1) {
            for x in self.cells(b.min.x, b.max.x, 0) {
                let low = self.origin + DVec2::new(x as f64, z as f64) * CELL;
                let Some((from, to)) = heights_over(t, low, low + CELL) else {
                    continue;
                };
                let column = &mut self.columns[z * self.size[0] + x];
                column.taken.push((from as f32, to as f32));
                if floor {
                    let middle = low + CELL * 0.5;
                    let y =
                        t[0].y - (normal.x * (middle.x - t[0].x) + normal.z * (middle.y - t[0].z)) / normal.y;
                    column.floors.push(FloorAt {
                        height: y.clamp(from, to) as f32,
                        filled: false,
                        inner,
                    });
                }
            }
        }
    }

    pub fn middle(&self, x: usize, z: usize) -> DVec2 {
        self.origin + DVec2::new(x as f64 + 0.5, z as f64 + 0.5) * CELL
    }

    pub fn column(&self, x: usize, z: usize) -> &Column {
        &self.columns[z * self.size[0] + x]
    }

    /// The cell some cells away, if the grid reaches there.
    pub fn beside(&self, x: usize, z: usize, dx: i32, dz: i32) -> Option<(usize, usize)> {
        let x = x.checked_add_signed(dx as isize)?;
        let z = z.checked_add_signed(dz as isize)?;
        (x < self.size[0] && z < self.size[1]).then_some((x, z))
    }

    pub fn cell_of(&self, p: DVec2) -> Option<(usize, usize)> {
        let c = ((p - self.origin) / CELL).floor();
        (c.x >= 0.0 && c.y >= 0.0 && c.x < self.size[0] as f64 && c.y < self.size[1] as f64)
            .then_some((c.x as usize, c.y as usize))
    }

    /// Fills gaps in the floors which are narrower than `widest` between two edges at nearly the same height.
    pub fn fill_gaps(&mut self, widest: f64) {
        let reach = (widest / CELL).round() as i32;
        let mut new: Vec<(usize, FloorAt)> = Vec::new();
        for z in 0..self.size[1] {
            for x in 0..self.size[0] {
                let mut found: Vec<f32> = Vec::new();
                let here = self.column(x, z);
                for (dx, dz) in [(1, 0), (0, 1)] {
                    // the closest edge of every floor on one side, but not of those which are here too
                    let edges = |sign: i32| {
                        let mut edges: Vec<(i32, f32)> = Vec::new();
                        for i in 1..=reach {
                            let Some((nx, nz)) = self.beside(x, z, sign * i * dx, sign * i * dz) else {
                                break;
                            };
                            for f in &self.column(nx, nz).floors {
                                let level = |h: f32| (h - f.height).abs() <= 0.12;
                                if !here.floors.iter().any(|o| level(o.height))
                                    && !edges.iter().any(|(_, h)| level(*h))
                                {
                                    edges.push((i, f.height));
                                }
                            }
                        }
                        edges
                    };
                    let before = edges(-1);
                    if before.is_empty() {
                        continue;
                    }
                    for (j, b) in edges(1) {
                        for (i, a) in &before {
                            if (a - b).abs() <= 0.12 && i + j - 1 <= reach {
                                found.push(a + (b - a) * *i as f32 / (i + j) as f32);
                            }
                        }
                    }
                }
                found.sort_by(f32::total_cmp);
                found.dedup_by(|a, b| (*a - *b).abs() < 0.1);
                for h in found {
                    if here.floors.iter().all(|f| (f.height - h).abs() > 0.15) {
                        new.push((
                            z * self.size[0] + x,
                            FloorAt {
                                height: h,
                                filled: true,
                                inner: false,
                            },
                        ));
                    }
                }
            }
        }
        for (at, floor) in new {
            let column = &mut self.columns[at];
            column.floors.push(floor);
            column.taken.push((floor.height, floor.height));
            column.tidy();
        }
    }
}

impl Column {
    fn tidy(&mut self) {
        self.taken.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<(f32, f32)> = Vec::with_capacity(self.taken.len().min(8));
        for (low, high) in self.taken.drain(..) {
            match merged.last_mut() {
                Some(last) if low <= last.1 + 0.01 => last.1 = last.1.max(high),
                _ => merged.push((low, high)),
            }
        }
        self.taken = merged;
        self.floors.sort_by(|a, b| a.height.total_cmp(&b.height));
        // of floors a hair apart the upper one carries
        let mut kept: Vec<FloorAt> = Vec::with_capacity(self.floors.len().min(8));
        for f in self.floors.drain(..) {
            match kept.last_mut() {
                Some(last) if f.height - last.height < 0.03 => *last = f,
                _ => kept.push(f),
            }
        }
        self.floors = kept;
    }
}
