// SPDX-License-Identifier: MPL-2.0
//! What each submodel is: a floor, a wall, a door leaf, or nothing one could touch.

use super::{BuildReport, MOST_TRIANGLES, PartRole, Piece, RawPart, Soup, VehicleHints, Wing};
use crate::config::{WalkConfig, any_matches, name_matches};
use crate::geom::Aabb;
use crate::mesh::{Surface, Triangle};
use rsz_core::glam::DVec3;

/// Submodels which never stand in anybody's way: figures, what turns or swings, lights and shadows.
const NOTHING: &[&str] = &[
    "mechanik*",
    "passenger*",
    "pasazer*",
    "wheel*",
    "kolo0*",
    "pantograph*",
    "pantograf*",
    "patyk*",
    "wiper*",
    "wycieraczk*",
    "shadow*",
    "cien",
    "cien_*",
    "headlamp*",
    "highbeam*",
    "headsignal*",
    "endsignal*",
    "endtab*",
    "smoke*",
    "dym",
    "coupler*",
    "pneumatic*",
    "cctrl*",
    "cpass*",
    "kurek*",
    "swiatlo*",
];

/// Submodels which are door leaves when the `.mmd` names no prefix.
const DOORS: &[&str] = &["door*", "drzwi*"];

/// A submodel smaller than this in every direction is clutter: a switch, a handle, a cup.
const CLUTTER: f64 = 0.12;
/// No vehicle reaches further than this from its middle, m.
const FURTHEST: f32 = 50.0;

pub(super) fn sort(
    parts: &[RawPart],
    hints: &VehicleHints,
    config: &WalkConfig,
    report: &mut BuildReport,
) -> Soup {
    let mut soup = Soup {
        door_boxes: vec![Aabb::EMPTY; config.doors.len()],
        seat_boxes: vec![Vec::new(); config.seats.len()],
        ..Soup::default()
    };
    let prefix = hints
        .door_prefix
        .as_deref()
        .map(str::trim)
        .filter(|p| p.len() >= 2 && !p.contains('*'))
        .map(|p| format!("{p}*"));
    // the interior holds a plain copy of each cab, which the C++ hides while somebody is in the cab itself
    let replaced = |part: &RawPart| {
        part.role == PartRole::Interior
            && part.name.split('/').any(|n| {
                let cab = ["cab0", "cab1", "cab2"]
                    .iter()
                    .position(|c| n.eq_ignore_ascii_case(c));
                cab.is_some_and(|c| parts.iter().any(|p| p.role == PartRole::Cab(c as u8)))
            })
    };
    let mut outside = Aabb::EMPTY;
    let mut everything = Aabb::EMPTY;
    let mut broken = 0_usize;
    for part in parts {
        let triangles = triangles_of(part, &mut broken);
        report.triangles_in += triangles.len();
        if triangles.is_empty() || soup.pieces.len() + triangles.len() > MOST_TRIANGLES {
            if !triangles.is_empty() {
                report
                    .notes
                    .push(format!("`{}` is too much and left out", part.name));
            }
            continue;
        }
        let bounds = Aabb::of(triangles.iter().flatten().copied());

        // what the file says of the name comes before everything else
        let mut leaf = false;
        for (entry, b) in config.doors.iter().zip(&mut soup.door_boxes) {
            if any_matches(&entry.submodels, part.name) {
                *b = b.union(bounds);
                leaf = true;
            }
        }
        if leaf {
            continue;
        }
        for (entry, boxes) in config.seats.iter().zip(&mut soup.seat_boxes) {
            if any_matches(&entry.submodels, part.name) {
                boxes.push(bounds);
            }
        }
        let surface = if any_matches(&config.surfaces.ignore, part.name) {
            continue;
        } else if any_matches(&config.surfaces.walls, part.name) {
            Surface::Solid
        } else if any_matches(&config.surfaces.floors, part.name) {
            Surface::Floor
        } else {
            if any_matches(NOTHING, part.name) || replaced(part) {
                continue;
            }
            let named_door = match &prefix {
                Some(p) => name_matches(p, part.name),
                None => any_matches(DOORS, part.name),
            };
            if named_door && looks_like_a_leaf(&bounds) {
                soup.wings.push(Wing {
                    name: part.name.to_owned(),
                    bounds,
                });
                continue;
            }
            if bounds.size().max_element() < CLUTTER {
                continue;
            }
            Surface::Floor
        };
        everything = everything.union(bounds);
        if part.role == PartRole::Exterior {
            outside = outside.union(bounds);
        }
        soup.pieces.extend(triangles.iter().map(|t| Piece {
            t: Triangle::new(*t, surface),
            role: part.role,
            fixed: false,
        }));
    }
    if broken > 0 {
        report.notes.push(format!(
            "{broken} triangles have no proper corners and are left out"
        ));
    }
    soup.hull = hull(if outside.is_empty() { everything } else { outside }, hints);
    soup
}

/// Buffers and couplers stick out of the body, so its size comes from the `.fiz` where there is one.
fn hull(model: Aabb, hints: &VehicleHints) -> Aabb {
    let proper = |s: &DVec3| s.is_finite() && s.min_element() > 0.5 && s.max_element() < 100.0;
    match hints.size.filter(proper) {
        Some(size) if !model.is_empty() => Aabb::new(
            DVec3::new(-size.x * 0.5, model.min.y, -size.z * 0.5),
            DVec3::new(size.x * 0.5, model.max.y, size.z * 0.5),
        ),
        _ => model,
    }
}

fn looks_like_a_leaf(b: &Aabb) -> bool {
    let s = b.size();
    s.y >= 1.3 && s.x.max(s.z) <= 2.6 && s.x.min(s.z) <= 0.6
}

fn triangles_of(part: &RawPart, broken: &mut usize) -> Vec<[DVec3; 3]> {
    let corner = |i: usize| {
        part.points
            .get(i)
            .filter(|p| p.iter().all(|v| v.is_finite() && v.abs() <= FURTHEST))
            .map(|p| DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2])))
    };
    let count = if part.indices.is_empty() {
        part.points.len() / 3
    } else {
        part.indices.len() / 3
    };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let at = |k: usize| {
            if part.indices.is_empty() {
                Some(i * 3 + k)
            } else {
                part.indices.get(i * 3 + k).map(|v| *v as usize)
            }
        };
        let t = [0, 1, 2].map(|k| at(k).and_then(corner));
        match t {
            [Some(a), Some(b), Some(c)] => {
                if (b - a).cross(c - a).length_squared() > 1e-14 {
                    out.push([a, b, c]);
                }
            }
            _ => *broken += 1,
        }
    }
    out
}
