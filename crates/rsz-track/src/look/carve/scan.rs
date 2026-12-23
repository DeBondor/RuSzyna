// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RailCarve.cpp
//! The stations along a part of a rail where it is looked at, and the lines what is found there makes.

use rsz_core::glam::{DVec2, DVec3, dvec2};

use super::super::gauge::{plan, unit};
use super::super::knots::{self, Line};
use super::super::layout::End;
use super::super::world::World;
use super::{CarveRail, NEARBY, Part, SLACK, cos_wide};

/// How far apart rails around are looked for.
pub(super) const COARSE: f64 = 0.25;
/// How far apart a part is carved, on whole steps along the path.
pub(super) const FINE: f64 = 0.02;
/// How far around a place with a rail near it is carved.
const WINDOW: f64 = 0.25;
const ACROSS_MARGIN: f64 = 0.05;
/// How far past the ends of the track a part is looked at.
const OUTSIDE: f64 = 10.0;
/// How much more the end of a wing rail run on past its own end bends out.
const RUNON_BEND: f64 = 1.0 / 6.0;

/// A place on the gauge line of a part.
#[derive(Clone, Copy, Debug)]
pub(super) struct Station {
    pub point: DVec3,
    pub outwards: DVec2,
    /// How far out the part is carved.
    pub offset: f64,
    /// Past the end of a wing rail run on.
    pub runon: bool,
}

impl Station {
    pub fn across(&self, lateral: f64) -> DVec3 {
        DVec3::new(
            self.point.x + self.outwards.x * lateral,
            self.point.y,
            self.point.z + self.outwards.y * lateral,
        )
    }
}

/// Where a point lies by a rail.
pub(super) struct Projected {
    /// How far out from its gauge line.
    pub lateral: f64,
    pub outwards: DVec2,
    pub along: DVec2,
}

/// The gauge line of a rail at a distance: the point, the direction and outwards. Past its ends as it runs on.
fn frame(world: &World, rail: &CarveRail, distance: f64) -> (DVec3, DVec2, DVec2) {
    let line = world.line(rail.track, rail.path, rail.side, false);
    if (0.0..=rail.length).contains(&distance) {
        let (point, across) = line.segment.plan_frame(distance);
        return (
            point + across * line.line.offset,
            dvec2(across.z, -across.x),
            plan(across) * rail.side,
        );
    }
    let (point, tangent) = line.at(distance);
    let outwards = -unit(plan(line.normal(distance, rail.side)));
    (point, unit(plan(tangent)), outwards)
}

/// Where a point lies by a rail, from a distance near it, which is moved there.
pub(super) fn project(world: &World, rail: &CarveRail, point: DVec3, distance: &mut f64) -> Projected {
    for _ in 0..10 {
        let (here, along, _) = frame(world, rail, *distance);
        let ahead = plan(point - here).dot(along);
        *distance += ahead;
        if ahead.abs() < 1e-6 {
            break;
        }
    }
    let (here, along, outwards) = frame(world, rail, *distance);
    Projected {
        lateral: plan(point - here).dot(outwards),
        outwards,
        along,
    }
}

pub(super) fn position(k: i64) -> f64 {
    k as f64 * FINE
}

pub(super) struct Scan<'a> {
    pub world: &'a World,
    pub rail: &'a CarveRail,
    pub part: &'a Part,
    pub from: f64,
    pub to: f64,
    first: i64,
    stations: Vec<Option<Station>>,
    /// Those the rails around are looked for at: the distance, outwards and the middle of the head.
    coarse: Vec<(f64, DVec2, DVec3)>,
}

