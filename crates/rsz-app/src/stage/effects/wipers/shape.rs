// SPDX-License-Identifier: MPL-2.0
//! What a wiper looks like on a pane: the strip which is its blade, the arm, the rods, and the point it turns at.

use rsz_core::glam::{Vec2, Vec3};
use rsz_model::SubmodelId;
use rsz_render::windscreen::Pane;

use crate::stage::effects::glass::GlassOfCab;

/// What keeps so near to the edge of the glass is of its frame, metres.
pub(super) const EDGE: f32 = 0.07;

/// The shortest and the longest blade, metres.
pub(super) const SHORTEST: f32 = 0.18;

pub(super) const LONGEST: f32 = 1.4;

/// The most points of a part which are tried as the ends of its blade.
pub(super) const TRIED: usize = 48;

/// The side of a square of [`Relief`], metres.
pub(super) const SQUARE: f32 = 0.0125;

/// How far the glass of a pane is out of its plane, by squares.
pub(super) struct Relief {
    pub(super) half: Vec2,
    pub(super) columns: usize,
    pub(super) rows: usize,
    pub(super) out: Vec<f32>,
}

impl Relief {
    pub(super) fn of(glass: &GlassOfCab, number: usize, pane: &Pane) -> Self {
        let count = |half: f32| ((half * 2.0 / SQUARE).ceil() as usize).clamp(1, 800);
        let (columns, rows) = (count(pane.half.x), count(pane.half.y));
        let size = Vec2::new(columns as f32, rows as f32);
        let mut out = vec![f32::NAN; columns * rows];
        for triangle in glass.sheet(number) {
            let [(a, _, oa), (b, _, ob), (c, _, oc)] =
                triangle.map(|(place, uv, out)| (place * size, uv, out));
            let area = (b - a).perp_dot(c - a);
            if area.abs() < 1e-6 || !area.is_finite() {
                continue;
            }
            let low = a.min(b).min(c).floor().max(Vec2::ZERO);
            let high = a.max(b).max(c).ceil().min(size);
            for row in low.y as usize..high.y as usize {
                for column in low.x as usize..high.x as usize {
                    let place = Vec2::new(column as f32 + 0.5, row as f32 + 0.5);
                    let u = (place - a).perp_dot(c - a) / area;
                    let v = (b - a).perp_dot(place - a) / area;
                    if u < -0.01 || v < -0.01 || u + v > 1.01 {
                        continue;
                    }
                    let square = &mut out[row * columns + column];
                    // of two sheets the outer one
                    *square = square.max(oa + (ob - oa) * u + (oc - oa) * v);
                }
            }
        }
        Self {
            half: pane.half,
            columns,
            rows,
            out,
        }
    }

    /// How far out the glass is at a place from the middle of the pane. Nothing where there is none.
    pub(super) fn at(&self, place: Vec2) -> Option<f32> {
        let at = (place / self.half * 0.5 + 0.5) * Vec2::new(self.columns as f32, self.rows as f32);
        if at.cmplt(Vec2::ZERO).any() || !at.is_finite() {
            return None;
        }
        let (column, row) = (at.x as usize, at.y as usize);
        if column >= self.columns || row >= self.rows {
            return None;
        }
        self.out
            .get(row * self.columns + column)
            .copied()
            .filter(|out| !out.is_nan())
    }

    /// The same at the nearest place of the glass within some centimetres.
    pub(super) fn around(&self, place: Vec2, within: f32) -> Option<f32> {
        self.at(place).or_else(|| {
            let steps = (within / SQUARE).ceil() as i32;
            (1..=steps).find_map(|step| {
                (0..8).find_map(|way| {
                    let way = Vec2::from_angle(way as f32 * std::f32::consts::FRAC_PI_4);
                    self.at(place + way * (step as f32 * SQUARE))
                })
            })
        })
    }

    /// Whether a place is so near to the edge of the glass, on this side of it or the other.
    pub(super) fn is_at_edge(&self, place: Vec2, within: f32) -> bool {
        let is_glass = self.at(place).is_some();
        (0..8).any(|way| {
            let way = Vec2::from_angle(way as f32 * std::f32::consts::FRAC_PI_4);
            self.at(place + way * within).is_some() != is_glass
        })
    }

