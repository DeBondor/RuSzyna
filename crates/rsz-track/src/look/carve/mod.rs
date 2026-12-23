// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RailCarve.cpp
//! The parts of the rails at crossings are carved out of what lies around them, all by the same rules: the head of a part keeps out of
//! the flangeways of the rails around where their wheels run, then heads lying over each other share the room by what the wheels of each
//! roll on, and the ends go where what is left of the heads ends.

mod head;
mod scan;
mod settle;

use rsz_core::glam::{DVec2, DVec3, dvec2};

use super::crossings::SIDES;
use super::gauge::{plan, unit};
use super::knots::{self, Line};
use super::layout::{Cut, CutPart, End, Layout, sort_cuts};
use super::rules::{FLANGEWAY, WIDE_ANGLE};
use super::world::{World, by_rail_mut};
use head::{HeadCarver, UNBOUNDED};
use scan::{Scan, settle_runs};
use std::sync::OnceLock;

/// How far past its ends the flangeway of a rail keeps ours out, over the gap of a joint.
const JOINT_GAP: f64 = 0.01;
/// How far a head reaches into another one unnoticed, and how far two planed against each other are kept apart.
const SLACK: f64 = 0.0002;
/// How near along past the ends of a rail it is looked at.
const NEARBY: f64 = 0.4;
const FAR_END: f64 = 1e8;
/// How far past the heels of the blades the rails of a side lie at each other as made.
const HEEL_MARGIN: f64 = 0.1;

fn cos_wide() -> f64 {
    WIDE_ANGLE.cos()
}

/// How far out the head and the rest of a part can reach, out of the flangeways around, and from how far in.
#[derive(Debug, Default)]
struct Trimmed {
    upper: Line,
    lower: Line,
    /// Where it was looked at; the lines say nothing past that.
    from: f64,
    to: f64,
}

/// A part of a rail between two cuts.
#[derive(Debug)]
struct Part {
    from: f64,
    to: f64,
    cut: [bool; 2],
    kinds: [End; 2],
    anchors: [f64; 2],
    runons: [f64; 2],
    obtuse: [bool; 2],
    marks: [DVec2; 2],
    /// As laid.
    offsets: Line,
    /// As carved.
    carve: Line,
    rolled: Line,
    throwable: bool,
    carved: bool,
    trimmed: OnceLock<Trimmed>,
}

impl Part {
    fn new(before: Option<&Cut>, after: Option<&Cut>) -> Self {
        let ends: [Option<(&Cut, &CutPart, f64)>; 2] = [
            before.map(|cut| (cut, &cut.starting, cut.start)),
            after.map(|cut| (cut, &cut.ending, cut.end)),
        ];
        let line = |end: usize, of: fn(&CutPart) -> &Line| ends[end].map_or(&[][..], |(_, part, _)| of(part));
        let offsets = knots::sum(line(0, |p| &p.offsets), line(1, |p| &p.offsets));
        let throwable = before.is_some_and(|cut| cut.throwable);
        Self {
            from: ends[0].map_or(-FAR_END, |end| end.2),
            to: ends[1].map_or(FAR_END, |end| end.2),
            cut: ends.map(|end| end.is_some()),
            kinds: ends.map(|end| end.map_or(End::Square, |(_, part, _)| part.kind)),
            anchors: ends.map(|end| end.map_or(0.0, |(_, part, _)| part.anchor)),
            runons: ends.map(|end| end.map_or(0.0, |(_, part, _)| part.runon)),
            obtuse: ends.map(|end| end.is_some_and(|(cut, ..)| cut.obtuse)),
            marks: ends.map(|end| end.map_or(DVec2::ZERO, |(cut, ..)| cut.mark)),
            carve: if throwable {
                knots::sum(line(0, |p| &p.carve), line(1, |p| &p.offsets))
            } else {
                offsets.clone()
            },
            offsets,
            rolled: knots::bound(line(0, |p| &p.rolled), line(1, |p| &p.rolled), true),
            throwable,
            carved: ends.iter().flatten().any(|(cut, ..)| cut.carved),
            trimmed: OnceLock::new(),
        }
    }

