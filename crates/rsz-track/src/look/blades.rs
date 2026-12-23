// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RailCrossings.cpp
//! The shapes of the blades of a switch: tables of how wide, how low and how far over each is along it, worked out of the curves.

use rsz_core::glam::{DVec2, DVec3, dvec2};

use super::gauge::Gauge;
use super::knots::{self, Line, mix};
use super::rules::{
    BLADE_CLEARANCE, BLADE_GAP, BLADE_LOWERED, BLADE_NOSE, BLADE_PLANED, BLADE_POINT, BLADE_RUNON_MARGIN,
    BLADE_SPACING, BLADE_TANGENT, BLADE_THROW,
};
use super::shape::RailSize;
use super::world::World;

/// How far the point of a blade lies under the top of the stock rail, metres.
const DROP: f64 = 0.014;

/// A blade along its path.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Blade {
    /// It could be made as real ones are. Otherwise the tables are of the older way: 65 % of the path, bent all along.
    pub valid: bool,
    /// It turns about its heel instead of bending.
    pub rigid: bool,
    pub tip: f64,
    pub heel: f64,
    /// The narrowest way for the wheels behind the open blade, and where that is.
    pub opening: f64,
    pub opening_at: f64,
    /// How far the rail of the other path is from this one.
    gauge: Line,
    /// How far out from the gauge face the blade reaches.
    pub extents: Line,
    /// How far its head lies under the stock rail.
    pub drops: Line,
    /// The share of the throw it is moved over by.
    pub bends: Line,
}

/// Where the gap gets as wide as `width`.
fn reach(gauge: &[DVec2], width: f64) -> Option<f64> {
    let i = (1..gauge.len()).find(|i| gauge[*i].y >= width)?;
    let (a, b) = (gauge[i - 1], gauge[i]);
    Some(mix(
        a.x,
        b.x,
        ((width - a.y) / (b.y - a.y).max(1e-9)).clamp(0.0, 1.0),
    ))
}

/// The sine of the angle between the rail of the blade and that of the other path.
fn turn(ours: Gauge<'_>, theirs: Gauge<'_>, side: f64, distance: f64) -> f64 {
    let (here, tangent) = ours.at(distance);
    let mut there = theirs.nearest(here);
    theirs.lateral(side, here, &mut there);
    let flat = |v: DVec3| DVec3::new(v.x, 0.0, v.z).normalize_or_zero();
    flat(tangent).cross(flat(theirs.at(there).1)).y.abs()
}

/// The gap between the two gauge lines, every 10 cm along the blade.
fn sample_gauge(ours: Gauge<'_>, theirs: Gauge<'_>, side: f64, length: f64) -> Line {
    let count = (length / 0.1).ceil().clamp(2.0, 1e4) as usize;
    let mut other_at = theirs.nearest(ours.at(0.0).0);
    let mut gauge = Line::with_capacity(count + 1);
    for i in 0..=count {
        let distance = length * i as f64 / count as f64;
        theirs.lateral(side, ours.at(distance).0, &mut other_at);
        let mut at = distance;
        let gap = ours.lateral(side, theirs.at(other_at).0, &mut at);
        gauge.push(dvec2(at, gap));
    }
    knots::sort(&mut gauge);
    gauge
}

impl Blade {
    /// How far over the blade bends at a distance: nothing at the heel, all the way at the tip.
    fn bend(&self, distance: f64, heel: f64) -> f64 {
        let u = ((heel - distance) / (heel - self.tip).max(1e-6)).clamp(0.0, 1.0);
        if self.rigid { u } else { u * u * (3.0 - u) * 0.5 }
    }

    /// The narrowest gap the open blade leaves to the stock rail, and where it is.
    fn opened(&self, head: f64, throw: f64, heel: f64) -> (f64, f64) {
        let mut least = (1e9, 0.0);
        for sample in self.gauge.iter().filter(|s| s.x >= self.tip && s.x <= heel) {
            let gap = (sample.y - head).max(0.0) + throw * self.bend(sample.x, heel);
            if gap < least.0 {
                least = (gap, sample.x);
            }
        }
        least
    }

