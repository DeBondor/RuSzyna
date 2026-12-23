// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RailCarve.cpp
//! A part carved against the heads of the parts around it, and its ends.

use rsz_core::glam::{DVec2, dvec2};

use super::super::knots::{self, Line, mix};
use super::super::layout::End;
use super::super::rules::{NOSE_TIP, ROLLED_BAND};
use super::super::shape::RailSize;
use super::super::world::World;
use super::scan::{COARSE, FINE, Projected, Scan, Station, position, project, settle_runs};
use super::settle::{BodyHit, Bounds, Feet, settle};
use super::{CarveRail, NEARBY, Part, SLACK, cos_wide, lie_at_each_other};

pub(super) const UNBOUNDED: f64 = f64::INFINITY;
/// A wing rail ends where less than this is left of its head.
const POINT_WIDTH: f64 = 0.001;
/// The legs of a nose begin where this much is left of their heads.
const BLUNT_WIDTH: f64 = 0.5 * NOSE_TIP;

/// The bounds of the head of a part.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Bound {
    Inner,
    Head,
    Foot,
    Crown,
    InnerFoot,
}

/// How a bound runs at a point: along the line where it bounds there, not across to where another one does.
fn run_of(bound: &dyn Fn(f64) -> (f64, bool), at: f64) -> f64 {
    let (here, bounding) = bound(at);
    let (b, before) = bound(at - 0.5 * FINE);
    let (f, after) = bound(at + 0.5 * FINE);
    if before == after {
        return (f - b) / FINE;
    }
    (if before == bounding { here - b } else { f - here }) / (0.5 * FINE)
}

fn square_of(slope: f64) -> f64 {
    1.0 / (1.0 + slope * slope).sqrt()
}

/// A bound of another part, out from its gauge line.
fn their_bound(
    part: &Part,
    trimmed: Option<(&Line, &Line)>,
    size: &RailSize,
    which: Bound,
    at: f64,
) -> (f64, bool) {
    let offset = knots::sample(&part.carve, at, 0.0);
    if matches!(which, Bound::Inner | Bound::InnerFoot) {
        let inner = if which == Bound::Inner { 0.0 } else { size.low };
        let clear = size.low - 0.01;
        let low = trimmed.map_or(clear, |(_, lower)| knots::sample(lower, at, clear));
        return (offset + inner.max(low), low > inner);
    }
    let reach = match which {
        Bound::Head => size.head,
        Bound::Foot => size.high,
        _ => size.head - size.shoulder,
    };
    let clear = size.high + 0.01;
    let up = trimmed.map_or(clear, |(upper, _)| knots::sample(upper, at, clear));
    (offset + reach.min(up), up < reach)
}

/// A station of ours, and how another rail runs across it.
struct Meeting {
    here: Station,
    /// Along ours.
    s: f64,
    up: f64,
    low: f64,
    ours: DVec2,
    centre: f64,
    lateral: f64,
    facing: f64,
    /// A step out across ours goes this far along theirs.
    drift: f64,
    /// Along theirs.
    distance: f64,
    on_route: bool,
}

impl Meeting {
    /// Where a line of theirs, out from its gauge line, lies out from ours.
    fn mapped(&self, v: f64) -> f64 {
        self.centre + (v - self.lateral) / self.facing
    }

    /// Where a line of theirs running aslant meets ours.
    fn meets(&self, bound: &dyn Fn(f64) -> (f64, bool)) -> f64 {
        let mut at = self.mapped(bound(self.distance).0);
        for _ in 0..6 {
            let next = self.mapped(bound(self.distance + (at - self.centre) * self.drift).0);
            let done = (next - at).abs() < 1e-5;
            at = next;
            if done {
                break;
            }
        }
        at
    }

    /// How square to ours it is there.
    fn slant(&self, bound: &dyn Fn(f64) -> (f64, bool), at: f64) -> f64 {
        let slope = run_of(bound, self.distance + (at - self.centre) * self.drift);
        (self.facing - slope * self.drift).abs() * square_of(slope)
    }
}

/// What carving left of a part.
pub(super) struct Head<'a> {
    pub scan: Scan<'a>,
    pub extents: Line,
    pub inner: Line,
    pub worn: Line,
    pub worn_by: f64,
    pub ends: [f64; 2],
}

pub(super) struct HeadCarver<'a> {
    world: &'a World,
    rail: &'a CarveRail,
    part: &'a Part,
    scan: Scan<'a>,
    size: RailSize,
    /// What the lines bounding the head say where they say nothing.
    clear_up: f64,
    clear_low: f64,
    bounds: Vec<Bounds>,
    worn_by: f64,
}

