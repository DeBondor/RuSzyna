// SPDX-License-Identifier: MPL-2.0
//! Doors, gangways, and the holes in the walls they need.

use super::areas::Areas;
use super::raster::CELL;
use super::{BuildReport, PartRole, Piece, Soup, VehicleHints, Wing, cut};
use crate::body::FIRM;
use crate::config::{DoorKind, Facing, WalkConfig};
use crate::geom::{Aabb, lift, up_normal};
use crate::mesh::{Surface, Triangle};
use crate::vehicle::{Leaf, Opening, OpeningKind, Side};
use rsz_core::End;
use rsz_core::glam::{DVec2, DVec3};
use std::collections::BTreeMap;

const DOOR_WIDTH: f64 = 0.9;
const DOOR_HEIGHT: f64 = 2.0;
const GANGWAY_WIDTH: f64 = 0.7;
/// A gangway is guessed when a room comes this close to the end of the vehicle, m.
const GANGWAY_REACH: f64 = 1.3;

fn out_of(facing: Facing) -> DVec2 {
    match facing {
        Facing::Left => DVec2::X,
        Facing::Right => DVec2::NEG_X,
        Facing::Front => DVec2::Y,
        Facing::Rear => DVec2::NEG_Y,
    }
}

/// All openings which are written down, named or told by the definition of the vehicle.
pub(super) fn find(
    soup: &Soup,
    areas: &Areas,
    hints: &VehicleHints,
    config: &WalkConfig,
    report: &mut BuildReport,
) -> Vec<Opening> {
    let guess = config.guesses();
    let mut out: Vec<Opening> = Vec::new();
    from_config(soup, areas, config, report, &mut out);
    if guess.doors {
        for door in join_wings(&soup.wings) {
            let o = from_wing(&door, soup, areas);
            if !overlaps(&out, &o) {
                out.push(o);
            }
        }
        for (z, side) in &hints.doors {
            if let Some(o) = from_hint(*z, *side, soup, areas).filter(|o| !overlaps(&out, o)) {
                out.push(o);
            }
        }
        cab_doors(soup, areas, &mut out);
    }
    for end in End::BOTH {
        let written = config.gangways.iter().find(|g| End::from(g.end) == end);
        if written.is_none() && !guess.gangways {
            continue;
        }
        let place = written.and_then(|g| g.position);
        let found = gangway(end, soup, areas, hints);
        let center = match (place, written, found) {
            (Some(p), _, _) => p,
            (None, _, Some(p)) => p,
            (None, Some(_), None) => {
                report.notes.push(format!(
                    "the gangway at the {end:?} end needs a `position`: no floor leads there"
                ));
                continue;
            }
            (None, None, None) => continue,
        };
        out.push(Opening {
            name: format!("gangway {end:?}").to_lowercase(),
            kind: OpeningKind::Gangway(end),
            center,
            outward: DVec2::new(0.0, end.sign()),
            width: written.and_then(|g| g.width).unwrap_or(GANGWAY_WIDTH),
            height: written.and_then(|g| g.height).unwrap_or(DOOR_HEIGHT),
            leaf: Leaf::Both,
        });
    }
    out
}

fn overlaps(all: &[Opening], new: &Opening) -> bool {
    all.iter().any(|o| {
        o.outward == new.outward
            && (o.center - new.center).dot(lift(o.along(), 0.0)).abs() < 0.5 * (o.width + new.width)
            && (o.center - new.center).dot(lift(o.outward, 0.0)).abs() < 0.8
    })
}