    /// The middles of the squares with glass, some of them.
    pub(super) fn places(&self) -> impl Iterator<Item = Vec2> + '_ {
        let every = 5;
        (0..self.rows).step_by(every).flat_map(move |row| {
            (0..self.columns).step_by(every).filter_map(move |column| {
                let glass = self.out.get(row * self.columns + column)?;
                let at = Vec2::new(column as f32 + 0.5, row as f32 + 0.5);
                let size = Vec2::new(self.columns as f32, self.rows as f32);
                (!glass.is_nan()).then(|| (at / size * 2.0 - 1.0) * self.half)
            })
        })
    }
}

/// How far a place is from a line between two ends.
pub(super) fn beside(place: Vec2, [from, to]: [Vec2; 2]) -> f32 {
    let way = to - from;
    let share = ((place - from).dot(way) / way.length_squared().max(1e-9)).clamp(0.0, 1.0);
    place.distance(from + way * share)
}

/// Whether a place is within a triangle.
pub(super) fn is_within([a, b, c]: [Vec2; 3], place: Vec2) -> bool {
    let area = (b - a).perp_dot(c - a);
    let (u, v) = (
        (place - a).perp_dot(c - a) / area,
        (b - a).perp_dot(place - a) / area,
    );
    area.abs() > 1e-9 && u >= 0.0 && v >= 0.0 && u + v <= 1.0
}

/// How far a place is beyond the frame of a pane, or how far within it if that is negative.
pub(super) fn outside(place: Vec2, relief: &Relief) -> f32 {
    (place.abs() - relief.half).max_element()
}

/// What a wiper is made of, on a pane.
pub(super) struct Shape {
    pub(super) grains: Vec<(Vec2, Option<f32>)>,
    /// The model, the submodel and the number of each triangle, and its corners.
    pub(super) triangles: Vec<((usize, SubmodelId, u32), [Vec3; 3])>,
    pub(super) is_named: bool,
}

/// A straight strip of some places.
#[derive(Clone, Copy, Debug)]
pub(super) struct Strip {
    pub(super) ends: [Vec2; 2],
    /// How far from the glass it is on the mean.
    pub(super) far: f32,
    pub(super) worth: f32,
}

/// Looks for the blade among the places of a wiper: long, straight, over the glass, and closer to it than the arm.
pub(super) fn strip_of(grains: &[(Vec2, Option<f32>)], relief: &Relief) -> Option<Strip> {
    strip_across(grains, relief, None)
}

/// The same, but not along a direction.
pub(super) fn strip_across(
    grains: &[(Vec2, Option<f32>)],
    relief: &Relief,
    other: Option<Vec2>,
) -> Option<Strip> {
    let lowest = grains.iter().filter_map(|(_, far)| *far).reduce(f32::min)?;
    // places far from each other, so that few are enough
    let middle = grains.iter().map(|(place, _)| *place).sum::<Vec2>() / grains.len() as f32;
    let mut tried = vec![middle];
    let mut away: Vec<f32> = grains.iter().map(|(place, _)| place.distance(middle)).collect();
    while tried.len() < TRIED {
        let farthest = (0..grains.len()).max_by(|a, b| away[*a].total_cmp(&away[*b]))?;
        if away[farthest] < 0.012 {
            break;
        }
        let place = grains[farthest].0;
        tried.push(place);
        for (away, (other, _)) in away.iter_mut().zip(grains) {
            *away = away.min(other.distance(place));
        }
    }
    let mut found: Option<Strip> = None;
    for (number, from) in tried.iter().enumerate().skip(1) {
        for to in &tried[number + 1..] {
            let length = from.distance(*to);
            if !(SHORTEST..=LONGEST).contains(&length) || found.is_some_and(|best| length < best.worth) {
                continue;
            }
            // that which goes over the edge is an arm, or a blade with its arm
            let off = [from, to]
                .iter()
                .filter(|end| relief.around(***end, 0.03).is_none())
                .count();
            let share = [1.0, 0.5, 0.8][off];
            if found.is_some_and(|best| length * share < best.worth) {
                continue;
            }
            let way = (*to - *from) / length;
            if other.is_some_and(|other| other.perp_dot(way).abs() < 0.25) {
                continue;
            }
            let count = (length / 0.03).ceil() as usize;
            let mut bins = vec![f32::MAX; count];
            for (place, far) in grains {
                let own = *place - *from;
                let (along, across) = (own.dot(way), own.perp_dot(way));
                if across.abs() < 0.018 && along >= -0.005 && along <= length + 0.005 {
                    let bin = ((along / length * count as f32).max(0.0) as usize).min(count - 1);
                    bins[bin] = bins[bin].min(far.unwrap_or(lowest + 0.05));
                }
            }
            let filled = bins.iter().filter(|far| **far < f32::MAX).count();
            if (filled as f32) < count as f32 * 0.92 {
                continue;
            }
            let far = bins.iter().filter(|far| **far < f32::MAX).sum::<f32>() / filled as f32;
            let worth = length * share - ((far - lowest).max(0.0) * 2.0).min(0.12);
            if found.is_none_or(|best| worth > best.worth) {
                found = Some(Strip {
                    ends: [*from, *to],
                    far,
                    worth,
                });
            }
        }
    }
    found
}

