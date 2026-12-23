// SPDX-License-Identifier: MPL-2.0
//! The triangles people touch in the end: those of the models which matter, and those the models lack.

use super::areas::Areas;
use super::raster::CELL;
use super::{BuildReport, PartRole, Soup, VehicleHints, cut};
use crate::body::FIRM;
use crate::config::WalkConfig;
use crate::geom::{Aabb, flat, up_normal};
use crate::mesh::{Surface, Triangle};
use rsz_core::glam::{DVec2, DVec3};
use std::collections::{BTreeMap, BTreeSet};

/// Triangles with every edge shorter than this are put together into posts.
const TINY: f64 = 0.06;

pub(super) fn add_from_config(soup: &mut Soup, config: &WalkConfig) {
    for h in &config.holes {
        let b = Aabb::new(h.min, h.max);
        let pieces = std::mem::take(&mut soup.pieces);
        for p in pieces {
            match cut::outside(&p.t.corners(), &b) {
                None => soup.pieces.push(p),
                Some(left) => soup.pieces.extend(left.into_iter().map(|t| super::Piece {
                    t: Triangle::new(t, p.t.surface),
                    ..p
                })),
            }
        }
    }
    let role = if soup.pieces.iter().any(|p| p.role == PartRole::Interior) {
        PartRole::Interior
    } else {
        PartRole::Exterior
    };
    for f in &config.floors {
        for i in 1..f.corners.len().saturating_sub(1) {
            soup.add(
                [f.corners[0], f.corners[i], f.corners[i + 1]],
                Surface::Floor,
                role,
            );
        }
    }
    for w in &config.walls {
        let up = DVec3::Y * w.height;
        soup.add_quad([w.from, w.to, w.to + up, w.from + up], Surface::Solid, role);
    }
}

/// A cab which has no model still lets the driver in: a plain room around the box of the `.mmd`.
pub(super) fn add_cab_rooms(soup: &mut Soup, hints: &VehicleHints, report: &mut BuildReport) {
    for c in &hints.cabs {
        let (min, max) = (c.min.min(c.max), c.min.max(c.max));
        let proper = min.is_finite() && max.is_finite() && (max - min).max_element() < 30.0;
        // cab 0 is the engine room; without a model there is nothing to be guessed about it
        if !proper || c.cab == 0 {
            continue;
        }
        let y = c.min.y;
        let middle = (min + max) * 0.5;
        let has_floor = soup.pieces.iter().any(|p| {
            let b = Aabb::of(p.t.corners());
            p.role != PartRole::Exterior
                && (b.min.y - y).abs() < 0.6
                && b.min.x <= middle.x + 0.5
                && b.max.x >= middle.x - 0.5
                && b.min.z <= max.z
                && b.max.z >= min.z
                && up_normal(&p.t.corners()).is_some_and(|n| n.y >= FIRM)
        });
        if has_floor {
            continue;
        }
        let grow = |low: f64, high: f64, end: (f64, f64)| {
            let half = (0.5 * (high - low) + 0.25).max(0.45);
            let m = 0.5 * (low + high);
            ((m - half).max(end.0 + 0.05), (m + half).min(end.1 - 0.05))
        };
        let (x0, x1) = grow(min.x, max.x, (soup.hull.min.x, soup.hull.max.x));
        let (z0, z1) = grow(min.z, max.z, (soup.hull.min.z, soup.hull.max.z));
        if x1 - x0 < 0.6 || z1 - z0 < 0.6 {
            continue;
        }
        // whatever of the outer shell is in there would stand in the way
        let room = Aabb::new(DVec3::new(x0, y + 0.02, z0), DVec3::new(x1, y + 2.0, z1));
        let pieces = std::mem::take(&mut soup.pieces);
        for p in pieces {
            match cut::outside(&p.t.corners(), &room) {
                Some(left) => soup.pieces.extend(left.into_iter().map(|t| super::Piece {
                    t: Triangle::new(t, p.t.surface),
                    ..p
                })),
                None => soup.pieces.push(p),
            }
        }
        let role = PartRole::Cab(c.cab);
        let at = |x: f64, y: f64, z: f64| DVec3::new(x, y, z);
        let top = y + 2.1;
        soup.add_quad(
            [at(x0, y, z0), at(x1, y, z0), at(x1, y, z1), at(x0, y, z1)],
            Surface::Floor,
            role,
        );
        for (a, b) in [
            ((x0, z0), (x1, z0)),
            ((x1, z0), (x1, z1)),
            ((x1, z1), (x0, z1)),
            ((x0, z1), (x0, z0)),
        ] {
            let q = [
                at(a.0, y, a.1),
                at(b.0, y, b.1),
                at(b.0, top, b.1),
                at(a.0, top, a.1),
            ];
            soup.add_quad(q, Surface::Solid, role);
        }
        soup.add_quad(
            [at(x0, top, z0), at(x1, top, z0), at(x1, top, z1), at(x0, top, z1)],
            Surface::Solid,
            role,
        );
        // the doors have to be cut into these walls
        for p in soup
            .pieces
            .iter_mut()
            .rev()
            .take(12)
            .filter(|p| p.t.surface == Surface::Solid)
        {
            p.fixed = false;
        }
        report.notes.push(format!(
            "cab {} has no model: a plain room takes its place",
            c.cab
        ));
    }
}