fn from_config(
    soup: &Soup,
    areas: &Areas,
    config: &WalkConfig,
    report: &mut BuildReport,
    out: &mut Vec<Opening>,
) {
    for (i, (d, bounds)) in config.doors.iter().zip(&soup.door_boxes).enumerate() {
        let name = d.name.clone().unwrap_or_else(|| {
            d.submodels
                .first()
                .cloned()
                .unwrap_or_else(|| format!("door {}", i + 1))
        });
        if d.position.is_none() && bounds.is_empty() {
            report
                .notes
                .push(format!("door `{name}`: no submodel has any of its names"));
            continue;
        }
        let size = bounds.size();
        let facing = d.facing.unwrap_or_else(|| {
            let p = d.position.unwrap_or_else(|| bounds.center());
            if bounds.is_empty() || size.x < size.z {
                if p.x >= 0.0 { Facing::Left } else { Facing::Right }
            } else if p.z >= 0.0 {
                Facing::Front
            } else {
                Facing::Rear
            }
        });
        let outward = out_of(facing);
        let center = d.position.unwrap_or_else(|| {
            let c = bounds.center();
            DVec3::new(c.x, floor_at(areas, c, outward).unwrap_or(bounds.min.y), c.z)
        });
        let wide = if outward.x != 0.0 { size.z } else { size.x };
        let kind = match (d.kind, facing) {
            (DoorKind::Interior, _) => OpeningKind::Interior,
            (DoorKind::Manual, _) => OpeningKind::Manual,
            (DoorKind::Side, Facing::Left) => OpeningKind::Side(Side::Left),
            (DoorKind::Side, Facing::Right) => OpeningKind::Side(Side::Right),
            // the physics has doors on the sides only
            (DoorKind::Side, Facing::Front | Facing::Rear) => OpeningKind::Manual,
        };
        out.push(Opening {
            name,
            kind,
            center,
            outward,
            width: d.width.unwrap_or(if bounds.is_empty() {
                DOOR_WIDTH
            } else {
                wide.clamp(0.5, 5.0)
            }),
            height: d.height.unwrap_or(if bounds.is_empty() {
                DOOR_HEIGHT
            } else {
                (bounds.max.y - center.y).clamp(1.6, 3.0)
            }),
            leaf: d.leaf,
        });
    }
}

/// The height of the floor of a room just within a wall.
fn floor_at(areas: &Areas, wall: DVec3, outward: DVec2) -> Option<f64> {
    [0.35, 0.6, 0.9, 1.2].into_iter().find_map(|back| {
        let p = DVec3::new(wall.x, wall.y - 1.0, wall.z) - lift(outward, 0.0) * back;
        let node = areas.nearest(p, 0.3, |n| n.inside)?;
        Some(areas.place(node).y)
    })
}

/// Leaves of the same doorway belong together: beside each other in the same wall.
fn join_wings(wings: &[Wing]) -> Vec<Wing> {
    let mut out: Vec<Wing> = Vec::new();
    for w in wings {
        let mut w = w.clone();
        // joining may bring it next to one more, so look until nothing changes
        loop {
            let near = out.iter().position(|o| {
                let (a, b) = (&o.bounds, &w.bounds);
                let gap = DVec3::new(0.15, 0.0, 0.15);
                let joined = a.union(*b).size();
                a.inflate(gap).intersects(b) && joined.x.max(joined.z) <= 3.2 && joined.x.min(joined.z) <= 0.7
            });
            match near {
                Some(i) => {
                    let o = out.remove(i);
                    w = Wing {
                        bounds: o.bounds.union(w.bounds),
                        name: o.name,
                    };
                }
                None => break,
            }
        }
        out.push(w);
    }
    out
}

fn from_wing(w: &Wing, soup: &Soup, areas: &Areas) -> Opening {
    let (c, size, hull) = (w.bounds.center(), w.bounds.size(), &soup.hull);
    let half = hull.size() * 0.5;
    let middle = hull.center();
    let on_side = size.x <= size.z && (c.x - middle.x).abs() > half.x - 0.6;
    let (outward, kind) = if on_side {
        let side = if c.x >= middle.x { Side::Left } else { Side::Right };
        (out_of(side.into()), OpeningKind::Side(side))
    } else if size.x <= size.z {
        (DVec2::X, OpeningKind::Interior)
    } else {
        // a leaf at an end too: it opens by itself, and the gangway behind it lets nobody out who shouldn't go
        (DVec2::Y, OpeningKind::Interior)
    };
    let floor = floor_at(areas, c, outward)
        .or_else(|| floor_at(areas, c, -outward))
        .filter(|y| (y - w.bounds.min.y).abs() < 0.6)
        .unwrap_or(w.bounds.min.y);
    Opening {
        name: w.name.clone(),
        kind,
        center: DVec3::new(c.x, floor, c.z),
        outward,
        width: if outward.x != 0.0 { size.z } else { size.x }.clamp(0.5, 5.0),
        height: (w.bounds.max.y - floor).clamp(1.6, 3.0),
        leaf: Leaf::Both,
    }
}

