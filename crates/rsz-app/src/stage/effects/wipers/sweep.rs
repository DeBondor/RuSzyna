// SPDX-License-Identifier: MPL-2.0
//! How a wiper of some shape moves over a pane: how far, to which side, and where each part of it is on the way.

use std::collections::BTreeMap;

use rsz_core::End;
use rsz_core::glam::{Mat4, Vec2, Vec3};
use rsz_model::SubmodelId;
use rsz_render::windscreen::Pane;

use super::clearance::{Grain, Standing, grains_of, lifts};
use super::rods::{Rods, rods_within, roles_of, to_seams, twins_of};
use super::shape::{Relief, Shape, Triangle, beside, blade_of, is_like_wiper, pivot_of};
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

/// The glass may bulge so far out of the plane it is taken for, metres.
const HIGHEST: f32 = 0.08;

/// A blade which has to be lifted faster than this has come to the frame, or to something before the glass, and that ends its way, metres a radian.
const STEEPEST: f32 = 0.09;

/// But the edges of the surfaces are only known so well, and where there is no other way it goes over a frame as high as this, metres.
const ROUGH: [f32; 2] = [0.008, 0.022];

/// A wiper which turns by less than this is given another way to go, if there is one, radians.
const WIDE: f32 = 0.8;

/// How a wiper moves on a pane.
pub(super) struct Sweep {
    pub(super) pivot: Vec2,
    pub(super) blade: [Vec2; 2],
    pub(super) rods: Option<Rods>,
    /// Of what each body of the shape is a part, where that is the same for all of it.
    bodies: Vec<Option<Role>>,
}

/// A part of a wiper which moves as one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Role {
    /// The blade, or all of a wiper with one arm.
    Blade,
    Rod(usize),
    /// What drives it, which doesn't move.
    Still,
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
    pub(super) fn role(&self, triangle: &Triangle) -> Role {
        if let Some(role) = self.bodies.get(triangle.body).copied().flatten() {
            return role;
        }
        let Some(rods) = self.rods else {
            return Role::Blade;
        };
        let middle = triangle
            .corners
            .iter()
            .map(|corner| corner.truncate())
            .sum::<Vec2>()
            / 3.0;
        let along = |rod: usize| (middle - rods.pivots[rod]).dot(rods.arm) / rods.arm.length_squared();
        if along(0).min(along(1)) > 0.96 || beside(middle, self.blade) < 0.02 {
            return Role::Blade;
        }
        let away = |rod: usize| (middle - rods.pivots[rod]).perp_dot(rods.arm).abs();
        Role::Rod(usize::from(away(1) < away(0)))
    }

    /// Its parts.
    pub(super) fn roles(&self) -> impl Iterator<Item = Role> {
        let rods = self.rods.map(|_| [Role::Rod(0), Role::Rod(1)]);
        std::iter::once(Role::Blade).chain(rods.into_iter().flatten())
    }

    /// Where it is fastened to the vehicle.
    pub(super) fn pivots(&self) -> impl Iterator<Item = Vec2> {
        let pivots = self.rods.map_or([self.pivot; 2], |rods| rods.pivots);
        pivots.into_iter()
    }

    /// How a part takes part in the lift of the blade: how much at which place, and how much more a metre from there.
    fn lifted(&self, role: Role) -> (f32, Vec2, Vec2) {
        let slope = |from: Vec2, to: Vec2| (to - from) / (to - from).length_squared().max(1e-4);
        match (role, self.rods) {
            (Role::Blade, None) => {
                let middle = (self.blade[0] + self.blade[1]) * 0.5;
                (0.0, self.pivot, slope(self.pivot, middle))
            }
            (Role::Rod(rod), Some(rods)) => (0.0, rods.pivots[rod], slope(Vec2::ZERO, rods.arm)),
            _ => (1.0, Vec2::ZERO, Vec2::ZERO),
        }
    }

    /// The part of a lift of the blade a place takes part in.
    pub(super) fn share(&self, role: Role, place: Vec2) -> f32 {
        let (base, from, slope) = self.lifted(role);
        base + slope.dot(place - from)
    }

    /// The movement of a part, in the frame of the pane, turned by an angle and lifted at the blade. `out` tells how far out the glass is.
    pub(super) fn movement(&self, role: Role, angle: f32, lift: f32, out: &impl Fn(Vec2) -> f32) -> Mat4 {
        let turned = Vec2::from_angle(angle);
        let about = |pivot: Vec2| (turned, pivot - turned.rotate(pivot));
        let (turned, shift) = match (role, self.rods) {
            (Role::Blade, None) => about(self.pivot),
            (Role::Blade, Some(rods)) => (Vec2::X, turned.rotate(rods.arm) - rods.arm),
            (Role::Rod(rod), Some(rods)) => about(rods.pivots[rod]),
            (Role::Rod(_), None) | (Role::Still, _) => (Vec2::X, Vec2::ZERO),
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
        let (more, from, slope) = self.lifted(role);
        let base = base - lean.dot(centre) + (more - slope.dot(from)) * lift;
        let lean = lean + slope * lift;
        Mat4::from_cols(
            turned.extend(lean.x).extend(0.0),
            turned.perp().extend(lean.y).extend(0.0),
            Vec3::Z.extend(0.0),
            shift.extend(base).extend(1.0),
        )
    }
}

