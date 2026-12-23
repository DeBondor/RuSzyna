// SPDX-License-Identifier: MPL-2.0
//! Closes the rooms of a vehicle whatever its models lack: invisible walls around them, and something to land on.

use super::areas::{Areas, Node};
use super::raster::CELL;
use super::surfaces::quad;
use crate::body::Body;
use crate::geom::{Aabb, flat, lift};
use crate::mesh::{Surface, Triangle};
use crate::vehicle::Opening;
use rsz_core::glam::DVec2;
use std::collections::{BTreeMap, BTreeSet};

/// An invisible wall is this high.
const BARRIER: f64 = 2.0;
/// So many cells past the edge of a floor there is something to land on.
const NET: usize = 60;
/// The shell is closed along the rooms this close to it.
const SHELL: f64 = 1.5;
const BESIDE: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// Invisible walls and floors, with the length of the walls.
///
/// The walls stand a little behind where the body can be, so that they are felt only where the model has a hole.
pub(super) fn close(areas: &Areas, openings: &[Opening], hull: &Aabb) -> (Vec<Triangle>, f64) {
    let mut c = Closing {
        areas,
        openings,
        hull: (flat(hull.min), flat(hull.max)),
        body: Body::default(),
        room: Vec::new(),
        edges: BTreeMap::new(),
    };
    c.spread();
    c.around_rooms();
    c.along_shell();
    let mut out = c.net();
    let length = c.walls(&mut out);
    (out, length)
}

struct Closing<'a> {
    areas: &'a Areas,
    openings: &'a [Opening],
    hull: (DVec2, DVec2),
    body: Body,
    /// The heights of the rooms over every cell, grown by the body and a little.
    room: Vec<Vec<f32>>,
    /// (along x?, line, height in 5 cm) -> the cells along the line
    edges: BTreeMap<(bool, usize, i32), BTreeSet<usize>>,
}

fn key(h: f32) -> i32 {
    (h * 20.0).round() as i32
}