fn from_hint(z: f64, side: Side, soup: &Soup, areas: &Areas) -> Option<Opening> {
    let outward = out_of(side.into());
    let x = if side == Side::Left {
        soup.hull.max.x
    } else {
        soup.hull.min.x
    };
    let wall = DVec3::new(x, 0.0, z);
    if !z.is_finite() || z < soup.hull.min.z || z > soup.hull.max.z {
        return None;
    }
    // nothing tells the height, so the floor of the room closest to the wall there does
    let node = areas
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.inside)
        .map(|(i, _)| areas.place(i))
        .filter(|p| (p.z - z).abs() < 0.4 && (p.x - x).abs() < 1.2)
        .min_by(|a, b| (a.x - x).abs().total_cmp(&(b.x - x).abs()))?;
    Some(Opening {
        name: format!("door at {z:.1} m"),
        kind: OpeningKind::Side(side),
        center: DVec3::new(wall.x - outward.x * 0.06, node.y, z),
        outward,
        width: DOOR_WIDTH,
        height: DOOR_HEIGHT,
        leaf: Leaf::Both,
    })
}

/// A cab nobody can get into gets a door by hand on each side.
fn cab_doors(soup: &Soup, areas: &Areas, out: &mut Vec<Opening>) {
    let mut cabs: BTreeMap<u32, Vec<DVec3>> = BTreeMap::new();
    let has_cab = soup.pieces.iter().any(|p| matches!(p.role, PartRole::Cab(_)));
    let has_interior = soup.pieces.iter().any(|p| p.role == PartRole::Interior);
    if !has_cab || (has_interior && !out.is_empty()) {
        return;
    }
    for (i, n) in areas.nodes.iter().enumerate().filter(|(_, n)| n.inside) {
        cabs.entry(n.area).or_default().push(areas.place(i));
    }
    for places in cabs.values().filter(|p| p.len() as f64 * CELL * CELL >= 0.25) {
        for side in [Side::Left, Side::Right] {
            let outward = out_of(side.into());
            let x = if side == Side::Left {
                soup.hull.max.x
            } else {
                soup.hull.min.x
            };
            let closest = places
                .iter()
                .map(|p| (p.x - x).abs())
                .fold(f64::INFINITY, f64::min);
            if closest > 1.1 {
                continue;
            }
            // the middle of the stretch along the wall
            let mut row: Vec<DVec3> = places
                .iter()
                .copied()
                .filter(|p| (p.x - x).abs() < closest + 0.12)
                .collect();
            row.sort_by(|a, b| a.z.total_cmp(&b.z));
            let Some(p) = row.get(row.len() / 2) else {
                continue;
            };
            let o = Opening {
                name: format!("cab door {}", if side == Side::Left { "left" } else { "right" }),
                kind: OpeningKind::Manual,
                center: DVec3::new(x - outward.x * 0.05, p.y, p.z),
                outward,
                width: 0.65,
                height: 1.9,
                leaf: Leaf::Both,
            };
            if !overlaps(out, &o) {
                out.push(o);
            }
        }
    }
}

