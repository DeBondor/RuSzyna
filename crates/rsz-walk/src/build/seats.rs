// SPDX-License-Identifier: MPL-2.0
//! Seats and ladders: those written down, that of the driver, and those the shape of the model gives away.

use super::areas::Areas;
use super::raster::CELL;
use super::{BuildReport, Soup, VehicleHints};
use crate::config::WalkConfig;
use crate::geom::{Aabb, direction, flat, lift, yaw_of};
use crate::vehicle::{Ladder, Opening, OpeningKind, Seat};
use rsz_core::glam::{DVec2, DVec3};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

/// The eyes of a passenger above the cushion.
const EYES_OVER_CUSHION: f64 = 0.75;
/// Seats for more people than this in one vehicle are a mistake.
const MOST: usize = 400;
/// The width of a seat, m.
const SEAT: f64 = 0.5;

/// In cells.
const LARGEST_BENCH: usize = 4000;

/// `+x`, `-x`, `+z`, `-z`
const WAYS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

pub(super) fn seats(
    soup: &Soup,
    areas: &Areas,
    hints: &VehicleHints,
    config: &WalkConfig,
    report: &mut BuildReport,
) -> Vec<Seat> {
    let mut out: Vec<Seat> = Vec::new();
    let exit_near = |p: DVec3, ahead: DVec2| {
        let in_front = p + lift(ahead, 0.0) * 0.5;
        areas
            .nearest(in_front, 1.2, |n| (f64::from(n.height) - p.y).abs() < 0.5)
            .map_or(p, |n| areas.place(n))
    };
    for (i, (s, boxes)) in config.seats.iter().zip(&soup.seat_boxes).enumerate() {
        let name = s.name.clone().unwrap_or_else(|| format!("seat {}", i + 1));
        let yaw = s.facing.to_radians();
        let ahead = direction(yaw);
        let mut add = |position: DVec3, cushion: f64| {
            out.push(Seat {
                name: name.clone(),
                position,
                yaw,
                eye: s.eye.unwrap_or(cushion + EYES_OVER_CUSHION),
                cushion,
                exit: exit_near(position, ahead),
                driver: s.driver,
            });
        };
        match s.position {
            Some(p) => add(p, s.cushion.unwrap_or(0.45)),
            None if boxes.is_empty() => {
                report
                    .notes
                    .push(format!("seat `{name}`: no submodel has any of its names"));
            }
            None => {
                for b in boxes {
                    let c = b.center();
                    let floor = areas
                        .nearest(DVec3::new(c.x, b.min.y, c.z), 1.0, |_| true)
                        .map_or(b.min.y, |n| areas.place(n).y);
                    add(DVec3::new(c.x, floor, c.z), s.cushion.unwrap_or(0.45));
                }
            }
        }
    }
    for d in &hints.drivers {
        let written = config.seats.iter().any(|s| s.driver == Some(d.cab));
        let sensible = d.eyes.is_finite() && soup.hull.inflate(DVec3::splat(1.0)).contains(d.eyes);
        if written || !sensible {
            continue;
        }
        // the eyes of a sitting driver are 1.1 to 1.6 m above the floor in the vehicles of the game
        let floor = areas
            .nearest(d.eyes - DVec3::Y * 1.4, 1.2, |n| {
                n.inside && (0.7..2.2).contains(&(d.eyes.y - f64::from(n.height)))
            })
            .map(|n| areas.place(n));
        let y = floor.map_or(d.eyes.y - 1.4, |f| f.y);
        let position = DVec3::new(d.eyes.x, y, d.eyes.z);
        // the second cab looks to the rear
        let yaw = if d.cab == 2 { PI } else { 0.0 };
        out.push(Seat {
            name: format!("driver {}", d.cab),
            position,
            yaw,
            eye: d.eyes.y - y,
            cushion: (d.eyes.y - y - EYES_OVER_CUSHION).clamp(0.35, 0.9),
            exit: floor.unwrap_or(position),
            driver: Some(d.cab),
        });
    }
    if config.guesses().seats {
        let beside: Vec<Seat> = (out.iter())
            .filter(|seat| seat.driver.is_some())
            .filter_map(|driver| beside_driver(areas, driver))
            .filter(|s| out.iter().all(|o| flat(o.position - s.position).length() > 0.45))
            .collect();
        out.extend(beside);
        let free: Vec<Seat> = guessed(areas)
            .into_iter()
            .filter(|s| out.iter().all(|o| flat(o.position - s.position).length() > 0.45))
            .collect();
        out.extend(free);
    }
    out.truncate(MOST);
    out
}