    /// Kept out of the flangeways of the rails around.
    fn trimmed(&self, world: &World, rail: &CarveRail) -> &Trimmed {
        self.trimmed.get_or_init(|| trim(world, rail, self))
    }
}

/// A rail as it is carved.
#[derive(Debug)]
pub(super) struct CarveRail {
    track: usize,
    path: usize,
    side: f64,
    length: f64,
    /// Where it is laid from: past its blade.
    laid_from: f64,
    /// Past the blades of both paths of a switch.
    heel: f64,
    ends: [(DVec3, DVec2); 2],
    parts: Vec<Part>,
    /// The most the parts are carved in and out with.
    reach: f64,
}

/// The rails of a track with the parts its cuts make of them.
pub(super) fn rails(world: &World, track: usize, layout: &Layout) -> Vec<CarveRail> {
    let rail = &world.rails[track];
    let blade = |path: usize| {
        if rail.switch {
            world.blade_length(track, path)
        } else {
            0.0
        }
    };
    let heel = (0..rail.paths.len()).map(blade).fold(0.0, f64::max);
    let mut rails = Vec::with_capacity(2 * rail.paths.len());
    for (path, plans) in layout.plans.iter().enumerate().take(rail.paths.len()) {
        for side in SIDES {
            let line = world.line(track, path, side, false);
            let length = rail.length(path);
            let mut cuts: Vec<&Cut> = plans[usize::from(side > 0.0)].iter().collect();
            cuts.sort_by(|a, b| a.at.total_cmp(&b.at));
            let parts: Vec<Part> = (0..=cuts.len())
                .map(|j| Part::new(j.checked_sub(1).map(|j| cuts[j]), cuts.get(j).copied()))
                .collect();
            rails.push(CarveRail {
                track,
                path,
                side,
                length,
                laid_from: laid_from(world, track, path, side),
                heel,
                ends: [0.0, length].map(|at| {
                    let (point, tangent) = line.at(at);
                    (point, unit(plan(tangent)))
                }),
                reach: (parts.iter().flat_map(|part| &part.carve))
                    .map(|knot| knot.y.abs())
                    .fold(0.0, f64::max),
                parts,
            });
        }
    }
    rails
}

/// Where the rail of a path on a side is laid from: past its blade, or past a blade run on into it.
pub(super) fn laid_from(world: &World, track: usize, path: usize, side: f64) -> f64 {
    let rail = &world.rails[track];
    if !rail.switch {
        world.run_into(track, side)
    } else if side == rail.blade_side(path) {
        world.blade_length(track, path)
    } else {
        0.0
    }
}

/// The tracks a track is carved against: itself, those crossing it with those they go on into, and its neighbours.
fn around(world: &World, track: usize) -> Vec<usize> {
    let mut found = vec![track];
    let mut add = |other: usize| {
        if world.rails[other].cut && !found.contains(&other) {
            found.push(other);
        }
    };
    let neighbours = |of: usize| {
        world.rails[of]
            .links
            .iter()
            .flatten()
            .flatten()
            .map(|(other, _)| *other)
    };
    for crossing in world.crossings(track, true) {
        for other in [Some(crossing.track), crossing.owner].into_iter().flatten() {
            add(other);
            neighbours(other).for_each(&mut add);
        }
    }
    neighbours(track).for_each(&mut add);
    found
}