/// The middle of the threshold of a gangway, when a room leads to the middle of an end.
fn gangway(end: End, soup: &Soup, areas: &Areas, hints: &VehicleHints) -> Option<DVec3> {
    let hull = &soup.hull;
    let z = if end == End::Front { hull.max.z } else { hull.min.z };
    let near_end = |p: f64| (p - z).abs() < 4.0;
    // where somebody drives nobody passes
    let driven = hints.drivers.iter().any(|d| near_end(d.eyes.z))
        || soup
            .pieces
            .iter()
            .any(|p| matches!(p.role, PartRole::Cab(_)) && near_end(f64::from(p.t.points[0][2])));
    if driven || hints.size.is_some_and(|s| s.x < 2.0) {
        return None;
    }
    areas
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.inside && areas.areas[n.area as usize].cells as f64 * CELL * CELL > 0.3)
        .map(|(i, _)| areas.place(i))
        .filter(|p| p.x.abs() < 0.15 && (p.z - z).abs() < GANGWAY_REACH)
        .min_by(|a, b| (a.z - z).abs().total_cmp(&(b.z - z).abs()))
        .map(|p| DVec3::new(0.0, p.y, z))
}

/// A way through a wall, sorted by how thin it is: the cells between, whether along `x`, the line it starts from, and the two
/// areas.
type Hop = (i32, bool, u32, u32, u32);

/// Thin walls between two areas which can't be reached from each other get a door, one for each pair which needs it, where the
/// wall is thinnest.
pub(super) fn passages(areas: &Areas, known: &[Opening]) -> Vec<Opening> {
    /// From one place to stand to the next through a wall: two bodies' radii and the wall.
    const FAR: i32 = 14;
    let large = |a: u32| {
        let a = &areas.areas[a as usize];
        a.room && !a.furniture && a.cells as f64 * CELL * CELL >= 0.35
    };
    let mut hops: BTreeMap<Hop, Vec<(u32, f32)>> = BTreeMap::new();
    for n in &areas.nodes {
        if !n.inside || !large(n.area) {
            continue;
        }
        for along_x in [false, true] {
            // only from the edge of an area
            let (dx, dz) = if along_x { (1, 0) } else { (0, 1) };
            let next = |k: i32| areas.raster.beside(n.x as usize, n.z as usize, dx * k, dz * k);
            if next(1).is_some_and(|(x, z)| areas.step_to(x, z, n.height).is_some()) {
                continue;
            }
            for k in 2..=FAR {
                let Some((x, z)) = next(k) else {
                    break;
                };
                let Some(j) = areas.step_to(x, z, n.height) else {
                    continue;
                };
                let m = &areas.nodes[j];
                if m.area != n.area && m.inside && large(m.area) && (m.height - n.height).abs() < 0.15 {
                    let (line, across) = if along_x { (n.x, n.z) } else { (n.z, n.x) };
                    hops.entry((k, along_x, line, n.area, m.area))
                        .or_default()
                        .push((across, n.height));
                }
                break;
            }
        }
    }
    let mut group: Vec<u32> = (0..areas.areas.len() as u32).collect();
    fn root(group: &mut [u32], mut a: u32) -> u32 {
        while group[a as usize] != a {
            group[a as usize] = group[group[a as usize] as usize];
            a = group[a as usize];
        }
        a
    }
    let mut out = Vec::new();
    for ((k, along_x, line, a, b), mut places) in hops {
        let (ra, rb) = (root(&mut group, a), root(&mut group, b));
        if ra == rb {
            continue;
        }
        places.sort_by_key(|p| p.0);
        // the longest stretch without a break; the body stands in the middle of a cell, so one cell is 0.44 m of doorway
        let mut best: &[(u32, f32)] = &[];
        let mut from = 0;
        for i in 0..places.len() {
            if i > 0 && places[i].0 != places[i - 1].0 + 1 {
                from = i;
            }
            if i + 1 - from > best.len() {
                best = &places[from..=i];
            }
        }
        if best.len() < 2 {
            continue;
        }
        let (across, height) = best[best.len() / 2];
        let width = (best.len() as f64 * CELL + 0.44).min(0.9);
        let middle = f64::from(line) + f64::from(k) * 0.5;
        let cell = |v: f64| (v + 0.5) * CELL;
        let o = areas.raster.origin;
        let (center, outward) = if along_x {
            (
                DVec3::new(
                    o.x + cell(middle),
                    f64::from(height),
                    o.y + cell(f64::from(across)),
                ),
                DVec2::X,
            )
        } else {
            (
                DVec3::new(
                    o.x + cell(f64::from(across)),
                    f64::from(height),
                    o.y + cell(middle),
                ),
                DVec2::Y,
            )
        };
        // a passage must not open the wall beside a door to the outside
        if known.iter().any(|d| d.closes() && d.distance(center) < 0.2) {
            continue;
        }
        group[ra as usize] = rb;
        out.push(Opening {
            name: format!("passage {}", out.len() + 1),
            kind: OpeningKind::Interior,
            center,
            outward,
            width,
            height: 1.95,
            leaf: Leaf::Both,
        });
    }
    out
}