/// The seat of the assistant: on the other side of the cab, about as far to the front as that of the driver. Its cushion ends in arms and
/// its knees are under a desk, so the rules for the benches of passengers don't find it.
fn beside_driver(areas: &Areas, driver: &Seat) -> Option<Seat> {
    let r = &areas.raster;
    // one in the middle of the cab has nobody beside them
    if driver.position.x.abs() < 0.25 {
        return None;
    }
    let ahead = if driver.yaw.cos() > 0.0 { 1.0 } else { -1.0 };
    let floor = driver.position.y;
    let wanted = DVec2::new(-driver.position.x, driver.position.z);
    // a cushion of 0.3 m across with nothing over it but whoever sits there, and something behind it to lean on
    let half = (0.15 / CELL).round() as i32;
    let cushion_at = |x: usize, z: usize| -> Option<f64> {
        let mut heights = Vec::new();
        for dz in -half..=half {
            for dx in -half..=half {
                let (x, z) = r.beside(x, z, dx, dz)?;
                let column = r.column(x, z);
                let height = column.floors.iter().map(|f| f64::from(f.height)).find(|height| {
                    (0.36..=0.72).contains(&(height - floor)) && !column.blocked(height + 0.12, height + 0.7)
                });
                heights.extend(height);
            }
        }
        let cells = ((2 * half + 1) * (2 * half + 1)) as usize;
        if heights.len() * 10 < cells * 8 {
            return None;
        }
        heights.sort_by(f64::total_cmp);
        let height = heights[heights.len() / 2];
        // a cushion is hollow or arched, a stack of things isn't one
        let level = heights
            .iter()
            .filter(|other| (*other - height).abs() < 0.09)
            .count();
        let leans = (-half..=half)
            .filter(|dx| {
                (3..=9).any(|k| {
                    r.beside(x, z, *dx, -(ahead as i32) * k)
                        .is_some_and(|(x, z)| r.column(x, z).blocked(height + 0.25, height + 0.5))
                })
            })
            .count();
        (level * 10 >= heights.len() * 8 && leans as i32 * 10 >= (2 * half + 1) * 7).then_some(height)
    };
    let reach = [(0.3 / CELL).round() as i32, (0.6 / CELL).round() as i32];
    let (x, z) = r.cell_of(wanted)?;
    let mut best: Vec<(f64, DVec2, f64)> = Vec::new();
    for dz in -reach[1]..=reach[1] {
        for dx in -reach[0]..=reach[0] {
            if let Some((x, z)) = r.beside(x, z, dx, dz)
                && let Some(height) = cushion_at(x, z)
            {
                let place = r.middle(x, z);
                best.push(((place - wanted).length(), place, height));
            }
        }
    }
    // the middle of the places which do, around the one nearest to that opposite the driver
    let nearest = *best.iter().min_by(|a, b| a.0.total_cmp(&b.0))?;
    let same: Vec<_> = (best.iter())
        .filter(|other| (other.1 - nearest.1).length() < 0.3 && (other.2 - nearest.2).abs() < 0.1)
        .collect();
    let middle = same.iter().map(|other| other.1).sum::<DVec2>() / same.len() as f64;
    let cushion = nearest.2 - floor;
    let position = lift(middle, floor);
    let exit = areas
        .nearest(position, 1.0, |n| {
            n.inside && (f64::from(n.height) - floor).abs() < 0.3
        })
        .map(|n| areas.place(n))?;
    Some(Seat {
        name: format!("beside {}", driver.name),
        position,
        yaw: driver.yaw,
        eye: cushion + EYES_OVER_CUSHION,
        cushion,
        exit,
        driver: None,
    })
}

/// A cell of a cushion: its height, and that of the floor beside it.
type Cushion = (f32, f32);