impl Closing<'_> {
    fn size(&self) -> [usize; 2] {
        self.areas.raster.size
    }

    /// Whether a place is in the shell of the vehicle, some metres from it at least.
    fn within(&self, m: DVec2, by: f64) -> bool {
        self.hull.0.cmple(m - by).all() && self.hull.1.cmpge(m + by).all()
    }

    fn same(&self, a: f32, b: f32) -> bool {
        (a - b).abs() <= self.body.step as f32
    }

    fn has(&self, list: &[f32], h: f32) -> bool {
        list.iter().any(|o| self.same(*o, h))
    }

    fn room_at(&self, x: usize, z: usize) -> &[f32] {
        &self.room[z * self.size()[0] + x]
    }

    /// Whether a place is in the way out of a door, which stays open. That beside it doesn't, nor that back under the floor.
    fn in_opening(&self, p: DVec2, way: DVec2, h: f32) -> bool {
        self.openings.iter().filter(|o| o.closes()).any(|o| {
            let to = p - flat(o.center);
            (f64::from(h) - o.center.y).abs() < 1.0
                && (-0.7..1.5).contains(&to.dot(o.outward))
                && (way.dot(o.outward) > 0.5 || to.dot(o.outward) > -0.3)
                && to.dot(o.along()).abs() < o.width * 0.5 + 0.02
        })
    }

    /// Whether anybody can stand so close to a cell that a wall there would be in them.
    fn used(&self, x: usize, z: usize, h: f32, pass: impl Fn(&Node) -> bool) -> bool {
        let place = lift(self.areas.raster.middle(x, z), f64::from(h));
        self.areas.nearest(place, self.body.radius + CELL, pass).is_some()
    }

    fn spread(&mut self) {
        let size = self.size();
        self.room = vec![Vec::new(); size[0] * size[1]];
        let grown = (self.body.radius + 0.06) / CELL;
        let n = grown.ceil() as i32;
        let near: Vec<(i32, i32)> = (-n..=n)
            .flat_map(|z| (-n..=n).map(move |x| (x, z)))
            .filter(|(x, z)| f64::from(x * x + z * z).sqrt() <= grown)
            .collect();
        let (areas, r) = (self.areas, &self.areas.raster);
        for (i, node) in areas.nodes.iter().enumerate().filter(|(_, n)| n.inside) {
            let (x, z) = (node.x as usize, node.z as usize);
            // past the shell of the vehicle there is no room
            if !self.within(r.middle(x, z), self.body.radius - CELL) {
                continue;
            }
            // in the middle of a room only the cell itself
            let edge = areas.neighbours(i).filter(|j| areas.nodes[*j].inside).count() < 4;
            let cells: &[(i32, i32)] = if edge { &near } else { &[(0, 0)] };
            for (dx, dz) in cells {
                if let Some((nx, nz)) = r.beside(x, z, *dx, *dz)
                    && self.within(r.middle(nx, nz), 0.0)
                    && !self.has(self.room_at(nx, nz), node.height)
                {
                    self.room[nz * size[0] + nx].push(node.height);
                }
            }
        }
    }

    fn around_rooms(&mut self) {
        let size = self.size();
        let r = &self.areas.raster;
        // a wall may not stand where somebody else may be, at another height
        let in_way = |n: &Node, h: f32| {
            let (low, high) = (
                f64::from(n.height) + self.body.step,
                f64::from(n.height) + self.body.height,
            );
            !self.same(n.height, h) && low < f64::from(h) + BARRIER && high > f64::from(h) - 0.1
        };
        let mut found = Vec::new();
        for z in 0..size[1] {
            for x in 0..size[0] {
                for h in self.room_at(x, z) {
                    for (dx, dz) in BESIDE {
                        let Some((nx, nz)) = r.beside(x, z, dx, dz) else {
                            continue;
                        };
                        let between = (r.middle(x, z) + r.middle(nx, nz)) * 0.5;
                        if self.has(self.room_at(nx, nz), *h)
                            || self.used(nx, nz, *h, |n| in_way(n, *h))
                            || self.in_opening(between, DVec2::new(f64::from(dx), f64::from(dz)), *h)
                        {
                            continue;
                        }
                        found.push(if dx == 0 {
                            ((true, z.max(nz), key(*h)), x)
                        } else {
                            ((false, x.max(nx), key(*h)), z)
                        });
                    }
                }
            }
        }
        for (line, cell) in found {
            self.edges.entry(line).or_default().insert(cell);
        }
    }

    /// Closes the shell itself all along the rooms, also behind the furniture, where nobody stands but somebody may climb.
    fn along_shell(&mut self) {
        let size = self.size();
        let r = &self.areas.raster;
        for (side, high_end) in [(true, false), (true, true), (false, false), (false, true)] {
            let count = size[usize::from(side)];
            let end = if high_end { self.hull.1 } else { self.hull.0 };
            let wall = if side { end.x } else { end.y };
            let mut levels: Vec<Vec<f32>> = vec![Vec::new(); count];
            for n in self.areas.nodes.iter().filter(|n| n.inside) {
                let m = r.middle(n.x as usize, n.z as usize);
                let (off, i) = if side {
                    (m.x - wall, n.z)
                } else {
                    (m.y - wall, n.x)
                };
                let list = &mut levels[i as usize];
                if off.abs() < SHELL && !list.contains(&n.height) {
                    list.push(n.height);
                }
            }
            let line = ((wall - r.origin[usize::from(!side)]) / CELL).round().max(0.0) as usize;
            let near = (1.0 / CELL) as usize;
            // the lines end where they meet, not somewhere beside the vehicle
            let (low, high) = if side {
                (self.hull.0.y, self.hull.1.y)
            } else {
                (self.hull.0.x, self.hull.1.x)
            };
            let o = r.origin[usize::from(side)];
            for i in (0..count).filter(|i| (low..high).contains(&(o + (*i as f64 + 0.5) * CELL))) {
                let mut heights = levels[i.saturating_sub(near)..(i + near).min(count)].concat();
                heights.sort_by(f32::total_cmp);
                let mut last = f32::NEG_INFINITY;
                for h in heights {
                    if h < last + 0.9 * BARRIER as f32 {
                        continue;
                    }
                    last = h;
                    let m = r.middle(i.min(size[0] - 1), i.min(size[1] - 1));
                    let (at, way) = if side {
                        (DVec2::new(wall, m.y), DVec2::X)
                    } else {
                        (DVec2::new(m.x, wall), DVec2::Y)
                    };
                    let way = if high_end { way } else { -way };
                    // a step or a running board outside keeps its way
                    let taken = |n: &Node| !n.inside && f64::from((n.height - h).abs()) < BARRIER;
                    let used = r.cell_of(at).is_some_and(|(x, z)| self.used(x, z, h, taken));
                    if !used && !self.in_opening(at, way, h) {
                        self.edges.entry((!side, line, key(h))).or_default().insert(i);
                    }
                }
            }
        }
    }

    /// The body reaches a little over the edge of what it can stand on, and whoever climbs over the furniture may come down
    /// where the model has no floor at all, as under some seats.
    fn net(&self) -> Vec<Triangle> {
        let r = &self.areas.raster;
        let step = self.body.step as f32;
        let lacks_floor = |x: usize, z: usize, h: f32| {
            let floors = &r.column(x, z).floors;
            // over the edge of a landing there is a step down, not a hole
            let lower = h - 2.6..h - step;
            !floors.iter().any(|f| self.same(f.height, h))
                && !(floors.iter().any(|f| lower.contains(&f.height))
                    && self.used(x, z, h, |n| lower.contains(&n.height)))
                && !self.in_opening(r.middle(x, z), DVec2::ZERO, h)
        };
        let size = self.size();
        let mut missing: BTreeMap<(usize, usize), Vec<f32>> = BTreeMap::new();
        let mut edge: Vec<(usize, usize, f32)> = Vec::new();
        for (i, heights) in self.room.iter().enumerate() {
            let (x, z) = (i % size[0], i / size[0]);
            for h in heights.iter().filter(|h| lacks_floor(x, z, **h)) {
                missing.entry((z, x)).or_default().push(*h);
                edge.push((x, z, *h));
            }
        }
        for _ in 0..NET {
            let mut next = Vec::new();
            for (x, z, h) in edge {
                for (dx, dz) in BESIDE {
                    let Some((nx, nz)) = r.beside(x, z, dx, dz) else {
                        continue;
                    };
                    let known = self.has(self.room_at(nx, nz), h)
                        || missing.get(&(nz, nx)).is_some_and(|list| self.has(list, h));
                    if !known && self.within(r.middle(nx, nz), 0.0) && lacks_floor(nx, nz, h) {
                        missing.entry((nz, nx)).or_default().push(h);
                        next.push((nx, nz, h));
                    }
                }
            }
            edge = next;
        }
        let cells = missing
            .iter()
            .flat_map(|((z, x), heights)| heights.iter().map(move |h| (*x, *z, *h)));
        self.areas.floor_over(cells)
    }

    fn walls(&self, out: &mut Vec<Triangle>) -> f64 {
        let mut length = 0.0;
        for ((along_x, line, key), cells) in &self.edges {
            let low = f64::from(*key) * 0.05 - 0.1;
            let mut run: Option<(usize, usize)> = None;
            let mut close = |run: Option<(usize, usize)>| {
                if let Some((from, to)) = run {
                    let o = self.areas.raster.origin;
                    let (from, to, line) = (from as f64 * CELL, (to + 1) as f64 * CELL, *line as f64 * CELL);
                    let (a, b) = if *along_x {
                        (o + DVec2::new(from, line), o + DVec2::new(to, line))
                    } else {
                        (o + DVec2::new(line, from), o + DVec2::new(line, to))
                    };
                    length += to - from;
                    out.extend(quad(a, b, low, low + BARRIER).map(|t| Triangle::new(t, Surface::Barrier)));
                }
            };
            for c in cells {
                run = match run {
                    Some((from, to)) if *c == to + 1 => Some((from, *c)),
                    other => {
                        close(other);
                        Some((*c, *c))
                    }
                };
            }
            close(run);
        }
        length
    }
}