/// Works out how a wiper of some shape on a pane moves. Nothing if it is none.
pub(super) fn sweep_of(shape: &Shape, relief: &Relief, standing: &Standing) -> Option<Sweep> {
    if let Some((rods, blade)) = twins_of(shape, relief, standing) {
        let pivot = (rods.pivots[0] + rods.pivots[1]) * 0.5;
        let bodies = roles_of(shape, pivot, blade, Some(rods), true);
        return Some(Sweep {
            pivot,
            blade,
            rods: Some(rods),
            bodies,
        });
    }
    let strip = blade_of(&shape.grains, relief)?;
    let (mut pivot, mut blade) = pivot_of(&shape.grains, &strip, relief, shape.is_named)?;
    // nothing is fastened to the glass itself, so there it is the wrong end if the other one is at the frame, or if there is the arm
    let tip = blade
        .into_iter()
        .max_by(|a, b| a.distance(pivot).total_cmp(&b.distance(pivot)))?;
    if standing.open_around(pivot) > 0.8 && (standing.open_around(tip) < 0.75 || shape.has_arm_at(tip)) {
        blade = [tip.lerp(pivot, 0.25), pivot];
        pivot = tip;
    }
    let rods = rods_within(shape, pivot, &strip);
    let mut sweep = Sweep {
        pivot,
        blade,
        rods,
        bodies: roles_of(shape, pivot, blade, rods, false),
    };
    sweep.rods = rods.map(|rods| to_seams(shape, rods, |triangle| sweep.role(triangle)));
    let way = (blade[1] - blade[0]).normalize_or_zero();
    let is_upright = way.abs().min_element() < 0.05;
    if let Some(rods) = sweep.rods {
        sweep.pivot = (rods.pivots[0] + rods.pivots[1]) * 0.5;
    } else if !shape.is_named && is_upright && (pivot - blade[0]).perp_dot(way).abs() < 0.06 {
        // a post or a rail beside the glass
        return None;
    }
    (shape.is_named || is_like_wiper(&shape.grains, sweep.pivot, strip.ends)).then_some(sweep)
}

/// How a wiper goes beside another one.
#[derive(Clone, Copy, Debug)]
pub(super) struct Pace {
    /// How much it is ahead of the other one, or behind it, -1 to 1.
    pub(super) ahead: f32,
    /// It stops at this share of the way it could go.
    pub(super) share: f32,
}

impl Pace {
    /// One which needn't look out for another.
    pub(super) const FREE: Self = Self {
        ahead: 0.0,
        share: 1.0,
    };