/// Whether one of two strips ends in the middle of the other.
pub(super) fn ends_in(one: [Vec2; 2], other: [Vec2; 2]) -> bool {
    let across = other[1] - other[0];
    let share = |place: Vec2| (place - other[0]).dot(across) / across.length_squared();
    one.iter()
        .any(|end| beside(*end, other) < 0.045 && (0.05..0.95).contains(&share(*end)))
}

/// Looks for the blade: the longest strip, unless that ends in the middle of another one, for then it is the arm.
pub(super) fn blade_of(grains: &[(Vec2, Option<f32>)], relief: &Relief) -> Option<Strip> {
    let first = strip_of(grains, relief)?;
    let way = (first.ends[1] - first.ends[0]).try_normalize()?;
    let Some(other) = strip_across(grains, relief, Some(way)) else {
        return Some(first);
    };
    let length = |strip: &Strip| strip.ends[0].distance(strip.ends[1]);
    let is_over = other.ends.iter().all(|end| relief.around(*end, 0.03).is_some())
        && length(&other) > length(&first) * 0.58;
    let is_arm = ends_in(first.ends, other.ends) && !ends_in(other.ends, first.ends);
    Some(if is_arm && is_over { other } else { first })
}

/// Where a wiper with an arm turns: at the end of it which is the farthest from the blade.
pub(super) fn arm_of(
    grains: &[(Vec2, Option<f32>)],
    strip: &Strip,
    relief: &Relief,
) -> Option<(Vec2, [Vec2; 2])> {
    let [from, to] = strip.ends;
    let middle = (from + to) * 0.5;
    let is_apart = |place: Vec2, far: Option<f32>| {
        beside(place, strip.ends) > 0.035 || far.is_some_and(|far| far > strip.far + 0.035)
    };
    let apart: Vec<Vec2> = grains
        .iter()
        .filter(|(place, far)| is_apart(*place, *far))
        .map(|(place, _)| *place)
        .collect();
    // far from the blade, and at the edge of the glass or beyond
    let own = |place: Vec2| place.distance(middle) + outside(place, relief).clamp(-0.2, 0.1) * 1.5;
    let end = apart.iter().copied().max_by(|a, b| own(*a).total_cmp(&own(*b)))?;
    if end.distance(middle) <= 0.08 {
        return None;
    }
    // the middle of the axle and not its rim
    let near: Vec<Vec2> = apart
        .iter()
        .copied()
        .filter(|place| place.distance(end) < 0.03)
        .collect();
    let pivot = near.iter().sum::<Vec2>() / near.len().max(1) as f32;
    Some((pivot, strip.ends))
}