    /// Finds the heel: as near the tip as the open blade is still clear of the stock rail, then on to where the rail behind it stands
    /// clear with its foot. False: the blade can't be made.
    fn find_heel(&mut self, bounds: &HeelBounds, size: &RailSize, throw: f64) -> bool {
        let clear = |blade: &Self, heel: f64| blade.opened(size.head, throw, heel).0 >= BLADE_CLEARANCE;
        let mut short = false;
        if !clear(self, bounds.limit) {
            self.rigid = true;
            if !clear(self, bounds.limit) || bounds.reached {
                if !bounds.capped {
                    return false;
                }
                short = true;
            }
        }
        let (mut low, mut high) = (bounds.clear, bounds.limit);
        if !short {
            for _ in 0..40 {
                let middle = 0.5 * (low + high);
                if clear(self, middle) {
                    high = middle;
                } else {
                    low = middle;
                }
            }
        }
        self.heel = high;
        if let Some(apart) = reach(&self.gauge, size.high - size.low + BLADE_GAP)
            && apart > self.heel
            && self.heel < bounds.limit
        {
            self.heel = apart.min(bounds.limit);
            self.rigid = false;
            self.rigid = !clear(self, self.heel);
        }
        true
    }

    /// The tables from the tip on: the width up to `cut_to`, the drop where it is narrow, and the bend up to the heel.
    fn tables(&mut self, cut_to: f64, lowered: Option<f64>) {
        let mut distance = self.tip;
        while distance < cut_to + 0.5 * BLADE_SPACING {
            let at = distance.min(cut_to);
            let width = knots::sample(&self.gauge, at, 0.0) - BLADE_GAP;
            self.extents.push(dvec2(at, width));
            if lowered.is_none_or(|lowered| at <= lowered + BLADE_SPACING) {
                let drop = DROP * (1.0 - width / BLADE_LOWERED).clamp(0.0, 1.0);
                self.drops.push(dvec2(at, drop));
            }
            distance += BLADE_SPACING;
        }
        let steps = ((self.heel - self.tip) / BLADE_SPACING).ceil().max(1.0);
        for i in 0..=steps as usize {
            let distance = mix(self.tip, self.heel, i as f64 / steps);
            self.bends.push(dvec2(distance, self.bend(distance, self.heel)));
        }
    }
}

/// How far the heel may go.
struct HeelBounds {
    /// Where the blade is clear of the stock rail.
    clear: f64,
    limit: f64,
    /// Crossings of a slip or the frog of another track end the blade.
    capped: bool,
    /// The frog of another track does.
    reached: bool,
}

impl World {
    /// The blade of a path of a switch.
    pub fn blade(&self, track: usize, path: usize) -> &Blade {
        self.memo[track].blades[path].get_or_init(|| {
            self.make_blade(track, path)
                .unwrap_or_else(|gauge| self.old_blade(track, path, gauge))
        })
    }

    /// How far along a path of a switch its blade reaches, within the path.
    pub fn blade_length(&self, track: usize, path: usize) -> f64 {
        self.blade(track, path).heel.min(self.rails[track].length(path))
    }

    /// How far the tips move.
    pub fn throw(&self, track: usize) -> f64 {
        let given = self.rails[track].blades[1];
        if given > 0.0 { given } else { BLADE_THROW }
    }

    /// The plain track a path goes on into, if the blade may run on into it: as in a double switch, on to the start of the next one.
    pub fn runon(&self, switch: usize, path: usize) -> Option<usize> {
        let (next, link) = self.rails[switch].links[path][1]?;
        let track = &self.rails[next];
        if track.switch || next == switch || link.end != 0 {
            return None;
        }
        let ends = |one: DVec3, other: DVec3| one.distance(other) <= 0.01;
        let (after, _) = track.links[0][1]?;
        let after = &self.rails[after];
        (ends(self.rails[switch].paths[path].end(1), track.paths[0].end(0))
            && after.switch
            && ends(after.paths[0].end(0), track.paths[0].end(1)))
        .then_some(next)
    }

    /// How far the blade of the switch before a plain track runs on into its rail.
    pub fn run_into(&self, track: usize, side: f64) -> f64 {
        let rail = &self.rails[track];
        let Some(owner) = self
            .neighbour(track, 0, 0)
            .filter(|_| !rail.switch)
            .filter(|owner| self.rails[*owner].switch)
        else {
            return 0.0;
        };
        for path in 0..2 {
            let switch = &self.rails[owner];
            if self.runon(owner, path) != Some(track) || switch.blade_side(path) != side {
                continue;
            }
            let (blade, length) = (self.blade(owner, path), switch.length(path));
            if blade.heel > length {
                return (blade.heel - length).min(rail.length(0));
            }
        }
        0.0
    }