/// Whether steps lie in the doorway, as in old coaches. A threshold would cover them.
fn has_steps(o: &Opening, areas: &Areas) -> bool {
    if !o.closes() || matches!(o.kind, OpeningKind::Gangway(_)) {
        return false;
    }
    let (out, along) = (lift(o.outward, 0.0), lift(o.along(), 0.0));
    let steps = (-3..=3)
        .flat_map(|a| (-18..=2).map(move |n| (f64::from(a) / 8.0, f64::from(n) * CELL)))
        .filter(|(a, n)| {
            let p = o.center + along * (a * o.width) + out * *n;
            let Some((x, z)) = areas.raster.cell_of(DVec2::new(p.x, p.z)) else {
                return false;
            };
            let heights = || {
                areas
                    .raster
                    .column(x, z)
                    .floors
                    .iter()
                    .filter(|f| !f.filled)
                    .map(|f| o.center.y - f64::from(f.height))
            };
            heights().any(|down| (0.12..0.45).contains(&down)) && !heights().any(|down| down.abs() < 0.06)
        })
        .count();
    // a step the depth of a foot over most of the width
    steps >= 12
}

/// Takes everything out of the openings, and gives each a threshold from the floor inside to its outer edge.
pub(super) fn cut_open(soup: &mut Soup, openings: &[Opening], areas: &Areas) {
    let mut boxes = Vec::new();
    let mut sills: Vec<[DVec3; 4]> = Vec::new();
    let mut wells: Vec<Well> = Vec::new();
    for o in openings {
        let (out, along) = (lift(o.outward, 0.0), lift(o.along(), 0.0));
        let half = o.width * 0.5;
        // how far in and out the nearest floor is
        let reach = |way: f64| {
            (0..30).find_map(|i| {
                let d = f64::from(i) * CELL;
                let p = o.center + out * (way * d);
                let (x, z) = areas.raster.cell_of(DVec2::new(p.x, p.z))?;
                let near = areas.step_to(x, z, o.center.y as f32)?;
                ((f64::from(areas.nodes[near].height) - o.center.y).abs() < 0.2).then_some(d)
            })
        };
        let inward = reach(-1.0);
        let (deep_in, deep_out) = match o.kind {
            OpeningKind::Interior => (0.4, 0.4),
            OpeningKind::Gangway(_) => (inward.unwrap_or(0.5).max(0.3) + 0.1, 0.6),
            OpeningKind::Side(_) | OpeningKind::Manual => (inward.unwrap_or(0.3).clamp(0.3, 0.7), 0.4),
        };
        let span = [
            o.center - out * deep_in - along * half,
            o.center + out * deep_out + along * half,
        ];
        let mut b = Aabb::of(span);
        b.min.y = o.center.y + 0.03;
        b.max.y = o.center.y + o.height;
        boxes.push(b);
        // the threshold reaches a hand past the leaf, and in to the first floor
        let past = match o.kind {
            OpeningKind::Interior => reach(1.0).unwrap_or(0.4).min(0.6) + 0.1,
            _ => 0.08,
        };
        if has_steps(o, areas) {
            wells.extend(well(o, areas, inward));
            continue;
        }
        let back = inward.unwrap_or(0.4).min(1.4) + 0.1;
        let (a, b) = (o.center - out * back, o.center + out * past);
        sills.push([
            a - along * half,
            b - along * half,
            b + along * half,
            a + along * half,
        ]);
    }
    let mut kept: Vec<Piece> = Vec::with_capacity(soup.pieces.len() + 64);
    for p in &soup.pieces {
        let corners = p.t.corners();
        let bounds = Aabb::of(corners);
        if p.fixed || !boxes.iter().any(|b| b.intersects(&bounds)) {
            kept.push(*p);
            continue;
        }
        let slope = up_normal(&corners).map_or(0.0, |n| n.y);
        let mut left = vec![corners];
        for b in &boxes {
            // a step or a threshold in the way stays: it can be stepped on
            if slope >= FIRM && bounds.max.y < b.min.y + 0.25 {
                continue;
            }
            left = left
                .into_iter()
                .flat_map(|t| cut::outside(&t, b).unwrap_or_else(|| vec![t]))
                .collect();
        }
        kept.extend(left.into_iter().map(|t| Piece {
            t: Triangle::new(t, p.t.surface),
            ..*p
        }));
    }
    soup.pieces = kept;
    let role = if soup.pieces.iter().any(|p| p.role == PartRole::Interior) {
        PartRole::Interior
    } else {
        PartRole::Cab(0)
    };
    for s in sills {
        soup.add_quad(s, Surface::Floor, role);
    }
    for w in wells {
        soup.add_quad(w.bottom, Surface::Floor, role);
        for side in w.sides {
            soup.add_quad(side, Surface::Solid, role);
        }
    }
}

