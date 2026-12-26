// SPDX-License-Identifier: MPL-2.0
//! How a wiper of some shape moves over a pane: how far, to which side, and where each part of it is on the way.

use std::collections::BTreeMap;

use rsz_core::End;
use rsz_core::glam::{Mat4, Vec2, Vec3};
use rsz_model::SubmodelId;
use rsz_render::windscreen::Pane;

use super::shape::{Relief, Rods, Shape, beside, blade_of, is_like_wiper, pivot_of, rods_of};
use super::{PLACES, Piece, Wiper};
use crate::stage::effects::arms::worth;

/// Wipers turn by no more than this, radians, and by no less.
pub(super) const WIDEST: f32 = 1.9;

pub(super) const NARROWEST: f32 = 0.45;

/// Steps of an angle when it is looked for.
pub(super) const STEP: f32 = 0.05;

/// The blade may be told so much longer than it is, so that the driver sees where he goes, metres.
pub(super) const LENGTHENED: f32 = 0.24;
/// So much more of the glass than the point he looks through, metres.
const AROUND_VIEW: f32 = 0.08;

/// How a wiper moves on a pane.
pub(super) struct Sweep {
    pub(super) pivot: Vec2,
    pub(super) blade: [Vec2; 2],
    pub(super) rods: Option<Rods>,
}

/// A part of a wiper which moves as one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Role {
    /// The blade, or all of a wiper with one arm.
    Blade,
    Rod(usize),
}

impl Sweep {
    /// The blade turned by an angle.
    pub(super) fn blade_at(&self, angle: f32) -> [Vec2; 2] {
        let turned = Vec2::from_angle(angle);
        match self.rods {
            Some(rods) => self.blade.map(|end| end + turned.rotate(rods.arm) - rods.arm),
            None => self.blade.map(|end| self.pivot + turned.rotate(end - self.pivot)),
        }
    }

    /// Of what a triangle is a part.
    pub(super) fn role(&self, corners: &[Vec3; 3]) -> Role {
        let Some(rods) = self.rods else {
            return Role::Blade;
        };
        let middle = corners.iter().map(|corner| corner.truncate()).sum::<Vec2>() / 3.0;
        let along = |rod: usize| (middle - rods.pivots[rod]).dot(rods.arm) / rods.arm.length_squared();
        if along(0).min(along(1)) > 0.96 || beside(middle, self.blade) < 0.02 {
            return Role::Blade;
        }
        let away = |rod: usize| (middle - rods.pivots[rod]).perp_dot(rods.arm).abs();
        Role::Rod(usize::from(away(1) < away(0)))
    }

    /// The movement of a part, in the frame of the pane, turned by an angle. `out` tells how far out the glass is.
    pub(super) fn movement(&self, role: Role, angle: f32, out: &impl Fn(Vec2) -> f32) -> Mat4 {
        let turned = Vec2::from_angle(angle);
        let about = |pivot: Vec2| (turned, pivot - turned.rotate(pivot));
        let (turned, shift) = match (role, self.rods) {
            (Role::Blade, None) => about(self.pivot),
            (Role::Blade, Some(rods)) => (Vec2::X, turned.rotate(rods.arm) - rods.arm),
            (Role::Rod(rod), Some(rods)) => about(rods.pivots[rod]),
            (Role::Rod(_), None) => (Vec2::X, Vec2::ZERO),
        };
        let place = |own: Vec2| turned.rotate(own) + shift;
        // along the line which has to keep to the glass: how much farther out that is than where the line comes from
        let line = match (role, self.rods) {
            (Role::Rod(rod), Some(rods)) => [rods.pivots[rod], rods.pivots[rod] + rods.arm],
            _ => self.blade,
        };
        // the pivot stays where it is, the blade doesn't have to
        let held = match (role, self.rods) {
            (Role::Blade, None) => Some(self.pivot),
            (Role::Rod(rod), Some(rods)) => Some(rods.pivots[rod]),
            _ => None,
        };
        let samples: [(Vec2, f32); 7] = std::array::from_fn(|step| {
            let own = line[0].lerp(line[1], step as f32 / 6.0);
            // of a rod only its end lies near the glass
            let own = if held.is_some() && self.rods.is_some() {
                line[1]
            } else {
                own
            };
            (own, out(place(own)) - out(own))
        });
        let centre = held.unwrap_or((line[0] + line[1]) * 0.5);
        let base = match held {
            Some(_) => 0.0,
            None => samples.iter().map(|(_, change)| change).sum::<f32>() / 7.0,
        };
        // the slope which fits these the best; a little stiff, for all of them may lie on a line
        let (mut xx, mut xy, mut yy, mut x, mut y) = (1e-3_f32, 0.0_f32, 1e-3_f32, 0.0_f32, 0.0_f32);
        for (own, change) in samples {
            let (from, change) = (own - centre, change - base);
            xx += from.x * from.x;
            xy += from.x * from.y;
            yy += from.y * from.y;
            x += from.x * change;
            y += from.y * change;
        }
        let whole = xx * yy - xy * xy;
        let lean = Vec2::new(x * yy - y * xy, y * xx - x * xy) / whole;
        Mat4::from_cols(
            turned.extend(lean.x).extend(0.0),
            turned.perp().extend(lean.y).extend(0.0),
            Vec3::Z.extend(0.0),
            shift.extend(base - lean.dot(centre)).extend(1.0),
        )
    }
}