/// Where a wiper turns, and its blade, which is shorter than the strip where that is the arm and the blade in one line.
pub(super) fn pivot_of(
    grains: &[(Vec2, Option<f32>)],
    strip: &Strip,
    relief: &Relief,
    is_named: bool,
) -> Option<(Vec2, [Vec2; 2])> {
    let arm = arm_of(grains, strip, relief);
    let is_beside = |pivot: Vec2| beside(pivot, strip.ends) > 0.045;
    if let Some(found) =
        arm.filter(|(pivot, _)| is_beside(*pivot) && (is_named || outside(*pivot, relief) > -0.14))
    {
        return Some(found);
    }
    // nothing but a strip: it turns at the end nearer to the edge
    let [from, to] = strip.ends;
    // there is its axle, which stands out as well
    let stands_out = |end: Vec2| {
        let near = grains.iter().filter(|(place, _)| place.distance(end) < 0.05);
        near.filter_map(|(_, far)| *far).fold(0.0, f32::max)
    };
    let low = |place: Vec2| outside(place, relief) + stands_out(place) * 0.4 - place.y * 0.02;
    let (pivot, tip) = if low(from) > low(to) {
        (from, to)
    } else {
        (to, from)
    };
    let is_held = relief.at(pivot).is_none()
        || [0.08, 0.14, 0.2, 0.26]
            .iter()
            .any(|far| relief.is_at_edge(pivot, *far));
    if !is_named && !(relief.around(tip, 0.03).is_some() && is_held) {
        return None;
    }
    // the arm goes on beyond the glass
    let way = (pivot - tip).normalize_or_zero();
    let beyond = |place: Vec2| {
        let own = place - pivot;
        (own.perp_dot(way).abs() < 0.03).then(|| own.dot(way))
    };
    let more = grains
        .iter()
        .filter_map(|(place, _)| beyond(*place))
        .fold(0.0, f32::max);
    Some((pivot + way * more, [pivot.lerp(tip, 0.25), tip]))
}

/// The two rods of a wiper whose blade doesn't turn.
#[derive(Clone, Copy, Debug)]
pub(super) struct Rods {
    /// Where each turns.
    pub(super) pivots: [Vec2; 2],
    /// From there to the blade.
    pub(super) arm: Vec2,
}

/// Looks for two rods between the pivot and the blade, one beside the other with nothing between them.
pub(super) fn rods_of(shape: &Shape, pivot: Vec2, strip: &Strip) -> Option<Rods> {
    let [from, to] = strip.ends;
    let blade = to - from;
    let arms: Vec<[Vec2; 3]> = shape
        .triangles
        .iter()
        .map(|(_, corners)| corners.map(|corner| corner.truncate()))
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
    // the axle is a little farther than the last place where the rods are apart
    let ends = [0, 1].map(|rod| (place(first, rod), place(last, rod)));
    let arm = ((ends[0].0 - ends[0].1) + (ends[1].0 - ends[1].1)) * 0.5;
    Some(Rods {
        pivots: [ends[0].1, ends[1].1],
        arm,
    })
}

/// Whether there is little in a shape but a blade and what goes from it to the pivot, unlike in a frame or a grille.
pub(super) fn is_like_wiper(grains: &[(Vec2, Option<f32>)], pivot: Vec2, blade: [Vec2; 2]) -> bool {
    let joint = grains
        .iter()
        .map(|(place, _)| *place)
        .filter(|place| beside(*place, blade) < 0.02)
        .min_by(|a, b| {
            // where the arm meets the blade nobody says: the place on the blade the most of the shape lies between
            let way = |joint: Vec2| {
                grains
                    .iter()
                    .map(|(place, _)| beside(*place, [pivot, joint]).min(0.1))
                    .sum::<f32>()
            };
            way(*a).total_cmp(&way(*b))
        });
    let Some(joint) = joint else {
        return false;
    };
    let near = |place: Vec2| beside(place, blade) < 0.05 || beside(place, [pivot, joint]) < 0.075;
    let count = grains.iter().filter(|(place, _)| near(*place)).count();
    count as f32 > grains.len() as f32 * 0.8
}
