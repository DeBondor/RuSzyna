// SPDX-License-Identifier: MPL-2.0
//! The two rods which carry a blade, and which part of a wiper goes with what.

use std::collections::{HashMap, HashSet};

use rsz_core::glam::{Vec2, Vec3};

use super::clearance::Standing;
use super::shape::{Body, Relief, SHORTEST, Shape, Strip, Triangle, beside, is_within, joint_of, outside};
use super::sweep::Role;

/// Two rods lie no nearer to each other than this and no farther apart, metres.
const BESIDE: [f32; 2] = [0.018, 0.2];

/// They are as long as each other and point the same way, within so much, metres.
const ALIKE: f32 = 0.02;

/// The most parts which are looked at as rods.
const MOST: usize = 60;

/// A hub is so large around the axle at most, metres.
const HUB: f32 = 0.045;

/// The two rods of a wiper whose blade doesn't turn.
#[derive(Clone, Copy, Debug)]
pub(super) struct Rods {
    /// Where each turns.
    pub(super) pivots: [Vec2; 2],
    /// From there to the blade.
    pub(super) arm: Vec2,
}

/// Looks for them in a wiper whose parts all hang together: between the pivot and the blade, one beside the other with nothing between them.
pub(super) fn rods_within(shape: &Shape, pivot: Vec2, strip: &Strip) -> Option<Rods> {
    let [from, to] = strip.ends;
    let blade = to - from;
    let line = [pivot, joint_of(&shape.grains, pivot, strip.ends).unwrap_or(from)];
    let drives: Vec<bool> = shape
        .bodies
        .iter()
        .map(|body| is_drive(body, [pivot; 2], [strip.ends, line, line]))
        .collect();
    let arms: Vec<[Vec2; 3]> = shape
        .triangles
        .iter()
        .filter(|triangle| !drives.get(triangle.body).is_some_and(|is_drive| *is_drive))
        .map(|triangle| triangle.corners.map(|corner| corner.truncate()))
        .filter(|corners| beside(corners.iter().sum::<Vec2>() / 3.0, strip.ends) > 0.02)
        .collect();
    // the end of the arm at the blade: what of it is the nearest to the blade
    let joint = arms
        .iter()
        .flatten()
        .copied()
        .min_by(|a, b| beside(*a, strip.ends).total_cmp(&beside(*b, strip.ends)))?;
    let joint = from + blade * ((joint - from).dot(blade) / blade.length_squared()).clamp(0.0, 1.0);
    let length = pivot.distance(joint);
    let way = (pivot - joint).try_normalize().filter(|_| length > 0.15)?;
    let side = way.perp();
    // the two places it is cut at, each from the middle of the arm, or nothing where it isn't two rods
    const REACH: i32 = 32;
    const FINE: f32 = 0.004;
    let cut = |along: f32| {
        let at = |step: i32| joint + way * along + side * (step as f32 * FINE);
        let mut spans: Vec<(i32, i32)> = Vec::new();
        for step in -REACH..=REACH {
            if !arms.iter().any(|corners| is_within(*corners, at(step))) {
                continue;
            }
            match spans.last_mut().filter(|(_, last)| step - *last <= 1) {
                Some(span) => span.1 = step,
                None => spans.push((step, step)),
            }
        }
        // a hose for the washing water may go between them
        let (Some(one), Some(other), 2..=3) = (spans.first(), spans.last(), spans.len()) else {
            return None;
        };
        let middle = |(from, to): (i32, i32)| (from + to) as f32 * 0.5 * FINE;
        (other.0 - one.1 >= 2).then(|| [middle(*one), middle(*other)])
    };
    let steps = (length / 0.02) as usize;
    let cuts: Vec<(f32, [f32; 2])> = (0..=steps + 3)
        .map(|step| step as f32 * 0.02)
        .filter_map(|along| Some((along, cut(along)?)))
        .collect();
    let (first, last) = (cuts.first()?, cuts.last()?);
    if (cuts.len() as f32) < steps as f32 * 0.4 || last.0 - first.0 < length * 0.5 {
        return None;
    }
    let place = |cut: &(f32, [f32; 2]), rod: usize| joint + way * cut.0 + side * cut.1[rod];
    // the axles are a little farther than the last places where the rods are apart
    let ends = [0, 1].map(|rod| [place(first, rod), place(last, rod)]);
    let pivots =
        hubs_of(shape, ends).unwrap_or(ends.map(|[near, far]| far + (far - near).normalize_or_zero() * 0.01));
    let arm = ((ends[0][0] - pivots[0]) + (ends[1][0] - pivots[1])) * 0.5;
    Some(Rods { pivots, arm })
}