/// Works out how a wiper of some shape on a pane moves.
pub(super) fn wiper_of(
    shape: &Shape,
    pane: &Pane,
    relief: &Relief,
    view: Option<Vec2>,
    end: End,
) -> Option<Wiper> {
    let strip = blade_of(&shape.grains, relief)?;
    let (pivot, blade) = pivot_of(&shape.grains, &strip, relief, shape.is_named)?;
    let mut sweep = Sweep {
        pivot,
        blade,
        rods: rods_of(shape, pivot, &strip),
    };
    let way = (blade[1] - blade[0]).normalize_or_zero();
    let is_upright = way.abs().min_element() < 0.05;
    if let Some(rods) = sweep.rods {
        sweep.pivot = (rods.pivots[0] + rods.pivots[1]) * 0.5;
    } else if !shape.is_named && is_upright && (pivot - blade[0]).perp_dot(way).abs() < 0.06 {
        // a post or a rail beside the glass
        return None;
    }
    if !shape.is_named && !is_like_wiper(&shape.grains, sweep.pivot, strip.ends) {
        return None;
    }
    let turn = turn_of(&sweep, relief, view)?;
    let angle = |place: usize| turn * place as f32 / PLACES as f32;
    let out = |place: Vec2| relief.around(place, 0.15).unwrap_or(0.0);
    let to_model = Mat4::from_cols(
        pane.right.extend(0.0),
        pane.up.extend(0.0),
        pane.out.extend(0.0),
        pane.centre.extend(1.0),
    );
    let from_model = to_model.inverse();
    let mut numbers: BTreeMap<(usize, usize, Role), (SubmodelId, Vec<u32>)> = BTreeMap::new();
    for ((model, submodel, number), corners) in &shape.triangles {
        let key = (*model, submodel.index(), sweep.role(corners));
        let own = numbers.entry(key).or_insert_with(|| (*submodel, Vec::new()));
        own.1.push(*number);
    }
    let pieces = numbers
        .into_iter()
        .map(|((model, _, role), (submodel, mut triangles))| {
            triangles.sort_unstable();
            let way =
                (0..=PLACES).map(|place| to_model * sweep.movement(role, angle(place), &out) * from_model);
            Piece {
                model,
                submodel,
                triangles,
                way: way.collect(),
            }
        });
    let pieces = pieces.collect();
    let longer = lengthened(&sweep, turn, view);
    let line = |place: usize| {
        let ends = longer.blade_at(angle(place));
        ends.map(|end| to_model.transform_point3(end.extend(out(end))))
    };
    Some(Wiper {
        end,
        pieces,
        pivot: to_model.transform_point3(sweep.pivot.extend(out(sweep.pivot))),
        turn,
        has_rods: sweep.rods.is_some(),
        lines: (0..=PLACES).map(line).collect(),
    })
}

/// The same with a blade which reaches what the driver looks through, if it nearly does.
pub(super) fn lengthened(sweep: &Sweep, turn: f32, view: Option<Vec2>) -> Sweep {
    let same = |blade| Sweep {
        pivot: sweep.pivot,
        blade,
        rods: sweep.rods,
    };
    let [from, to] = sweep.blade;
    let Some((view, way)) = view.zip((to - from).try_normalize()) else {
        return same(sweep.blade);
    };
    let reaches = |blade: [Vec2; 2]| {
        let sweep = same(blade);
        let steps = (turn.abs() / 0.02).ceil() as i32;
        (0..=steps).any(|step| beside(view, sweep.blade_at(turn * step as f32 / steps as f32)) < 0.015)
    };
    // he looks through some of the glass and not a point of it
    let steps = (LENGTHENED / 0.02) as i32;
    (0..=steps)
        .find_map(|step| {
            let more = step as f32 * 0.02;
            let (short, less) = (way * 0.04, way * (more - AROUND_VIEW));
            let one = reaches([from + short, to + less]).then(|| [from, to + way * more]);
            one.or_else(|| reaches([from - less, to - short]).then(|| [from - way * more, to]))
        })
        .map_or_else(|| same(sweep.blade), same)
}

/// How far a wiper turns, and to which side: over the glass, and best over what the driver looks through.
pub(super) fn turn_of(sweep: &Sweep, relief: &Relief, view: Option<Vec2>) -> Option<f32> {
    let on_glass = |angle: f32| {
        let [from, to] = sweep.blade_at(angle);
        let on = (0..9).filter(|step| relief.around(from.lerp(to, *step as f32 / 8.0), 0.03).is_some());
        on.count()
    };
    let least = on_glass(0.0).clamp(7, 8);
    let fits = |angle: f32| on_glass(angle) >= least;
    let places: Vec<(Vec2, f32)> = relief
        .places()
        .map(|place| {
            let counts = view.map_or(0.0, |view| worth(place, view) * 6.0);
            (place, 1.0 + counts)
        })
        .collect();
    let mut best: Option<(f32, f32)> = None;
    for side in [-1.0_f32, 1.0] {
        let mut angle = 0.0;
        // it may lie on the frame when it is parked
        let mut last = None;
        while angle < WIDEST {
            angle += STEP;
            if fits(angle * side) {
                last = Some(angle);
            } else if last.is_some() || angle > 0.4 {
                break;
            }
        }
        let Some(last) = last.filter(|last| *last >= NARROWEST) else {
            continue;
        };
        let steps = (last / STEP).round() as i32;
        let blades: Vec<[Vec2; 2]> = (0..=steps)
            .map(|step| sweep.blade_at(side * step as f32 * STEP))
            .collect();
        let wiped = places
            .iter()
            .filter(|(place, _)| blades.iter().any(|blade| beside(*place, *blade) < 0.03))
            .map(|(_, counts)| counts)
            .sum();
        if best.is_none_or(|(most, _)| wiped > most) {
            best = Some((wiped, last * side));
        }
    }
    best.map(|(_, turn)| turn)
}