impl<'a> Scan<'a> {
    pub fn new(world: &'a World, rail: &'a CarveRail, part: &'a Part) -> Self {
        let runon = |end: usize| {
            if part.cut[end] && part.kinds[end] == End::Point {
                part.runons[end]
            } else {
                0.0
            }
        };
        let from = if part.cut[0] {
            (part.from - runon(0)).max(-OUTSIDE)
        } else {
            rail.laid_from
        };
        let to = if part.cut[1] {
            (part.to + runon(1)).min(rail.length + OUTSIDE)
        } else {
            rail.length
        };
        let first = (from / FINE - 1e-9).ceil() as i64;
        let last = (to / FINE + 1e-9).floor() as i64;
        // only what is near a cut is carved, so a part is no longer than its track: 100 km at the very most
        let count = usize::try_from(last - first + 1).unwrap_or(0).min(5_000_000);
        Self {
            world,
            rail,
            part,
            from,
            to,
            first,
            stations: vec![None; count],
            coarse: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.stations.is_empty()
    }

    pub fn len(&self) -> usize {
        self.stations.len()
    }

    pub fn first(&self) -> i64 {
        self.first
    }

    pub fn last(&self) -> i64 {
        self.first + self.stations.len() as i64 - 1
    }

    /// The place of a station in the lists.
    pub fn index(&self, k: i64) -> usize {
        (k - self.first).max(0) as usize
    }

    /// The end nearer to it decides how it is planed.
    pub fn middle(&self) -> f64 {
        0.5 * (self.part.from.max(self.from) + self.part.to.min(self.to))
    }

    fn station(&self, distance: f64) -> Station {
        let (point, _, outwards) = frame(self.world, self.rail, distance);
        let (offset, runon) = self.offset(distance);
        Station {
            point,
            outwards,
            offset,
            runon,
        }
    }

    pub fn at(&mut self, k: i64) -> Station {
        let index = self.index(k);
        if let Some(Some(known)) = self.stations.get(index) {
            return *known;
        }
        let station = self.station(position(k));
        if let Some(slot) = self.stations.get_mut(index) {
            *slot = Some(station);
        }
        station
    }

    /// How far out the part is carved, and whether that is past the end of a wing rail: it bends on there, more.
    pub fn offset(&self, distance: f64) -> (f64, bool) {
        let (part, line) = (self.part, &self.part.carve);
        let runs = |end: usize| part.cut[end] && part.kinds[end] == End::Point && part.runons[end] > 0.0;
        let course = |a: DVec2, b: DVec2| (b.y - a.y) / (b.x - a.x).max(1e-6);
        let count = line.len();
        if runs(1) && distance > part.to {
            if count >= 2 && distance > line[count - 1].x {
                let (last, slope) = (line[count - 1], course(line[count - 2], line[count - 1]));
                return (last.y + (slope + RUNON_BEND) * (distance - last.x), true);
            }
            return (knots::sample(line, distance, 0.0), true);
        }
        if runs(0) && distance < part.from {
            if count >= 2 && distance < line[0].x {
                let slope = course(line[0], line[1]);
                return (line[0].y + (RUNON_BEND - slope) * (line[0].x - distance), true);
            }
            return (knots::sample(line, distance, 0.0), true);
        }
        (knots::sample(line, distance, 0.0), false)
    }

    fn look_around(&mut self) {
        let half = 0.5 * self.world.shape(self.rail.track).size.head;
        let mut s = self.from;
        loop {
            let here = self.station(s);
            self.coarse
                .push((s, here.outwards, here.across(here.offset + half)));
            if s >= self.to {
                break;
            }
            s = (s + COARSE).min(self.to);
        }
    }

    /// The runs of stations near another rail: where the middle of our head lies across its gauge line within what `across` gives for
    /// the distance along it. `spread`: how far from it at most.
    pub fn near(&mut self, other: &CarveRail, across: &dyn Fn(f64) -> DVec2, spread: f64) -> Vec<(i64, i64)> {
        let mut found: Vec<(i64, i64)> = Vec::new();
        if self.is_empty() {
            return found;
        }
        if self.coarse.is_empty() {
            self.look_around();
        }
        let line = self.world.line(other.track, other.path, other.side, false);
        let (low, high) = (line.line.low - spread, line.line.high + spread);
        let mut distance = None;
        for (s, outwards, centre) in &self.coarse {
            let point = plan(*centre);
            if point.cmplt(low).any() || point.cmpgt(high).any() {
                distance = None;
                continue;
            }
            let distance = distance.get_or_insert_with(|| line.nearest(*centre));
            let theirs = project(self.world, other, *centre, distance);
            let facing = outwards.dot(theirs.outwards);
            if *distance < -NEARBY || *distance > other.length + NEARBY || facing.abs() < cos_wide() - 0.05 {
                continue;
            }
            // the stations between those looked at here lie off it by this much more at most
            let margin = ACROSS_MARGIN + COARSE * (1.0 - facing * facing).max(0.0).sqrt();
            let within = across(*distance);
            if theirs.lateral < within.x - margin || theirs.lateral > within.y + margin {
                continue;
            }
            let a = self.first.max(((s - WINDOW) / FINE).floor() as i64);
            let b = self.last().min(((s + WINDOW) / FINE).ceil() as i64);
            match found.last_mut() {
                Some(last) if a <= last.1 + 1 => last.1 = last.1.max(b),
                _ if a <= b => found.push((a, b)),
                _ => {}
            }
        }
        found
    }

    /// The bounds found at the stations as a line out from the gauge face. `limit`: past it nothing is planed. `clear`: what the line
    /// says there. `reach`: where a run of planing which ends between two stations runs out to.
    pub fn local_line(&mut self, values: &[f64], upper: bool, limit: f64, clear: f64, reach: f64) -> Line {
        let local: Vec<Option<f64>> = (values.iter().enumerate())
            .map(|(i, value)| {
                if value.is_infinite() {
                    return None;
                }
                let value = value - self.at(self.first + i as i64).offset;
                (if upper { value < limit } else { value > limit }).then_some(value)
            })
            .collect();
        let place = |i: usize| position(self.first + i as i64);
        let get = |i: Option<usize>| i.and_then(|i| local.get(i).copied().flatten());
        let mut line = Line::new();
        for i in 0..local.len() {
            let (before, after) = (get(i.checked_sub(1)), get(Some(i + 1)));
            // the line goes on as it ran out to where it stops planing
            let freed = |other: f64, here: f64, direction: f64| {
                let slope = (here - other) / FINE;
                let left = reach - here;
                let ends = if upper {
                    slope > 0.0 && left > 0.0
                } else {
                    slope < 0.0 && left < 0.0
                };
                (ends && left / slope < FINE).then(|| dvec2(place(i) + direction * left / slope, reach))
            };
            match local[i] {
                Some(here) => {
                    if let (true, None, Some(after)) = (i > 0, before, after) {
                        line.extend(freed(after, here, -1.0));
                    }
                    line.push(dvec2(place(i), here));
                    if let (Some(before), None, true) = (before, after, i + 1 < local.len()) {
                        line.extend(freed(before, here, 1.0));
                    }
                }
                None if before.is_some() || after.is_some() => line.push(dvec2(place(i), clear)),
                None => {}
            }
        }
        knots::simplified(&line, 0.5 * SLACK)
    }
}

/// How each run of stations which runs into something is planed: from the side its head leaves it at the end of the run nearer the
/// middle of the part; running into it all the way, from the side which takes less; with `outer`, always from the outer side.
/// `hits`: what keeping out takes off from the outside and from the inside, where there is something.
pub(super) fn settle_runs(
    hits: &[Option<[f64; 2]>],
    first: i64,
    middle: f64,
    outer: bool,
    mut apply: impl FnMut(usize, bool),
) {
    let mut i = 0;
    while i < hits.len() {
        if hits[i].is_none() {
            i += 1;
            continue;
        }
        let mut j = i;
        while hits.get(j + 1).is_some_and(Option::is_some) {
            j += 1;
        }
        let removed = |k: usize| hits[k].unwrap_or([0.0; 2]);
        let above_at = |k: usize| removed(k)[0] <= removed(k)[1];
        let (left_start, left_end) = (i > 0, j + 1 < hits.len());
        let above = outer
            || match (left_start, left_end) {
                (true, true) => {
                    let far = |k: usize| (position(first + k as i64) - middle).abs();
                    above_at(if far(i) <= far(j) { i } else { j })
                }
                (true, false) => above_at(i),
                (false, true) => above_at(j),
                (false, false) => {
                    let least = |k: usize| removed(k)[0].min(removed(k)[1]);
                    above_at((i..=j).fold(i, |best, k| if least(k) < least(best) { k } else { best }))
                }
            };
        (i..=j).for_each(|k| apply(k, above));
        i = j + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::settle_runs;

    #[test]
    fn a_run_is_planed_from_the_side_its_head_leaves_by() {
        let settled = |hits: &[Option<[f64; 2]>], middle: f64, outer: bool| {
            let mut result = vec![None; hits.len()];
            settle_runs(hits, 0, middle, outer, |i, above| result[i] = Some(above));
            result
        };
        let (out, inside) = (Some([0.01, 0.06]), Some([0.05, 0.02]));
        // the end nearer the middle decides for all of the run
        assert_eq!(
            settled(&[None, out, inside, None], 0.0, false),
            [None, Some(true), Some(true), None]
        );
        assert_eq!(
            settled(&[None, out, inside, None], 1.0, false),
            [None, Some(false), Some(false), None]
        );
        // the end which is free, and the least taken off when none is
        assert_eq!(settled(&[inside, out, None], 9.0, false)[0], Some(true));
        assert_eq!(settled(&[inside, out], 0.0, false), [Some(true); 2]);
        assert_eq!(settled(&[inside, None], 0.0, true)[0], Some(true));
        assert!(settled(&[], 0.0, false).is_empty());
    }
}