/// One rail goes on from an end of the other: past a joint, or as a path of a switch.
fn continues(a: &CarveRail, b: &CarveRail) -> bool {
    if a.track == b.track {
        return false;
    }
    // the knuckle and the point of an obtuse crossing go on from each other only nearly straight; at any other joint a rail may be
    // kinked by up to 8 degrees, as in tracks laid by hand
    let obtuse = |rail: &CarveRail| rail.parts.iter().any(|part| part.obtuse[0] || part.obtuse[1]);
    let straight = if obtuse(a) || obtuse(b) { 0.999 } else { 0.99 };
    a.ends.iter().any(|(point, direction)| {
        b.ends.iter().any(|(other, along)| {
            plan(*point - *other).length() < 0.05 && direction.dot(*along).abs() > straight
        })
    })
}

/// The head of ours in the flangeway of another rail, out from our gauge line.
#[derive(Clone, Copy, Debug, Default)]
struct BandHit {
    within: bool,
    upper: f64,
    lower: f64,
    /// How much keeping out takes off it, from the outside and from the inside.
    removed: [f64; 2],
}

fn trim(world: &World, rail: &CarveRail, part: &Part) -> Trimmed {
    let mut scan = Scan::new(world, rail, part);
    if !part.carved || scan.is_empty() {
        return Trimmed::default();
    }
    let size = world.shape(rail.track).size;
    let mut upper = vec![UNBOUNDED; scan.len()];
    let mut lower = vec![-UNBOUNDED; scan.len()];
    for other in around(world, rail.track) {
        for theirs in &world.design(other).rails {
            // not the wheels of our own path, nor those of a rail ours goes on from, nor, for a part moving with the switch, of its other path
            let own = theirs.track == rail.track && (theirs.path == rail.path || part.throwable);
            if own || continues(rail, theirs) {
                continue;
            }
            let half = 0.5 * size.head;
            let across = |_: f64| dvec2(-FLANGEWAY - half, half);
            let windows = scan.near(theirs, &across, FLANGEWAY + size.head + NEARBY);
            for (a, b) in windows {
                let line = world.line(theirs.track, theirs.path, theirs.side, false);
                let mut distance = line.nearest(scan.at(a).point);
                let hits: Vec<BandHit> = (a..=b)
                    .map(|k| band_at(world, &mut scan, k, rail, theirs, &mut distance))
                    .collect();
                let removed: Vec<_> = hits.iter().map(|hit| hit.within.then_some(hit.removed)).collect();
                let outer = beside_knuckle(part, theirs);
                settle_runs(&removed, a, scan.middle(), outer, |i, above| {
                    let index = scan.index(a) + i;
                    if above {
                        upper[index] = upper[index].min(hits[i].upper);
                    } else {
                        lower[index] = lower[index].max(hits[i].lower);
                    }
                });
            }
        }
    }
    Trimmed {
        upper: scan.local_line(&upper, true, size.high, size.high + 0.01, size.head),
        lower: scan.local_line(&lower, false, size.low, size.low - 0.01, 0.0),
        from: scan.from,
        to: scan.to,
    }
}

fn band_at(
    world: &World,
    scan: &mut Scan<'_>,
    k: i64,
    ours: &CarveRail,
    theirs: &CarveRail,
    distance: &mut f64,
) -> BandHit {
    let head = world.shape(ours.track).size.head;
    let station = scan.at(k);
    let centre = station.offset + 0.5 * head;
    let crossing = scan::project(world, theirs, station.across(centre), distance);
    if *distance < -JOINT_GAP
        || *distance > theirs.length + JOINT_GAP
        || lie_at_each_other(ours, theirs, *distance)
    {
        return BandHit::default();
    }
    let facing = station.outwards.dot(crossing.outwards);
    if facing.abs() < cos_wide() {
        return BandHit::default();
    }
    let a = centre + (-FLANGEWAY - crossing.lateral) / facing;
    let b = centre - crossing.lateral / facing;
    let (low, high) = (a.min(b), a.max(b));
    let (from, to) = (station.offset, station.offset + head);
    if to <= low + SLACK || from >= high - SLACK {
        return BandHit::default();
    }
    BandHit {
        within: true,
        upper: low,
        lower: high,
        removed: [to - low, high - from],
    }
}