/// Level places 0.35 to 0.6 m above the floor of a room, with a back behind and room for the legs in front.
fn guessed(areas: &Areas) -> Vec<Seat> {
    let r = &areas.raster;
    let mut cushions: BTreeMap<(usize, usize), Cushion> = BTreeMap::new();
    for (i, n) in areas.nodes.iter().enumerate().filter(|(_, n)| n.inside) {
        if areas.neighbours(i).count() == 4 {
            continue;
        }
        for (dx, dz) in WAYS {
            // the body ends 0.2 m before the cushion begins, and a seat is 0.5 m deep
            for k in 2..=17 {
                let Some((x, z)) = r.beside(n.x as usize, n.z as usize, dx * k, dz * k) else {
                    break;
                };
                let c = r.column(x, z);
                let h = f64::from(n.height);
                let cushion = c.floors.iter().find(|f| {
                    let up = f64::from(f.height) - h;
                    !f.filled
                        && (0.36..=0.6).contains(&up)
                        && !c.blocked(f64::from(f.height) + 0.1, f64::from(f.height) + 0.7)
                });
                if let Some(f) = cushion {
                    cushions.entry((x, z)).or_insert((f.height, n.height));
                } else if k > 7 {
                    break;
                }
            }
        }
    }
    let mut out = Vec::new();
    let mut seen: BTreeSet<(usize, usize)> = BTreeSet::new();
    for (start, first) in &cushions {
        if !seen.insert(*start) {
            continue;
        }
        let mut patch = vec![(*start, *first)];
        let mut open = vec![(*start, *first)];
        while let Some(((x, z), c)) = open.pop() {
            for (dx, dz) in WAYS {
                let Some(next) = r.beside(x, z, dx, dz) else {
                    continue;
                };
                // the part by the wall, where no knees can be, belongs to the bench too
                let more = r
                    .column(next.0, next.1)
                    .floors
                    .iter()
                    .find(|f| (f.height - c.0).abs() < 0.05 && !f.filled);
                if let Some(f) = more
                    && patch.len() < LARGEST_BENCH
                    && seen.insert(next)
                {
                    patch.push((next, (f.height, c.1)));
                    open.push((next, (f.height, c.1)));
                }
            }
        }
        seats_of(areas, &patch, &mut out);
        if out.len() > MOST {
            break;
        }
    }
    out
}

fn seats_of(areas: &Areas, patch: &[((usize, usize), Cushion)], out: &mut Vec<Seat>) {
    let r = &areas.raster;
    let (mut x0, mut x1, mut z0, mut z1) = (usize::MAX, 0, usize::MAX, 0);
    for ((x, z), _) in patch {
        (x0, x1, z0, z1) = (x0.min(*x), x1.max(*x), z0.min(*z), z1.max(*z));
    }
    let size = [x1 - x0 + 1, z1 - z0 + 1];
    let metres = |cells: usize| cells as f64 * CELL;
    if size.iter().any(|s| !(0.3..=8.0).contains(&metres(*s)))
        || (patch.len() as f64) < 0.6 * (size[0] * size[1]) as f64
    {
        return;
    }
    let cushion = patch.iter().map(|p| f64::from(p.1.0)).sum::<f64>() / patch.len() as f64;
    let floor = f64::from(patch[0].1.1);
    // how much of a side has something behind it at the height of a back
    let back = |way: (i32, i32)| {
        let cells: Vec<(usize, usize)> = if way.0 != 0 {
            (z0..=z1).map(|z| (if way.0 > 0 { x1 } else { x0 }, z)).collect()
        } else {
            (x0..=x1).map(|x| (x, if way.1 > 0 { z1 } else { z0 })).collect()
        };
        let held = cells
            .iter()
            .filter(|(x, z)| {
                (-2..=5).any(|k| {
                    r.beside(*x, *z, way.0 * k, way.1 * k)
                        .is_some_and(|(x, z)| r.column(x, z).blocked(cushion + 0.25, cushion + 0.5))
                })
            })
            .count();
        held as f64 / cells.len() as f64
    };
    let free = |way: (i32, i32)| {
        let edge = DVec2::new(
            if way.0 != 0 {
                r.middle(if way.0 > 0 { x1 } else { x0 }, z0).x
            } else {
                0.5 * (r.middle(x0, z0).x + r.middle(x1, z0).x)
            },
            if way.1 != 0 {
                r.middle(x0, if way.1 > 0 { z1 } else { z0 }).y
            } else {
                0.5 * (r.middle(x0, z0).y + r.middle(x0, z1).y)
            },
        );
        let p = lift(
            edge + DVec2::new(f64::from(way.0), f64::from(way.1)) * 0.35,
            floor,
        );
        areas
            .nearest(p, 0.3, |n| n.inside && (f64::from(n.height) - floor).abs() < 0.2)
            .is_some()
    };
    let best = WAYS
        .into_iter()
        .filter(|w| {
            let depth = metres(if w.0 != 0 { size[0] } else { size[1] });
            depth <= 0.85 && back((-w.0, -w.1)) > 0.6 && back(*w) < 0.4 && free(*w)
        })
        .max_by(|a, b| back((-a.0, -a.1)).total_cmp(&back((-b.0, -b.1))));
    let Some(way) = best else {
        return;
    };
    let ahead = DVec2::new(f64::from(way.0), f64::from(way.1));
    let (low, high) = (r.middle(x0, z0), r.middle(x1, z1));
    let middle = (low + high) * 0.5;
    let wide = metres(if way.0 != 0 { size[1] } else { size[0] });
    let count = (wide / SEAT + 0.3).floor().max(1.0) as usize;
    let along = ahead.perp();
    for i in 0..count {
        let off = (i as f64 + 0.5) / count as f64 - 0.5;
        let position = lift(middle + along * (off * wide), floor);
        let in_front = position + lift(ahead, 0.0) * 0.6;
        let exit = areas
            .nearest(in_front, 0.8, |n| {
                n.inside && (f64::from(n.height) - floor).abs() < 0.3
            })
            .map_or(position, |n| areas.place(n));
        out.push(Seat {
            name: format!("seat {}", out.len() + 1),
            position,
            yaw: yaw_of(ahead),
            eye: cushion - floor + EYES_OVER_CUSHION,
            cushion: cushion - floor,
            exit,
            driver: None,
        });
    }
}