/// What of the models anybody can touch. Things finer than a hand become posts, so that a detailed desk costs no more than
/// a plain one.
pub(super) fn collect(soup: &Soup, areas: &Areas) -> Vec<Triangle> {
    let reach = Reach::new(areas);
    let hull = &soup.hull;
    let mut out = Vec::with_capacity(soup.pieces.len() / 2);
    let mut posts: BTreeMap<(usize, usize), BTreeSet<i32>> = BTreeMap::new();
    for p in &soup.pieces {
        let corners = p.t.corners();
        let b = Aabb::of(corners);
        let touched = if p.role == PartRole::Exterior {
            // from outside everything up to the height of a head on a high platform matters
            b.min.y < hull.min.y.max(0.0) + 3.6 || reach.touches(areas, &b)
        } else {
            reach.touches(areas, &b)
        };
        if !touched {
            continue;
        }
        let longest = (0..3)
            .map(|i| corners[i].distance(corners[(i + 1) % 3]))
            .fold(0.0, f64::max);
        let slope = up_normal(&corners).map_or(0.0, |n| n.y);
        if longest < TINY && !p.fixed && !(p.t.surface == Surface::Floor && slope > 0.9) {
            if let Some(cell) = areas.raster.cell_of(flat(b.center())) {
                let bins = posts.entry(cell).or_default();
                for y in (b.min.y / 0.1).floor() as i32..=(b.max.y / 0.1).floor() as i32 {
                    bins.insert(y);
                }
            }
            continue;
        }
        out.push(p.t);
    }
    for ((x, z), bins) in posts {
        let m = areas.raster.middle(x, z);
        let mut run: Option<(i32, i32)> = None;
        let mut close = |run: Option<(i32, i32)>| {
            if let Some((from, to)) = run {
                let (low, high) = (f64::from(from) * 0.1, f64::from(to + 1) * 0.1);
                for d in [DVec2::new(CELL * 0.5, 0.0), DVec2::new(0.0, CELL * 0.5)] {
                    let q = quad(m - d, m + d, low, high);
                    out.extend(q.map(|t| Triangle::new(t, Surface::Solid)));
                }
            }
        };
        for b in bins {
            run = match run {
                Some((from, to)) if b == to + 1 => Some((from, b)),
                other => {
                    close(other);
                    Some((b, b))
                }
            };
        }
        close(run);
    }
    out
}

pub(super) fn quad(a: DVec2, b: DVec2, low: f64, high: f64) -> [[DVec3; 3]; 2] {
    let at = |p: DVec2, y: f64| DVec3::new(p.x, y, p.y);
    [
        [at(a, low), at(b, low), at(b, high)],
        [at(a, low), at(b, high), at(a, high)],
    ]
}

/// The heights over every cell which the body of somebody standing nearby takes.
struct Reach {
    heights: Vec<(f32, f32)>,
}

impl Reach {
    fn new(areas: &Areas) -> Self {
        let size = areas.raster.size;
        let mut heights = vec![(f32::INFINITY, f32::NEG_INFINITY); size[0] * size[1]];
        let grow = |to: &mut (f32, f32), from: (f32, f32)| {
            *to = (to.0.min(from.0), to.1.max(from.1));
        };
        for n in &areas.nodes {
            let at = n.z as usize * size[0] + n.x as usize;
            grow(&mut heights[at], (n.height - 0.5, n.height + 3.2));
        }
        // 8 cells are the body, a jump forward and a little more; first along one axis, then along the other
        const N: usize = 9;
        for (step, count, lines) in [(1, size[0], size[1]), (size[0], size[1], size[0])] {
            let before = heights.clone();
            for line in 0..lines {
                let start = if step == 1 { line * size[0] } else { line };
                for i in 0..count {
                    for j in i.saturating_sub(N)..=(i + N).min(count - 1) {
                        grow(&mut heights[start + i * step], before[start + j * step]);
                    }
                }
            }
        }
        Self { heights }
    }

    fn touches(&self, areas: &Areas, b: &Aabb) -> bool {
        let r = &areas.raster;
        let clamp = |v: f64, axis: usize| {
            ((v - r.origin[axis]) / CELL)
                .floor()
                .clamp(0.0, r.size[axis] as f64 - 1.0) as usize
        };
        (clamp(b.min.z, 1)..=clamp(b.max.z, 1)).any(|z| {
            (clamp(b.min.x, 0)..=clamp(b.max.x, 0)).any(|x| {
                let (low, high) = self.heights[z * r.size[0] + x];
                b.min.y <= f64::from(high) && b.max.y >= f64::from(low)
            })
        })
    }
}