/// Where the blades of a switch are, the rails of both paths on a side lie at each other as they are made to.
fn lie_at_each_other(ours: &CarveRail, theirs: &CarveRail, distance: f64) -> bool {
    theirs.track == ours.track && theirs.side == ours.side && distance < theirs.heel + HEEL_MARGIN
}

/// Ours is the point of an obtuse crossing and theirs its knuckle, the rest of our head under it: it keeps the gauge side.
fn beside_knuckle(part: &Part, theirs: &CarveRail) -> bool {
    (0..2).any(|end| {
        part.obtuse[end]
            && part.kinds[end] == End::Blunt
            && (theirs.parts.iter()).any(|other| {
                (0..2).any(|e| other.obtuse[e] && part.marks[end].distance(other.marks[e]) < 0.1)
            })
    })
}

/// A part as carved.
struct Lines {
    offsets: Line,
    extents: Line,
    inner: Line,
    rolled: Line,
    worn: Line,
    worn_by: f64,
    from: f64,
    to: f64,
}

fn carve(world: &World, rail: &CarveRail, part: &Part) -> Lines {
    let mut lines = Lines {
        offsets: part.offsets.clone(),
        extents: Line::new(),
        inner: Line::new(),
        rolled: part.rolled.clone(),
        worn: Line::new(),
        worn_by: 0.0,
        from: part.from,
        to: part.to,
    };
    let scan = Scan::new(world, rail, part);
    if scan.is_empty() {
        return lines;
    }
    let mut carver = HeadCarver::new(world, rail, part, scan);
    for other in around(world, rail.track) {
        for theirs in &world.design(other).rails {
            if (theirs.track == rail.track && theirs.path == rail.path) || continues(rail, theirs) {
                continue;
            }
            carver.against(theirs);
        }
    }
    let head = carver.finish();
    (lines.from, lines.to) = (head.ends[0], head.ends[1]);
    // a wing rail run on past its own end into what planes it to its point
    for (end, at) in head.ends.into_iter().enumerate() {
        let past = if end == 0 { part.from - at } else { at - part.to };
        if part.cut[end] && past > 1e-6 {
            let out = head.scan.offset(at).0;
            lines.offsets.push(dvec2(at, out));
            lines.rolled.push(dvec2(at, super::rules::ROLLED_BAND - out));
        }
    }
    knots::sort(&mut lines.offsets);
    knots::sort(&mut lines.rolled);
    lines.extents = knots::simplified(&head.extents, 0.5 * SLACK);
    lines.inner = knots::simplified(&head.inner, 0.5 * SLACK);
    (lines.worn, lines.worn_by) = (head.worn, head.worn_by);
    lines
}

/// The layout of a track with its rails carved.
pub(super) fn carved(world: &World, track: usize) -> Layout {
    let design = world.design(track);
    let mut layout = design.layout.clone();
    for cuts in layout.plans.iter_mut().flatten() {
        sort_cuts(cuts);
    }
    for rail in &design.rails {
        let cuts = by_rail_mut(&mut layout.plans, rail.path, rail.side);
        for (j, part) in rail.parts.iter().enumerate().filter(|(_, part)| part.carved) {
            let lines = carve(world, rail, part);
            let take = |cut: &mut CutPart| {
                cut.offsets.clone_from(&lines.offsets);
                cut.extents.clone_from(&lines.extents);
                cut.inner.clone_from(&lines.inner);
                cut.rolled.clone_from(&lines.rolled);
                cut.worn.clone_from(&lines.worn);
                cut.worn_by = lines.worn_by;
            };
            if let Some(before) = j
                .checked_sub(1)
                .and_then(|j| cuts.get_mut(j))
                .filter(|cut| cut.carved)
            {
                before.start = lines.from;
                take(&mut before.starting);
            }
            if let Some(after) = cuts.get_mut(j).filter(|cut| cut.carved) {
                after.end = lines.to;
                take(&mut after.ending);
            }
        }
    }
    layout
}