impl<'a> HeadCarver<'a> {
    pub fn new(world: &'a World, rail: &'a CarveRail, part: &'a Part, scan: Scan<'a>) -> Self {
        let size = world.shape(rail.track).size;
        let free = Bounds {
            upper: UNBOUNDED,
            lower: -UNBOUNDED,
            worn: UNBOUNDED,
        };
        Self {
            bounds: vec![free; scan.len()],
            world,
            rail,
            part,
            scan,
            clear_up: size.high + 0.01,
            clear_low: size.low - 0.01,
            size,
            worn_by: 0.0,
        }
    }

    /// Carves the part against the parts of another rail.
    pub fn against(&mut self, theirs: &CarveRail) {
        let size = self.world.shape(theirs.track).size;
        let spread = |distance: f64| {
            let (mut low, mut high) = (UNBOUNDED, -UNBOUNDED);
            for part in &theirs.parts {
                if distance < part.from - COARSE || distance > part.to + COARSE {
                    continue;
                }
                for at in [distance - COARSE, distance, distance + COARSE] {
                    let offset = knots::sample(&part.carve, at, 0.0);
                    (low, high) = (low.min(offset), high.max(offset));
                }
            }
            if low > high {
                (low, high) = (0.0, 0.0);
            }
            dvec2(low + size.low - 0.1, high + size.high + 0.1)
        };
        let reach = theirs.reach + size.high + NEARBY + 0.1;
        for (a, b) in self.scan.near(theirs, &spread, reach) {
            self.window(theirs, a, b);
        }
    }

    fn window(&mut self, theirs: &CarveRail, a: i64, b: i64) {
        let count = (b - a + 1) as usize;
        let mut hits: Vec<Vec<Option<BodyHit>>> = vec![vec![None; count]; theirs.parts.len()];
        let line = self.world.line(theirs.track, theirs.path, theirs.side, false);
        let mut distance = line.nearest(self.scan.at(a).point);
        for (i, k) in (a..=b).enumerate() {
            let Some(meeting) = self.meeting(theirs, k, &mut distance) else {
                continue;
            };
            for (part, hits) in theirs.parts.iter().zip(&mut hits) {
                hits[i] = self.part_hit(theirs, part, &meeting);
            }
        }
        let polish = f64::from(self.world.rails[theirs.track].wear[theirs.path].polish);
        let first = self.scan.index(a);
        let middle = self.scan.middle();
        for hits in &hits {
            let removed: Vec<_> = hits.iter().map(|hit| hit.map(|hit| hit.removed)).collect();
            settle_runs(&removed, a, middle, false, |i, above| {
                let (Some(hit), Some(bounds)) = (&hits[i], self.bounds.get_mut(first + i)) else {
                    return;
                };
                let was = bounds.worn;
                // heads back to back lie over each other only with their gauge faces apart, each planed off its outer side
                settle(hit, above || hit.facing < 0.0, bounds);
                if bounds.worn < was {
                    self.worn_by = self.worn_by.max(polish);
                }
            });
        }
    }

    fn meeting(&mut self, theirs: &CarveRail, k: i64, distance: &mut f64) -> Option<Meeting> {
        let here = self.scan.at(k);
        let s = position(k);
        let trimmed = self.part.trimmed(self.world, self.rail);
        let up = knots::sample(&trimmed.upper, s, self.clear_up);
        let low = knots::sample(&trimmed.lower, s, self.clear_low);
        let ours = dvec2(here.offset + low.max(0.0), here.offset + self.size.head.min(up));
        if ours.y - ours.x < SLACK {
            return None;
        }
        let centre = here.offset + 0.5 * self.size.head;
        let Projected {
            lateral,
            outwards,
            along,
        } = project(self.world, theirs, here.across(centre), distance);
        let facing = here.outwards.dot(outwards);
        if facing.abs() < cos_wide() || lie_at_each_other(self.rail, theirs, *distance) {
            return None;
        }
        Some(Meeting {
            here,
            s,
            up,
            low,
            ours,
            centre,
            lateral,
            facing,
            drift: here.outwards.dot(along),
            distance: *distance,
            on_route: (0.0..=theirs.length).contains(distance),
        })
    }

    /// Two parts which are made to lie as they do: one moving with a switch and the wing rails of it, or two meeting at an obtuse
    /// crossing.
    fn belong(&self, theirs: &CarveRail, part: &Part) -> bool {
        (theirs.track == self.rail.track && self.part.throwable != part.throwable)
            || (0..2).any(|a| {
                (0..2).any(|b| {
                    self.part.obtuse[a] && part.obtuse[b] && self.part.marks[a].distance(part.marks[b]) < 0.1
                })
            })
    }