/// Ladders which are written down, and one at every door too high to step into from the ground.
pub(super) fn ladders(areas: &Areas, openings: &[Opening], config: &WalkConfig, hull: &Aabb) -> Vec<Ladder> {
    let mut out: Vec<Ladder> = config
        .ladders
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let facing = flat(l.top - l.bottom).try_normalize().unwrap_or(DVec2::NEG_X);
            Ladder {
                name: l.name.clone().unwrap_or_else(|| format!("ladder {}", i + 1)),
                bottom: l.bottom,
                top: l.top,
                facing,
                opening: l
                    .door
                    .as_ref()
                    .and_then(|d| openings.iter().position(|o| &o.name == d))
                    .and_then(|i| u16::try_from(i).ok()),
            }
        })
        .collect();
    if !config.guesses().ladders {
        return out;
    }
    for (i, o) in openings.iter().enumerate() {
        if !matches!(o.kind, OpeningKind::Side(_) | OpeningKind::Manual) || o.outward.x == 0.0 {
            continue;
        }
        let written = out.iter().any(|l| (l.bottom.z - o.center.z).abs() < o.width);
        // the lowest step which leads to this door
        let lowest = areas
            .nodes
            .iter()
            .enumerate()
            .map(|(i, _)| areas.place(i))
            .filter(|p| {
                let to = flat(*p - o.center);
                to.dot(o.along()).abs() < o.width && (-0.8..0.8).contains(&to.dot(o.outward))
            })
            .map(|p| p.y)
            .fold(o.center.y, f64::min);
        if written || lowest < 0.4 || o.center.y < 0.4 {
            continue;
        }
        let out_way = lift(o.outward, 0.0);
        let inside = o.center - out_way * 0.5;
        let top = areas
            .nearest(inside, 0.7, |n| (f64::from(n.height) - o.center.y).abs() < 0.3)
            .map(|n| areas.place(n));
        let Some(top) = top else {
            continue;
        };
        // beside the wall, whatever sticks out of it
        let side = if o.outward.x > 0.0 { hull.max.x } else { hull.min.x };
        out.push(Ladder {
            name: format!("steps of {}", o.name),
            bottom: DVec3::new(side + o.outward.x * 0.25, 0.1, o.center.z),
            top,
            facing: -o.outward,
            opening: u16::try_from(i).ok(),
        });
    }
    out
}