    /// The share of the way at places evenly along the time.
    fn at(self, place: usize) -> f32 {
        let along = place as f32 / PLACES as f32;
        along + self.ahead * along * (1.0 - along)
    }
}

/// How far it turns without going into anything, and the lift of its blade on the way: the side it wipes the most to, if it can.
fn clear(
    sweep: &Sweep,
    grains: &[Grain],
    turns: &[f32],
    pace: Pace,
    (standing, rough): (&Standing, f32),
    out: &impl Fn(Vec2) -> f32,
) -> Option<(f32, Vec<f32>)> {
    let mut widest: Option<(f32, Vec<f32>)> = None;
    for turn in turns {
        let mut turn = *turn * pace.share;
        for _ in 0..4 {
            let lifts = lifts(sweep, grains, standing, &|place| turn * pace.at(place), out);
            let is_blocked = |place: &usize| {
                let steep = STEEPEST * turn.abs() * (pace.at(*place) - pace.at(place - 1));
                let steep = steep.max(rough);
                lifts[*place] > HIGHEST || lifts[*place] - lifts[place - 1].max(0.0) > steep
            };
            let Some(stop) = (1..=PLACES).find(is_blocked) else {
                if widest
                    .as_ref()
                    .is_none_or(|(widest, _)| turn.abs() > widest.abs() * 1.5)
                {
                    widest = Some((turn, lifts));
                }
                break;
            };
            turn *= pace.at(stop - 1);
            if turn.abs() < NARROWEST {
                break;
            }
        }
    }
    widest
}

/// Makes a wiper of a shape which moves so on a pane.
pub(super) fn wiper_of(
    shape: &Shape,
    sweep: &Sweep,
    (pane, relief, standing): (&Pane, &Relief, &Standing),
    view: Option<Vec2>,
    (end, pace): (End, Pace),
) -> Option<Wiper> {
    let out = |place: Vec2| relief.around(place, 0.5).unwrap_or(0.0);
    // the glass one sees from the cab isn't always that of the body, on which they lie
    let over = |place: Vec2| standing.glass(place).unwrap_or_else(|| out(place));
    let all = grains_of(shape, sweep, standing);
    let blade: Vec<Grain> = all.iter().copied().filter(|grain| grain.share > 0.6).collect();
    let made = |way: (f32, Vec<f32>)| moved(shape, sweep, (pane, &out, &over), way, view, (end, pace));
    let seen = view.map(|view| pane.centre + pane.right * view.x + pane.up * view.y + pane.out * out(view));
    let mut best: Option<Wiper> = None;
    let ways = ROUGH.into_iter().flat_map(|rough| {
        let ways = [
            (12, &all),
            (10, &all),
            (12, &blade),
            (10, &blade),
            (0, &all),
            (0, &blade),
        ];
        ways.map(|(open, grains)| (open, grains, rough))
    });
    for (open, grains, rough) in ways {
        let turns = turns_of(sweep, relief, Some((standing, open)), view);
        let Some(wiper) = clear(sweep, grains, &turns, pace, (standing, rough), &over).map(&made) else {
            continue;
        };
        if seen.is_some_and(|seen| wiper.wipes(seen)) {
            return Some(wiper);
        }
        let is_better =
            |best: &Wiper| best.turn.abs() < WIDE * pace.share && wiper.turn.abs() > best.turn.abs() * 1.2;
        if best.as_ref().is_none_or(is_better) {
            best = Some(wiper);
        }
    }
    best.or_else(|| {
        // something is in its way at once, so it isn't in its way
        let turn = *turns_of(sweep, relief, None, view).first()? * pace.share;
        Some(made((turn, vec![0.0; PLACES + 1])))
    })
}