    fn part_hit(&self, theirs: &CarveRail, part: &Part, at: &Meeting) -> Option<BodyHit> {
        let distance = at.distance;
        if distance < part.from.max(0.0) || distance > part.to.min(theirs.length) || self.belong(theirs, part)
        {
            return None;
        }
        let size = self.world.shape(theirs.track).size;
        let trimmed = part.trimmed(self.world, theirs);
        let trimmed = (distance >= trimmed.from && distance <= trimmed.to && trimmed.to > trimmed.from)
            .then_some((&trimmed.upper, &trimmed.lower));
        let bound = |which: Bound| move |at: f64| their_bound(part, trimmed, &size, which, at);
        let (inner, head) = (bound(Bound::Inner), bound(Bound::Head));
        if head(distance).0 - inner(distance).0 < SLACK {
            return None;
        }
        // the same rail laid along another path: both lie as one
        let offset = knots::sample(&part.carve, distance, 0.0);
        if at.facing > 0.99
            && (at.mapped(offset) - at.here.offset).abs() < 2.0 * SLACK
            && (at.mapped(offset + size.head) - at.here.offset - self.size.head).abs() < 2.0 * SLACK
        {
            return None;
        }
        let (m0, m1) = (at.meets(&inner), at.meets(&head));
        let heads = dvec2(m0.min(m1), m0.max(m1));
        let ours = at.ours;
        let overlap = ours.y.min(heads.y) - ours.x.max(heads.x);
        let above = heads.x + heads.y > ours.x + ours.y;
        let feet = self.feet(at, &bound(Bound::Foot), &bound(Bound::InnerFoot), overlap, above);
        let over = overlap > 2.0 * SLACK;
        if !over && !feet.meet {
            return None;
        }
        let own = self.slants(at);
        let slants = [at.slant(&inner, m0), at.slant(&head, m1)];
        let removed = if over {
            [ours.y - ours.x.max(heads.x), ours.y.min(heads.y) - ours.x]
        } else {
            [(feet.ours - feet.theirs).abs(), UNBOUNDED]
        };
        let need = |from: f64, to: f64| (from <= to).then_some(dvec2(from, to));
        let (n0, n1) = (at.mapped(0.0), at.mapped(ROLLED_BAND));
        let their_foot = if feet.faces {
            at.slant(&bound(Bound::InnerFoot), feet.theirs)
        } else {
            at.slant(&bound(Bound::Foot), feet.theirs)
        };
        Some(BodyHit {
            heads: over,
            feet,
            removed,
            ours,
            theirs: heads,
            our_need: need(ours.x.max(0.0), ours.y.min(ROLLED_BAND)).filter(|_| !at.here.runon),
            their_need: need(n0.min(n1).max(heads.x), n0.max(n1).min(heads.y)).filter(|_| at.on_route),
            facing: at.facing,
            shoulders: [self.size.shoulder, size.shoulder],
            crowns: [
                at.here.offset + (self.size.head - self.size.shoulder).min(at.up),
                at.meets(&bound(Bound::Crown)),
            ],
            their_rolled: at.on_route.then_some(n1),
            our_slant: dvec2(own[0], own[1]),
            their_slant: if m0 <= m1 {
                dvec2(slants[0], slants[1])
            } else {
                dvec2(slants[1], slants[0])
            },
            foot_slant: dvec2(if feet.faces { own[3] } else { own[2] }, their_foot),
        })
    }

    /// How square the bounds of ours run there: the inner and the outer one of the head, the outer and the inner one of the foot.
    fn slants(&self, at: &Meeting) -> [f64; 4] {
        let trimmed = self.part.trimmed(self.world, self.rail);
        let slant = |line: &Line, clear: f64, reach: f64, upper: bool| {
            let bound = |at: f64| {
                let value = knots::sample(line, at, clear);
                let bounding = if upper { value < reach } else { value > reach };
                (
                    self.scan.offset(at).0 + if bounding { value } else { reach },
                    bounding,
                )
            };
            square_of(run_of(&bound, at.s))
        };
        [
            slant(&trimmed.lower, self.clear_low, 0.0, false),
            slant(&trimmed.upper, self.clear_up, self.size.head, true),
            slant(&trimmed.upper, self.clear_up, self.size.high, true),
            slant(&trimmed.lower, self.clear_low, self.size.low, false),
        ]
    }

