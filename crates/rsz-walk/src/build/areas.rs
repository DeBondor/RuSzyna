// SPDX-License-Identifier: MPL-2.0
//! Where a body fits, and which of these places can be reached from each other.

use super::raster::{CELL, Raster};
use super::{PartRole, Soup, VehicleHints};
use crate::body::Body;
use crate::geom::lift;
use crate::grid::{GridNode, WalkGrid};
use crate::mesh::{Surface, Triangle};
use crate::vehicle::{Access, Opening};
use rsz_core::glam::{DVec2, DVec3};

/// Gaps in the floor up to this wide are filled, m.
const GAP: f64 = 0.35;
/// The roof of a room is at most this high above its floor, m.
const ROOF: f64 = 3.6;
/// Nobody stands higher than this but in a room, m.
const HIGHEST: f64 = 2.4;
/// A closed space which only the model of the outside has, larger than any entry, isn't for people when others are, m^2.
const ENTRY: f64 = 6.0;
/// A closed space of a vehicle without a model of the inside, larger than this, isn't for people, m^2.
const HOLLOW: f64 = 1.5;

/// A place to stand over a cell.
#[derive(Clone, Copy, Debug)]
pub(super) struct Node {
    pub x: u32,
    pub z: u32,
    pub height: f32,
    pub area: u32,
    pub covered: bool,
    /// On a floor of a model of the inside.
    pub inner: bool,
    pub inside: bool,
}

/// Places one can walk between.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Area {
    pub cells: usize,
    pub covered: usize,
    pub inner: usize,
    /// In a room of the vehicle.
    pub room: bool,
    /// The top of a seat, a table or a desk: one can climb there, but it is no floor.
    pub furniture: bool,
}

/// All places to stand of a vehicle.
#[derive(Debug)]
pub(super) struct Areas {
    pub raster: Raster,
    starts: Vec<u32>,
    pub nodes: Vec<Node>,
    /// The largest room first.
    pub areas: Vec<Area>,
}

/// The cells whose middle is this close.
fn disc(radius: f64) -> Vec<(i32, i32)> {
    let n = (radius / CELL).ceil() as i32;
    (-n..=n)
        .flat_map(|z| (-n..=n).map(move |x| (x, z)))
        .filter(|(x, z)| f64::from(x * x + z * z).sqrt() * CELL <= radius)
        .collect()
}

impl Areas {
    pub fn find(soup: &Soup, openings: &[Opening]) -> Self {
        let mut raster = Raster::new(soup);
        raster.fill_gaps(GAP);
        let mut areas = Self {
            starts: Vec::new(),
            nodes: Vec::new(),
            areas: Vec::new(),
            raster,
        };
        areas.find_nodes();
        areas.connect();
        let has_inside = soup.pieces.iter().any(|p| p.role != PartRole::Exterior);
        areas.judge(soup, openings, has_inside);
        areas
    }

    fn find_nodes(&mut self) {
        let body = Body::default();
        // a little less than the body, since a cell counts as taken when anything touches it
        let (trunk, head) = (disc(body.slim_radius - 0.01), disc(body.head_radius - 0.02));
        let r = &self.raster;
        self.starts.push(0);
        for z in 0..r.size[1] {
            for x in 0..r.size[0] {
                let column = r.column(x, z);
                for (i, f) in column.floors.iter().enumerate() {
                    let h = f64::from(f.height);
                    let hidden = column
                        .floors
                        .get(i + 1)
                        .is_some_and(|up| f64::from(up.height) <= h + body.step);
                    if hidden {
                        continue;
                    }
                    let free = |cells: &[(i32, i32)], low: f64, high: f64| {
                        cells.iter().all(|(dx, dz)| {
                            r.beside(x, z, *dx, *dz)
                                .is_none_or(|(nx, nz)| !r.column(nx, nz).blocked(low, high))
                        })
                    };
                    let neck = h + body.duck_height - 0.22;
                    if free(&trunk, h + body.step + 0.02, neck) && free(&head, neck, h + body.duck_height) {
                        self.nodes.push(Node {
                            x: x as u32,
                            z: z as u32,
                            height: f.height,
                            area: u32::MAX,
                            covered: column.blocked(h + body.duck_height - 0.1, h + ROOF),
                            inner: f.inner && h <= HIGHEST,
                            inside: false,
                        });
                    }
                }
                self.starts.push(self.nodes.len() as u32);
            }
        }
    }