/// Rods which hang together with the blade end where they meet it.
pub(super) fn to_seams(shape: &Shape, rods: Rods, role: impl Fn(&Triangle) -> Role) -> Rods {
    let key = |corner: Vec3| (corner / 0.0005).round().as_ivec3().to_array();
    let mut of_blade = HashSet::new();
    let mut of_rods = [HashMap::new(), HashMap::new()];
    for triangle in &shape.triangles {
        for corner in triangle.corners {
            match role(triangle) {
                Role::Blade => drop(of_blade.insert(key(corner))),
                Role::Rod(rod) => drop(of_rods[rod].insert(key(corner), corner.truncate())),
                Role::Still => {}
            }
        }
    }
    let seam = |rod: usize| {
        let common: Vec<Vec2> = of_rods[rod]
            .iter()
            .filter(|(key, _)| of_blade.contains(*key))
            .map(|(_, place)| *place)
            .collect();
        let (low, high) = common.iter().fold((Vec2::MAX, Vec2::MIN), |(low, high), own| {
            (low.min(*own), high.max(*own))
        });
        ((high - low).max_element() < 0.1 && !common.is_empty())
            .then(|| (low + high) * 0.5 - rods.pivots[rod])
    };
    match (seam(0), seam(1)) {
        (Some(one), Some(other)) if one.distance(other) < ALIKE => Rods {
            arm: (one + other) * 0.5,
            ..rods
        },
        _ => rods,
    }
}

/// The line between the pins at the two ends of a thin bar, of which one knows the farthest corners. Nothing for something else.
fn axis_of(body: &Body, [from, to]: [Vec2; 2]) -> Option<[Vec2; 2]> {
    let mut line = [from, to];
    let mut width = 0.0;
    // the farthest corners are across it, so its direction is only known when their middles are
    for _ in 0..3 {
        let way = (line[1] - line[0]).try_normalize()?;
        let at_end = |end: Vec2, way: Vec2| {
            let last = body
                .places()
                .map(|place| (place - end).dot(way))
                .fold(0.0, f32::max);
            let near = body
                .places()
                .map(|place| place - end)
                .filter(|own| own.dot(way) > last - 0.025);
            let across = near.map(|own| own.perp_dot(way));
            let (low, high) = across.fold((f32::MAX, f32::MIN), |(low, high), own| {
                (low.min(own), high.max(own))
            });
            (end + way * last - way.perp() * (low + high) * 0.5, high - low)
        };
        let ((one, a), (other, b)) = (at_end(line[0], -way), at_end(line[1], way));
        (line, width) = ([one, other], a.max(b));
    }
    let way = (line[1] - line[0]).normalize_or_zero();
    // each pin is as far from the end as from the sides
    let pins = [line[0] + way * width * 0.5, line[1] - way * width * 0.5];
    // some are bowed a little
    let bow = (line[0].distance(line[1]) * 0.1).max(0.03);
    (width < 0.05 && body.places().all(|place| beside(place, line) < bow)).then_some(pins)
}

/// The middles of the hubs at the far ends of two rods: something small there, on the line of each.
fn hubs_of(shape: &Shape, rods: [[Vec2; 2]; 2]) -> Option<[Vec2; 2]> {
    let hub = |[from, end]: [Vec2; 2]| {
        let middles = shape
            .bodies
            .iter()
            .filter(|body| body.grains.len() > 8)
            .filter_map(|body| {
                let (low, high) = body.extent();
                let middle = (low + high) * 0.5;
                body.places()
                    .all(|place| place.distance(middle) < HUB)
                    .then_some(middle)
            });
        let near = middles.filter(|middle| {
            let own = *middle - end;
            own.length() < 0.08 && own.perp_dot((end - from).normalize_or_zero()).abs() < 0.02
        });
        near.min_by(|a, b| a.distance(end).total_cmp(&b.distance(end)))
    };
    let [one, other] = [hub(rods[0])?, hub(rods[1])?];
    // each has its own
    (one.distance(other) > BESIDE[0]).then_some([one, other])
}