    fn feet(
        &self,
        at: &Meeting,
        out: &dyn Fn(f64) -> (f64, bool),
        inside: &dyn Fn(f64) -> (f64, bool),
        overlap: f64,
        above: bool,
    ) -> Feet {
        if at.facing < 0.0 && !above && overlap <= 2.0 * SLACK {
            let ours = at.here.offset + self.size.low.max(at.low);
            let theirs = at.meets(inside);
            return Feet {
                faces: true,
                ours,
                theirs,
                meet: theirs > ours + 2.0 * SLACK,
            };
        }
        let backs = at.facing < 0.0 && above;
        let ours = at.here.offset + self.size.high.min(at.up);
        let theirs = if overlap > 2.0 * SLACK || backs {
            at.meets(out)
        } else {
            0.0
        };
        Feet {
            faces: false,
            ours,
            theirs,
            meet: backs && ours > theirs + 2.0 * SLACK,
        }
    }

    /// The lines the head is carved to, and the ends of the part where they are declared to be.
    pub fn finish(mut self) -> Head<'a> {
        let trimmed = self.part.trimmed(self.world, self.rail);
        let size = self.size;
        let values = |of: fn(&Bounds) -> f64| self.bounds.iter().map(of).collect::<Vec<f64>>();
        let (upper, lower, worn) = (values(|b| b.upper), values(|b| b.lower), values(|b| b.worn));
        let scan = &mut self.scan;
        let outer = scan.local_line(&upper, true, size.high, self.clear_up, size.head);
        let inner = scan.local_line(&lower, false, size.low, self.clear_low, 0.0);
        let mut head = Head {
            worn: scan.local_line(&worn, true, size.head, self.clear_up, size.head),
            worn_by: self.worn_by,
            extents: knots::bound(&trimmed.upper, &outer, true),
            inner: knots::bound(&trimmed.lower, &inner, false),
            ends: [self.part.from, self.part.to],
            scan: self.scan,
        };
        for end in 0..2 {
            if self.part.cut[end] {
                head.ends[end] = head.put_end(end, self.part, &size);
            }
        }
        head
    }
}

impl Head<'_> {
    /// How wide what is left of the head is.
    fn width(&self, s: f64, size: &RailSize) -> f64 {
        size.head.min(knots::sample(&self.extents, s, size.high))
            - knots::sample(&self.inner, s, size.low).max(0.0)
    }

    /// Where the head gets to a width first, going from `start` in steps; `open`: from nothing of it, where the rails cross.
    fn reaches(
        &self,
        start: f64,
        step: i64,
        width: f64,
        wider: bool,
        open: bool,
        size: &RailSize,
    ) -> Option<f64> {
        let direction = step as f64;
        let first = start + if open { direction * 0.005 } else { 0.0 };
        let mut k = if step > 0 {
            (first / FINE - 1e-9).ceil() as i64
        } else {
            (first / FINE + 1e-9).floor() as i64
        };
        let there = |now: f64| if wider { now >= width } else { now < width };
        let mut last = (start, if open { 0.0 } else { self.width(start, size) });
        if there(last.1) {
            return Some(start);
        }
        while (self.scan.first()..=self.scan.last()).contains(&k) {
            let now = (position(k), self.width(position(k), size));
            if there(now.1) {
                return Some(mix(
                    last.0,
                    now.0,
                    ((width - last.1) / (now.1 - last.1)).clamp(0.0, 1.0),
                ));
            }
            last = now;
            k += step;
        }
        None
    }

    /// A point goes where the head of another rail planes it off, not along a flangeway; a blunt end where enough of the head is left.
    fn put_end(&self, end: usize, part: &Part, size: &RailSize) -> f64 {
        let step = if end == 0 { 1 } else { -1 };
        let nominal = self.ends[end];
        match part.kinds[end] {
            End::Point => {
                let from = part.anchors[end].max(self.scan.from).min(self.scan.to);
                let Some(found) = self.reaches(from, -step, POINT_WIDTH, false, false, size) else {
                    return nominal;
                };
                let inside = (found - nominal) * step as f64 >= 0.0;
                let trimmed = part.trimmed(self.scan.world, self.scan.rail);
                let kept = size.head.min(knots::sample(&trimmed.upper, found, size.high))
                    - knots::sample(&trimmed.lower, found, size.low).max(0.0);
                if inside || kept >= 3.0 * POINT_WIDTH {
                    found
                } else {
                    nominal
                }
            }
            End::Blunt if (self.scan.from..=self.scan.to).contains(&nominal) => {
                (self.reaches(nominal, step, BLUNT_WIDTH, true, true, size)).unwrap_or(nominal)
            }
            _ => nominal,
        }
    }
}