    /// The numbers of the nodes over a cell.
    pub fn over(&self, x: usize, z: usize) -> std::ops::Range<usize> {
        let at = z * self.raster.size[0] + x;
        self.starts[at] as usize..self.starts[at + 1] as usize
    }

    /// The node over a cell closest to a height, if it is within a step.
    pub fn step_to(&self, x: usize, z: usize, height: f32) -> Option<usize> {
        let step = Body::default().step as f32;
        self.over(x, z)
            .map(|i| (i, (self.nodes[i].height - height).abs()))
            .filter(|(_, d)| *d <= step)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    pub fn neighbours(&self, node: usize) -> impl Iterator<Item = usize> + '_ {
        let n = self.nodes[node];
        [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .into_iter()
            .filter_map(move |(dx, dz)| {
                let (x, z) = self.raster.beside(n.x as usize, n.z as usize, dx, dz)?;
                self.step_to(x, z, n.height)
            })
    }

    fn connect(&mut self) {
        let mut found: Vec<Area> = Vec::new();
        for start in 0..self.nodes.len() {
            if self.nodes[start].area != u32::MAX {
                continue;
            }
            let id = found.len() as u32;
            let mut area = Area::default();
            let mut open = vec![start];
            self.nodes[start].area = id;
            while let Some(i) = open.pop() {
                area.cells += 1;
                area.covered += usize::from(self.nodes[i].covered);
                area.inner += usize::from(self.nodes[i].inner);
                let next: Vec<usize> = self.neighbours(i).collect();
                for j in next {
                    if self.nodes[j].area == u32::MAX {
                        self.nodes[j].area = id;
                        open.push(j);
                    }
                }
            }
            found.push(area);
        }
        self.areas = found;
    }

    /// Tells rooms from steps and open floors, throws away what is neither, and numbers the areas by size.
    fn judge(&mut self, soup: &Soup, openings: &[Opening], has_inside: bool) {
        let cell = CELL * CELL;
        let mut keep: Vec<(usize, Area)> = Vec::new();
        let known = self
            .areas
            .iter()
            .any(|a| 2 * a.inner > a.cells && a.cells as f64 * cell > 0.5);
        for (i, a) in self.areas.iter().enumerate() {
            let covered = a.covered as f64 > 0.6 * a.cells as f64;
            let size = a.cells as f64 * cell;
            // the ceiling may be missing, but what the model of the inside has as its floor is a room anyhow
            let inner = 2 * a.inner > a.cells;
            let room = (covered || inner) && has_inside && size >= 0.1;
            // the shell of a locomotive is empty where the machines are: no room, when the rooms have models of their own
            let shell = known && a.inner == 0 && size > ENTRY;
            let hollow = covered && (shell || !has_inside && size > HOLLOW);
            if hollow || a.cells < 6 {
                continue;
            }
            let furniture = room && size < 2.0 && self.is_furniture(i as u32);
            keep.push((
                i,
                Area {
                    room,
                    furniture,
                    ..*a
                },
            ));
        }
        keep.sort_by_key(|(_, a)| (!a.room, a.furniture, usize::MAX - a.cells));
        keep.truncate(usize::from(u16::MAX));
        let mut number = vec![u32::MAX; self.areas.len()];
        for (new, (old, _)) in keep.iter().enumerate() {
            number[*old] = new as u32;
        }
        self.areas = keep.into_iter().map(|k| k.1).collect();
        let hull = soup.hull;
        let mut nodes = Vec::with_capacity(self.nodes.len());
        let mut starts = Vec::with_capacity(self.starts.len());
        starts.push(0);
        for cell in 0..self.starts.len() - 1 {
            for i in self.starts[cell] as usize..self.starts[cell + 1] as usize {
                let mut n = self.nodes[i];
                n.area = number[n.area as usize];
                if n.area == u32::MAX || (!self.areas[n.area as usize].room && f64::from(n.height) > HIGHEST)
                {
                    continue;
                }
                let p = lift(
                    self.raster.middle(n.x as usize, n.z as usize),
                    f64::from(n.height),
                );
                let within = p.x > hull.min.x && p.x < hull.max.x && p.z > hull.min.z && p.z < hull.max.z;
                let past_a_door = openings.iter().any(|o| {
                    let to = p - o.center;
                    let (n, a) = (
                        to.x * o.outward.x + to.z * o.outward.y,
                        to.x * o.along().x + to.z * o.along().y,
                    );
                    o.closes() && n > 0.0 && n < 1.5 && a.abs() < o.width * 0.5 + 0.3
                });
                n.inside = self.areas[n.area as usize].room && within && !past_a_door;
                nodes.push(n);
            }
            starts.push(nodes.len() as u32);
        }
        self.nodes = nodes;
        self.starts = starts;
    }

    /// Whether an area stands out of a floor right beside it.
    fn is_furniture(&self, area: u32) -> bool {
        let (mut high, mut all) = (0, 0);
        for n in self.nodes.iter().filter(|n| n.area == area) {
            all += 1;
            let p = lift(
                self.raster.middle(n.x as usize, n.z as usize),
                f64::from(n.height) - 0.6,
            );
            let below = self.nearest(p, 0.6, |m| {
                m.area != area && (0.3..1.2).contains(&(n.height - m.height))
            });
            high += usize::from(below.is_some());
        }
        high * 2 > all
    }

    pub fn place(&self, node: usize) -> DVec3 {
        let n = &self.nodes[node];
        lift(
            self.raster.middle(n.x as usize, n.z as usize),
            f64::from(n.height),
        )
    }

    /// The node closest to a place, a metre of height counting as three, among those which pass.
    pub fn nearest(&self, p: DVec3, reach: f64, pass: impl Fn(&Node) -> bool) -> Option<usize> {
        let mut best: Option<(f64, usize)> = None;
        let n = (reach / CELL).ceil() as i32;
        let c = ((DVec2::new(p.x, p.z) - self.raster.origin) / CELL).floor();
        if !c.is_finite() || c.abs().max_element() > 1e6 {
            return None;
        }
        for dz in -n..=n {
            for dx in -n..=n {
                let (x, z) = (c.x as i64 + i64::from(dx), c.y as i64 + i64::from(dz));
                let (Ok(x), Ok(z)) = (usize::try_from(x), usize::try_from(z)) else {
                    continue;
                };
                if x >= self.raster.size[0] || z >= self.raster.size[1] {
                    continue;
                }
                for i in self.over(x, z) {
                    let q = self.place(i);
                    let off = DVec2::new(q.x - p.x, q.z - p.z).length();
                    let far = off + 3.0 * (q.y - p.y).abs();
                    if off <= reach && pass(&self.nodes[i]) && best.is_none_or(|b| far < b.0) {
                        best = Some((far, i));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    pub fn room_area(&self) -> f64 {
        self.floors().map(|a| a.cells).sum::<usize>() as f64 * CELL * CELL
    }

    fn floors(&self) -> impl Iterator<Item = &Area> {
        self.areas.iter().filter(|a| a.room && !a.furniture)
    }

    pub fn reachable_share(&self) -> f64 {
        let all = self.room_area();
        match self.areas.first() {
            Some(a) if a.room && all > 0.0 => a.cells as f64 * CELL * CELL / all,
            _ => 0.0,
        }
    }

    pub fn access(&self, soup: &Soup, hints: &VehicleHints) -> Access {
        let rooms = self.nodes.iter().filter(|n| n.inside);
        let ends = rooms.fold(None, |e: Option<(u32, u32)>, n| {
            Some(e.map_or((n.z, n.z), |(a, b)| (a.min(n.z), b.max(n.z))))
        });
        let has_interior = soup.pieces.iter().any(|p| p.role == PartRole::Interior);
        match ends {
            // a cab is a room too, but nobody walks through it
            Some((a, b)) if f64::from(b - a) * CELL > 3.0 && (has_interior || hints.cabs.len() > 1) => {
                Access::Interior
            }
            Some(_) => Access::Cab,
            None if self.nodes.is_empty() => Access::None,
            None => Access::Outside,
        }
    }

    /// Whether a filled cell is of use to anybody.
    fn wanted(&self, x: usize, z: usize, height: f32) -> bool {
        (-5..=5).any(|dz| {
            (-5..=5).any(|dx| {
                self.raster
                    .beside(x, z, dx, dz)
                    .is_some_and(|(nx, nz)| self.step_to(nx, nz, height).is_some())
            })
        })
    }

    fn filled(&self) -> impl Iterator<Item = (usize, usize, f32)> + '_ {
        let [nx, nz] = self.raster.size;
        (0..nz)
            .flat_map(move |z| (0..nx).map(move |x| (x, z)))
            .flat_map(move |(x, z)| {
                self.raster
                    .column(x, z)
                    .floors
                    .iter()
                    .filter(|f| f.filled)
                    .map(move |f| (x, z, f.height))
            })
            .filter(|(x, z, h)| self.wanted(*x, *z, *h))
    }

    pub fn filled_area(&self) -> f64 {
        self.filled().count() as f64 * CELL * CELL
    }

    /// The floor put into the gaps.
    pub fn filling(&self) -> Vec<Triangle> {
        self.floor_over(self.filled())
    }

    /// A floor over some cells, those beside each other at the same height as one.
    pub fn floor_over(&self, cells: impl Iterator<Item = (usize, usize, f32)>) -> Vec<Triangle> {
        let mut out = Vec::new();
        let mut run: Option<(usize, usize, usize, f32)> = None;
        let mut close = |run: Option<(usize, usize, usize, f32)>| {
            if let Some((x0, x1, z, h)) = run {
                let low = self.raster.origin + DVec2::new(x0 as f64, z as f64) * CELL;
                let high = self.raster.origin + DVec2::new(x1 as f64 + 1.0, z as f64 + 1.0) * CELL;
                let y = f64::from(h);
                let q = [
                    DVec3::new(low.x, y, low.y),
                    DVec3::new(high.x, y, low.y),
                    DVec3::new(high.x, y, high.y),
                    DVec3::new(low.x, y, high.y),
                ];
                out.push(Triangle::new([q[0], q[1], q[2]], Surface::Floor));
                out.push(Triangle::new([q[0], q[2], q[3]], Surface::Floor));
            }
        };
        for (x, z, h) in cells {
            run = match run {
                Some((x0, x1, rz, rh)) if rz == z && x == x1 + 1 && (rh - h).abs() < 0.004 => {
                    Some((x0, x, z, rh))
                }
                other => {
                    close(other);
                    Some((x, x, z, h))
                }
            };
        }
        close(run);
        out
    }

    pub fn into_grid(self) -> WalkGrid {
        let columns: Vec<Vec<GridNode>> = (0..self.starts.len() - 1)
            .map(|c| {
                self.nodes[self.starts[c] as usize..self.starts[c + 1] as usize]
                    .iter()
                    .map(|n| GridNode {
                        height: n.height,
                        area: n.area.min(u32::from(u16::MAX)) as u16,
                        inside: n.inside,
                    })
                    .collect()
            })
            .collect();
        WalkGrid::new(self.raster.origin, CELL, self.raster.size, &columns)
    }
}