/// Looks for two rods which are parts by themselves, each just like the other, and the blade which lies across their ends. The axles are in the
/// middle of their hubs.
pub(super) fn twins_of(shape: &Shape, relief: &Relief, standing: &Standing) -> Option<(Rods, [Vec2; 2])> {
    let bones = || shape.bodies.iter().filter_map(|body| Some((body, body.bone?)));
    let is_thin =
        |body: &Body, bone: [Vec2; 2], half: f32| body.places().all(|place| beside(place, bone) < half);
    let mut rods: Vec<[Vec2; 2]> = bones()
        .filter_map(|(body, bone)| axis_of(body, bone))
        .take(MOST)
        .collect();
    // one may be made of two pieces, one after the other
    let both_ways = |bones: &[[Vec2; 2]]| {
        bones
            .iter()
            .flat_map(|[a, b]| [[*a, *b], [*b, *a]])
            .collect::<Vec<_>>()
    };
    let pieces = both_ways(&rods);
    for [from, bend] in &pieces {
        for [start, to] in &pieces {
            let is_next = bend.distance(*start) < 0.03 && (*bend - *from).dot(*to - *start) > 0.0;
            if is_next && beside(*bend, [*from, *to]) < 0.03 && from.x < to.x {
                rods.push([*from, *to]);
            }
        }
    }
    let blades: Vec<[Vec2; 2]> = bones()
        .filter(|(body, bone)| is_thin(body, *bone, 0.05) && bone[0].distance(bone[1]) > SHORTEST)
        .map(|(_, bone)| bone)
        .collect();
    let mut found: Option<([[Vec2; 2]; 2], [Vec2; 2], f32)> = None;
    for (number, one) in rods.iter().enumerate() {
        for other in &rods[number + 1..] {
            // which end of the other one is like which of this one
            let way = one[1] - one[0];
            let other = if (other[1] - other[0]).dot(way) < 0.0 {
                [other[1], other[0]]
            } else {
                *other
            };
            let aside = (other[1] - one[1]).perp_dot(way.normalize_or_zero()).abs();
            if way.distance(other[1] - other[0]) > ALIKE || !(BESIDE[0]..BESIDE[1]).contains(&aside) {
                continue;
            }
            for blade in &blades {
                let across = (blade[1] - blade[0])
                    .normalize_or_zero()
                    .perp_dot(way.normalize_or_zero())
                    .abs();
                let away = [0, 1].map(|end| [one[end], other[end]].map(|place| beside(place, *blade)));
                let Some(end) = (0..2).find(|end| away[*end].iter().all(|away| *away < 0.1)) else {
                    continue;
                };
                if across < 0.25 || away[1 - end].iter().any(|away| *away < 0.12) {
                    continue;
                }
                let worth = way.length() + blade[0].distance(blade[1]);
                if found.is_none_or(|(.., best)| worth > best) {
                    found = Some(([*one, other].map(|rod| [rod[end], rod[1 - end]]), *blade, worth));
                }
            }
        }
    }
    let ([one, other], blade, _) = found?;
    let hubs = hubs_of(shape, [one, other]);
    // on the glass itself is no axle
    let is_free = |axle: Vec2| outside(axle, relief) < -0.14 && standing.open_around(axle) > 0.8;
    if !shape.is_named && hubs.is_none() && is_free(one[1]) && is_free(other[1]) {
        return None;
    }
    let pivots = hubs.unwrap_or([one[1], other[1]]);
    let arm = ((one[0] - pivots[0]) + (other[0] - pivots[1])) * 0.5;
    Some((Rods { pivots, arm }, blade))
}

/// With what each body of a wiper goes. Nothing for one of which some triangles go with this and some with that.
pub(super) fn roles_of(
    shape: &Shape,
    pivot: Vec2,
    blade: [Vec2; 2],
    rods: Option<Rods>,
    are_twins: bool,
) -> Vec<Option<Role>> {
    let pivots = rods.map_or([pivot; 2], |rods| rods.pivots);
    let arms = match rods {
        Some(rods) => pivots.map(|pivot| [pivot, pivot + rods.arm]),
        None => {
            let joint = joint_of(&shape.grains, pivot, blade).unwrap_or(blade[0]);
            [[pivot, joint]; 2]
        }
    };
    let role = |body: &Body| {
        let count = body.grains.len().max(1) as f32;
        let middle = body.places().sum::<Vec2>() / count;
        // the hub of one of them, for nothing else is so small and there
        let is_hub = |axle: Vec2| body.places().all(|place| place.distance(axle) < HUB);
        let hub = usize::from(middle.distance(pivots[1]) < middle.distance(pivots[0]));
        if is_hub(pivots[hub]) {
            return Some(if rods.is_some() {
                Role::Rod(hub)
            } else {
                Role::Blade
            });
        }
        if is_drive(body, pivots, [blade, arms[0], arms[1]]) {
            return Some(Role::Still);
        }
        if rods.is_none() {
            return Some(Role::Blade);
        }
        if !are_twins {
            return None;
        }
        let mean = |line: [Vec2; 2]| body.places().map(|place| beside(place, line)).sum::<f32>() / count;
        if beside(middle, blade) < 0.05 && body.places().all(|place| beside(place, blade) < 0.1) {
            return Some(Role::Blade);
        }
        let rod = usize::from(mean(arms[1]) < mean(arms[0]));
        (mean(arms[rod]) < 0.03).then_some(Role::Rod(rod))
    };
    shape.bodies.iter().map(role).collect()
}

/// Whether a body is of what drives a wiper: beside the glass or behind it, and not of the arm or the blade. It stays where it is.
fn is_drive(body: &Body, pivots: [Vec2; 2], lines: [[Vec2; 2]; 3]) -> bool {
    if body
        .grains
        .iter()
        .any(|(_, far)| far.is_some_and(|far| far > -0.05))
    {
        return false;
    }
    let count = body.grains.len().max(1) as f32;
    let away = |place: Vec2| {
        lines
            .iter()
            .map(|line| beside(place, *line))
            .fold(f32::MAX, f32::min)
    };
    let mean = body.places().map(away).sum::<f32>() / count;
    let (low, high) = body.extent();
    if (high - low).max_element() > 0.15 {
        return mean > 0.035;
    }
    let middle = (low + high) * 0.5;
    mean > 0.05 || pivots.iter().any(|pivot| pivot.distance(middle) < 0.1)
}