/// What is under the steps in a doorway, so that nobody falls through where the model of them has a hole.
struct Well {
    bottom: [DVec3; 4],
    sides: [[DVec3; 4]; 3],
}

fn well(o: &Opening, areas: &Areas, inward: Option<f64>) -> Option<Well> {
    let (out, along) = (lift(o.outward, 0.0), lift(o.along(), 0.0));
    let deep = inward.map_or(0.7, |d| d.clamp(0.3, 1.4));
    let mut heights: Vec<f64> = (-3..=3)
        .flat_map(|a| (0..=(deep / CELL) as i32).map(move |n| (f64::from(a) / 8.0, f64::from(n) * CELL)))
        .filter_map(|(a, n)| {
            let p = o.center + along * (a * o.width) - out * n;
            areas.raster.cell_of(DVec2::new(p.x, p.z))
        })
        .flat_map(|(x, z)| areas.raster.column(x, z).floors.iter())
        .filter(|f| !f.filled)
        .map(|f| f64::from(f.height))
        .collect();
    heights.sort_by(|a, b| b.total_cmp(a));
    // down from the floor as far as there is a step after a step
    let low = heights
        .into_iter()
        .filter(|h| *h < o.center.y)
        .fold(o.center.y, |low, h| if low - h < 0.5 { h } else { low });
    if low > o.center.y - 0.1 {
        return None;
    }
    let half = o.width * 0.5;
    let at = |n: f64, a: f64, y: f64| {
        let p = o.center + out * n + along * a;
        DVec3::new(p.x, y, p.z)
    };
    let low = low - 0.005;
    let wall = |a: (f64, f64), b: (f64, f64)| {
        let high = o.center.y - 0.02;
        [
            at(a.0, a.1, low),
            at(b.0, b.1, low),
            at(b.0, b.1, high),
            at(a.0, a.1, high),
        ]
    };
    let past = 0.1;
    Some(Well {
        bottom: [
            at(-deep, -half, low),
            at(past, -half, low),
            at(past, half, low),
            at(-deep, half, low),
        ],
        sides: [
            wall((-deep, -half), (-deep, half)),
            wall((-deep, -half), (past, -half)),
            wall((-deep, half), (past, half)),
        ],
    })
}