    /// The gauge as sampled if the blade can't be made.
    fn make_blade(&self, track: usize, path: usize) -> Result<Blade, Line> {
        let rail = &self.rails[track];
        let side = rail.blade_side(path);
        let (ours, theirs) = (
            self.line(track, path, side, false),
            self.line(track, 1 - path, side, false),
        );
        let size = self.shape(track).size;
        let lengths = [rail.length(path), rail.length(1 - path)];
        // a path ending short of the other one with a plain track going on from it lets the blades run on into that track
        let runs = [path, 1 - path].map(|path| {
            rail.length(path)
                + self
                    .runon(track, path)
                    .map_or(0.0, |next| self.rails[next].length(0) - BLADE_RUNON_MARGIN)
        });
        let shortest = lengths[0].min(lengths[1]);
        let length = shortest.max(lengths[0].max(lengths[1]).min(runs[0]).min(runs[1]));
        let mut blade = Blade {
            gauge: sample_gauge(ours, theirs, side, length),
            ..Blade::default()
        };
        if blade.gauge[0].y.abs() > 0.002 {
            return Err(blade.gauge);
        }
        let at = |width: f64| reach(&blade.gauge, width);
        let (thin, thick) = (at(BLADE_POINT), at(BLADE_NOSE));
        let angled = match (thin, thick) {
            (Some(thin), Some(thick)) if thick > thin => {
                // too steep an angle for the point to be planed along
                let sharp = turn(ours, theirs, side, thin);
                let bending = (turn(ours, theirs, side, thick) - sharp) / (thick - thin);
                (sharp * sharp - 2.0 * bending * BLADE_POINT).max(0.0).sqrt() >= BLADE_TANGENT
            }
            _ => false,
        };
        let tip = match thick {
            Some(thick) if !angled => thin.map(|thin| thin.max(thick - BLADE_PLANED)),
            _ => thin,
        };
        let (Some(tip), Some(full), Some(clear)) =
            (tip, at(size.head + BLADE_GAP), at(size.head + BLADE_CLEARANCE))
        else {
            return Err(blade.gauge);
        };
        let foot = at(size.high + BLADE_GAP);
        let lowered = at(BLADE_LOWERED + BLADE_GAP);
        blade.tip = tip;
        let mut bounds = HeelBounds {
            clear,
            limit: if length > shortest + 1e-3 {
                length
            } else {
                0.9 * length
            },
            capped: false,
            reached: false,
        };
        self.cap_heel(track, path, side, full, &mut bounds);
        if bounds.clear > bounds.limit {
            return Err(blade.gauge);
        }
        let throw = self.throw(track);
        let given = rail.blades[0];
        if given > 0.0 {
            blade.heel = given.max(tip + BLADE_SPACING).min(bounds.limit);
            blade.rigid = blade.opened(size.head, throw, blade.heel).0 < BLADE_CLEARANCE;
        } else if !blade.find_heel(&bounds, &size, throw) {
            return Err(blade.gauge);
        }
        (blade.opening, blade.opening_at) = blade.opened(size.head, throw, blade.heel);
        let steady = (blade.gauge.windows(2))
            .take_while(|pair| pair[1].x <= blade.heel)
            .all(|pair| pair[1].y >= pair[0].y - 1e-4);
        if !steady {
            return Err(blade.gauge);
        }
        let cut_to = foot.map_or(blade.heel, |foot| (foot + BLADE_SPACING).min(blade.heel));
        blade.tables(cut_to, lowered);
        blade.valid = true;
        Ok(blade)
    }

    /// The crossings past a blade which cut it short.
    fn cap_heel(&self, track: usize, path: usize, side: f64, full: f64, bounds: &mut HeelBounds) {
        if self.rails[track].is_slip() {
            // before the check rails of the diamond; else short of the throat with the head clear of it
            let (reach, latest) = self.slip_reach(track);
            let cap = if reach >= bounds.clear { reach } else { latest };
            if cap < bounds.limit && (cap >= bounds.clear || cap > full) {
                bounds.limit = cap;
                bounds.capped = true;
                bounds.clear = bounds.clear.min(cap);
            }
            return;
        }
        let cap = self.blade_reach(track, path, side);
        if cap >= bounds.clear && cap < bounds.limit {
            bounds.limit = cap;
            bounds.capped = true;
            bounds.reached = true;
        }
    }

    /// A blade as sceneries had them before: from the start of the path along 65 % of it.
    fn old_blade(&self, track: usize, path: usize, gauge: Line) -> Blade {
        let length = self.rails[track].length(path);
        let mut blade = Blade {
            rigid: true,
            tip: (0.02 * length).min(0.3),
            heel: 0.65 * length,
            gauge,
            ..Blade::default()
        };
        blade.gauge.retain(|knot| knot.y.is_finite());
        // never thinner than 4 mm, however the paths lie at their start
        for knot in &mut blade.gauge {
            knot.y = knot.y.max(0.004);
        }
        blade.tables(blade.heel, None);
        blade
    }
}