/// The same with the way it goes: how far it turns and how its blade is lifted.
fn moved(
    shape: &Shape,
    sweep: &Sweep,
    (pane, out, over): (&Pane, &impl Fn(Vec2) -> f32, &impl Fn(Vec2) -> f32),
    (turn, lifts): (f32, Vec<f32>),
    view: Option<Vec2>,
    (end, pace): (End, Pace),
) -> Wiper {
    let angle = |place: usize| turn * pace.at(place);
    let to_model = Mat4::from_cols(
        pane.right.extend(0.0),
        pane.up.extend(0.0),
        pane.out.extend(0.0),
        pane.centre.extend(1.0),
    );
    let from_model = to_model.inverse();
    let mut numbers: BTreeMap<(usize, usize, Role), (SubmodelId, Vec<u32>)> = BTreeMap::new();
    for triangle in &shape.triangles {
        let ((model, submodel, number), role) = (triangle.own, sweep.role(triangle));
        if role != Role::Still {
            let own = numbers.entry((model, submodel.index(), role));
            own.or_insert_with(|| (submodel, Vec::new())).1.push(number);
        }
    }
    let pieces = numbers
        .into_iter()
        .map(|((model, _, role), (submodel, mut triangles))| {
            triangles.sort_unstable();
            let way = lifts.iter().enumerate();
            let way = way
                .map(|(place, lift)| to_model * sweep.movement(role, angle(place), *lift, over) * from_model);
            Piece {
                model,
                submodel,
                triangles,
                way: way.collect(),
            }
        });
    let pieces = pieces.collect();
    let longer = lengthened(sweep, turn, view);
    let line = |place: usize| {
        let ends = longer.blade_at(angle(place));
        ends.map(|end| to_model.transform_point3(end.extend(out(end))))
    };
    let to_place = |place: Vec2| to_model.transform_point3(place.extend(over(place)));
    let bones = |place: usize| {
        let blade = sweep.blade_at(angle(place));
        let middle = (blade[0] + blade[1]) * 0.5;
        [blade.map(to_place), [sweep.pivot, middle].map(to_place)]
    };
    Wiper {
        end,
        pane: 0,
        bones: (0..=PLACES).map(bones).collect(),
        pieces,
        pivot: to_model.transform_point3(sweep.pivot.extend(out(sweep.pivot))),
        turn,
        has_rods: sweep.rods.is_some(),
        lines: (0..=PLACES).map(line).collect(),
    }
}

/// The same with a blade which reaches what the driver looks through, if it nearly does.
pub(super) fn lengthened(sweep: &Sweep, turn: f32, view: Option<Vec2>) -> Sweep {
    let same = |blade| Sweep {
        pivot: sweep.pivot,
        blade,
        rods: sweep.rods,
        bodies: Vec::new(),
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

/// How far a wiper may turn over the glass to each side, the better one first: that over what the driver looks through.
pub(super) fn turns_of(
    sweep: &Sweep,
    relief: &Relief,
    seen: Option<(&Standing, usize)>,
    view: Option<Vec2>,
) -> Vec<f32> {
    let on_glass = |angle: f32| {
        let [from, to] = sweep.blade_at(angle);
        let on = (0..9).filter(|step| relief.around(from.lerp(to, *step as f32 / 8.0), 0.03).is_some());
        on.count()
    };
    let least = on_glass(0.0).clamp(7, 8);
    // the glass goes on behind the frame
    let is_seen = |angle: f32| {
        let Some((standing, least)) = seen else {
            return true;
        };
        let [from, to] = sweep.blade_at(angle);
        let places = (0..=12).map(|step| from.lerp(to, step as f32 / 12.0));
        places.filter(|place| standing.is_open(*place)).count() >= least
    };
    let fits = |angle: f32| on_glass(angle) >= least && is_seen(angle);
    let places: Vec<(Vec2, f32)> = relief
        .places()
        .map(|place| {
            let counts = view.map_or(0.0, |view| worth(place, view) * 6.0);
            (place, 1.0 + counts)
        })
        .collect();
    let mut found: Vec<(f32, f32)> = Vec::new();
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
        found.push((wiped, last * side));
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.into_iter().map(|(_, turn)| turn).collect()
}
