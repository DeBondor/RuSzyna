// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Segment.cpp
//! The curve of a path: a cubic Bezier, or several of them one after another, walked by the distance from its start.

use rsz_core::glam::{DVec2, DVec3, Vec3};
use rsz_core::math;
use serde::{Deserialize, Serialize};

use crate::num::{clamp, cos32, lerp, lerp32, sin32};

/// The most intervals a curve is divided into.
const MOST_INTERVALS: f64 = 100_000.0;
/// The most steps the length of a curve is summed up in: 5 cm each, enough for 50 km. The original has no such limit.
const MOST_STEPS: f64 = 1_000_000.0;
/// Half the thickness of the wheel over the middle of the lower rail: the track is raised by it on a cant, metres.
const CANT_LIFT: f64 = 0.75;

/// Where a point of a path is, and which way it goes there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    /// In the world.
    pub position: DVec3,
    /// The cant, radians.
    pub roll: f32,
    /// The slope, radians.
    pub slope: f32,
    /// The direction in the plan, radians: `atan2(-x, z)`.
    pub heading: f32,
}

impl Placement {
    /// The same place seen by who goes against the direction of the path.
    #[must_use]
    pub fn reversed(self) -> Self {
        use std::f64::consts::PI;
        let turn = if f64::from(self.heading) >= PI { -PI } else { PI };
        Self {
            position: self.position,
            roll: -self.roll,
            slope: -self.slope,
            heading: (f64::from(self.heading) + turn) as f32,
        }
    }

    /// The unit vector across the path in the plan, to the right of who goes along it.
    pub fn across(&self) -> DVec3 {
        DVec3::new(
            f64::from(-cos32(self.heading)),
            0.0,
            f64::from(-sin32(self.heading)),
        )
    }
}

/// The points of a curve before it is made into a path.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape {
    /// The start.
    pub start: DVec3,
    /// The control points, in the world. None: a straight line.
    pub controls: Option<[DVec3; 2]>,
    /// The end.
    pub end: DVec3,
    /// The cant at the ends, degrees.
    pub cant: [f64; 2],
    /// How long the intervals should be, metres.
    pub step: f64,
}

/// How a path is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Division {
    /// The path of a switch, which has a number of intervals of its own.
    pub switch: bool,
    /// The track is uneven, and needs intervals dense enough for that.
    pub uneven: bool,
    /// The track is buckled, and needs still denser ones.
    pub buckled: bool,
    /// Raises the track on a cant, so that the lower rail stays where it was.
    pub raise_cant: bool,
    /// More intervals for a larger one. 1 in the original unless set otherwise.
    pub fidelity: f32,
}

impl Default for Division {
    fn default() -> Self {
        Self {
            switch: false,
            uneven: false,
            buckled: false,
            raise_cant: true,
            fidelity: 1.0,
        }
    }
}

/// The parameter of the curve at an end of an interval, and how fast it goes there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Knot {
    t: f64,
    slope: f64,
}

/// What is wrong with a curve. It is used all the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Its points aren't numbers.
    NotFinite,
    /// Its ends are the same.
    NoLength,
    /// The way along it can't be found out exactly.
    Shape,
}

/// A path ready to be walked along.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    start: DVec3,
    controls: [DVec3; 2],
    end: DVec3,
    /// The cant at the ends, radians. It can differ from the designed one where two tracks meet.
    rolls: [f32; 2],
    design_rolls: [f32; 2],
    /// Where an end meets the neighbour halfway: the point, and the unit vector across.
    joints: [Option<(DVec3, DVec3)>; 2],
    length: f64,
    step: f64,
    knots: Vec<Knot>,
    // the curve as a polynomial
    a: DVec3,
    b: DVec3,
    c: DVec3,
    raised: f32,
    pieces: Vec<Segment>,
    /// The distance at which each of the pieces begins.
    starts: Vec<f64>,
}

impl Segment {
    /// Makes a path. The faults are handed to `fault`.
    pub fn new(shape: &Shape, division: &Division, fault: &mut dyn FnMut(Fault)) -> Self {
        let [mut out, mut back] = shape.controls.unwrap_or_else(|| {
            // the control points of a straight are at its thirds
            let third = (shape.end - shape.start) / 3.0;
            [shape.start + third, shape.end - third]
        });
        let (mut start, mut end) = (shape.start, shape.end);
        let rolls = shape.cant.map(|degrees| radians(degrees) as f32);
        let mut raised = 0.0;
        if division.raise_cant {
            // the cant should turn the track about the middle of the inner rail, and turns it about the axis of the track:
            // so it is raised here, and the ballast has to be made higher
            let lift = |roll: f32| (f64::from(sin32(roll)) * CANT_LIFT).abs();
            if rolls[0] != 0.0 {
                let up = lift(rolls[0]);
                start.y += up;
                out.y += up;
                raised = up as f32;
            }
            if rolls[1] != 0.0 {
                let up = lift(rolls[1]);
                end.y += up;
                back.y += up;
            }
        }
        let c = 3.0 * (out - start);
        let b = 3.0 * (back - out) - c;
        let a = end - start - c - b;
        let mut segment = Self {
            start,
            controls: [out, back],
            end,
            rolls,
            design_rolls: rolls,
            joints: [None; 2],
            length: 0.0,
            step: 0.0,
            knots: Vec::new(),
            a,
            b,
            c,
            raised,
            pieces: Vec::new(),
            starts: Vec::new(),
        };
        segment.length = segment.summed_length();
        if !segment.length.is_finite() {
            fault(Fault::NotFinite);
            segment.length = 0.01;
        }
        if segment.length <= 0.0 {
            fault(Fault::NoLength);
            segment.length = 0.01;
        }
        let intervals = segment.divide(shape.step, division);
        segment.walk(intervals, fault);
        segment
    }

    /// The number of the intervals.
    fn divide(&self, step: f64, division: &Division) -> usize {
        let mut step = if step > 0.0 && step.is_finite() {
            step
        } else {
            self.length
        };
        if division.uneven && !division.switch {
            // dense enough for the waves; a switch keeps its division, the blades depend on it
            step = step.min(2.0);
        }
        if division.buckled {
            // and for the lobes of a buckle, 9 m and more
            step = step.min(1.0);
        }
        // the cast keeps an absurd fidelity within bounds
        if division.switch {
            return clamp((6.0 * division.fidelity) as usize, 1, MOST_INTERVALS as usize);
        }
        clamp((self.length / step).ceil(), 1.0, MOST_INTERVALS) as usize
    }

    /// Several paths one after another as one.
    pub fn chain(pieces: Vec<Self>) -> Option<Self> {
        let (first, last) = (pieces.first()?, pieces.last()?);
        let mut starts = Vec::with_capacity(pieces.len());
        let mut length = 0.0;
        let mut intervals = 0;
        for piece in &pieces {
            starts.push(length);
            length += piece.length;
            intervals += piece.intervals();
        }
        let step = length / intervals as f64;
        let knot = |i: usize| Knot {
            t: i as f64 / intervals as f64,
            slope: step / length,
        };
        Some(Self {
            start: first.start,
            controls: [first.controls[0], last.controls[1]],
            end: last.end,
            rolls: [first.rolls[0], last.rolls[1]],
            design_rolls: [first.design_rolls[0], last.design_rolls[1]],
            joints: [None; 2],
            length,
            step,
            knots: (0..=intervals).map(knot).collect(),
            a: DVec3::ZERO,
            b: DVec3::ZERO,
            c: DVec3::ZERO,
            raised: 0.0,
            starts,
            pieces,
        })
    }

    /// Finds the parameter of the curve at even distances.
    fn walk(&mut self, intervals: usize, fault: &mut dyn FnMut(Fault)) {
        self.step = self.length / intervals as f64;
        let mut failed = false;
        self.knots = vec![Knot::default(); intervals + 1];
        for i in 1..intervals {
            self.knots[i].t = self.solve(i as f64 * self.step, &mut failed);
        }
        self.knots[intervals].t = 1.0;
        if failed {
            fault(Fault::Shape);
        }
        for i in 0..=intervals {
            let speed = self.derivative(self.knots[i].t).length();
            let mut slope = if speed > 0.0 { self.step / speed } else { 0.0 };
            // keeps the way monotonic (Fritsch and Carlson)
            let mut limit = f64::MAX;
            if i > 0 {
                limit = limit.min(3.0 * (self.knots[i].t - self.knots[i - 1].t));
            }
            if i < intervals {
                limit = limit.min(3.0 * (self.knots[i + 1].t - self.knots[i].t));
            }
            if limit < slope {
                slope = limit;
            }
            self.knots[i].slope = slope;
        }
    }

    fn derivative(&self, t: f64) -> DVec3 {
        t * (t * 3.0 * self.a + self.b + self.b) + self.c
    }

    /// The length up to the parameter, by the integration of Romberg.
    fn length_to(&self, t: f64) -> f64 {
        const ORDER: usize = 5;
        let speed = |t: f64| self.derivative(t).length();
        let mut h = t;
        let mut last = [0.0; ORDER];
        last[0] = 0.5 * h * (speed(0.0) + speed(t));
        let mut points = 1;
        for order in 2..=ORDER {
            let mut sum = 0.0;
            for i in 1..=points {
                sum += speed(h * (f64::from(i) - 0.5));
            }
            let mut next = [0.0; ORDER];
            next[0] = 0.5 * (last[0] + h * sum);
            let mut power = 4.0;
            for i in 1..order {
                next[i] = (power * next[i - 1] - last[i - 1]) / (power - 1.0);
                power *= 4.0;
            }
            last[..order].copy_from_slice(&next[..order]);
            points *= 2;
            h *= 0.5;
        }
        last[ORDER - 1]
    }

    /// The parameter at a distance, by the method of Newton.
    fn solve(&self, distance: f64, failed: &mut bool) -> f64 {
        let mut t = lerp(0.0, 1.0, distance / self.length);
        for _ in 0..10 {
            let difference = self.length_to(t) - distance;
            if difference.abs() < 0.001 {
                return t;
            }
            t -= difference / self.derivative(t).length();
        }
        *failed = true;
        t
    }

    fn summed_length(&self) -> f64 {
        let steps = clamp((20.0 * (self.end - self.start).length()).trunc(), 0.0, MOST_STEPS);
        let mut length = 0.0;
        let mut last = DVec3::ZERO;
        for i in 1..=steps as u32 {
            let t = f64::from(i) / steps;
            let point = t * (t * (t * self.a + self.b) + self.c);
            length += (point - last).length();
            last = point;
        }
        if steps.is_nan() { f64::NAN } else { length }
    }

    /// The parameter of the curve, 0 to 1, at a distance from its start. Past the ends it goes on past 0 and 1.
    pub fn parameter(&self, distance: f64) -> f64 {
        if !self.pieces.is_empty() {
            return distance / self.length;
        }
        let i = clamp((distance / self.step) as i32, 0, self.intervals() as i32 - 1) as usize;
        let u = (distance - i as f64 * self.step) / self.step;
        let u2 = u * u;
        let u3 = u2 * u;
        let h01 = -2.0 * u3 + 3.0 * u2;
        let (from, to) = (self.knots[i], self.knots[i + 1]);
        (1.0 - h01) * from.t + (u3 - 2.0 * u2 + u) * from.slope + h01 * to.t + (u3 - u2) * to.slope
    }

    /// The piece a distance is on.
    fn piece_at(&self, distance: f64) -> (&Self, f64) {
        let index = self.starts.partition_point(|start| *start <= distance).max(1) - 1;
        (&self.pieces[index], self.starts[index])
    }

    /// The point at a parameter, 0 to 1.
    pub fn point(&self, t: f64) -> DVec3 {
        if !self.pieces.is_empty() {
            let distance = t * self.length;
            let (piece, start) = self.piece_at(distance);
            return piece.point(piece.parameter(distance - start));
        }
        t * (t * (t * self.a + self.b) + self.c) + self.start
    }

    /// The point at a distance from the start.
    pub fn point_at(&self, distance: f64) -> DVec3 {
        self.point(self.parameter(distance))
    }

    /// The direction at a parameter, not of unit length: from the point `reach` before it to the point `reach` after it, or
    /// along the control vector at the ends.
    pub fn direction(&self, t: f64, reach: f64) -> DVec3 {
        let before = t - reach;
        if before <= 0.0 {
            return self.controls[0] - self.start;
        }
        let after = t + reach;
        if after >= 1.0 {
            return self.end - self.controls[1];
        }
        self.point(after) - self.point(before)
    }

    /// Where the path is at a distance and which way it goes, as designed: without unevenness and buckles.
    pub fn placement(&self, distance: f64) -> Placement {
        if !self.pieces.is_empty() {
            let (piece, start) = self.piece_at(distance);
            return piece.placement(distance - start);
        }
        let t = self.parameter(distance);
        let tangent = self.derivative(t);
        Placement {
            position: self.point(t),
            roll: lerp(f64::from(self.rolls[0]), f64::from(self.rolls[1]), t) as f32,
            // the tangent isn't of unit length, so on a long path this is steeper than the track. The physics is tuned to it
            slope: math::atan(tangent.y) as f32,
            heading: -math::atan2(tangent.x, tangent.z) as f32,
        }
    }

    /// The point at a distance and the unit vector to the right of the path in the plan. The distance is kept on the path.
    pub fn plan_frame(&self, distance: f64) -> (DVec3, DVec3) {
        let t = self.parameter(clamp(distance, 0.0, self.length));
        let across = across_of(self.direction(t, 0.1 / self.length), self.end - self.start);
        (self.point(t), across)
    }

    /// The parameter, 0 to 1, of the point of the path nearest to a point.
    pub fn nearest(&self, point: DVec3) -> f64 {
        if self.intervals() == 1 {
            return nearest_on(self.start, self.end, point);
        }
        let mut distance = f64::MAX;
        let mut nearest = 0.0;
        for pair in self.knots.windows(2) {
            let (from, to) = (pair[0].t, pair[1].t);
            let share = nearest_on(self.point(from), self.point(to), point);
            let t = clamp(share * (to - from) + from, 0.0, 1.0);
            let far = (point - self.point(t)).length_squared();
            if far < distance {
                nearest = t;
                distance = far;
            }
        }
        nearest
    }

    /// The distance from the start of the point of the path nearest to a point, metres.
    pub fn nearest_distance(&self, point: DVec3) -> f64 {
        let t = self.nearest(point);
        // the interval the parameter is in, then the distance in it by halving
        let next = self
            .knots
            .partition_point(|knot| knot.t <= t)
            .clamp(1, self.intervals());
        let (mut low, mut high) = ((next - 1) as f64 * self.step, next as f64 * self.step);
        if t >= 1.0 {
            return self.length;
        }
        for _ in 0..30 {
            let middle = 0.5 * (low + high);
            if self.parameter(middle) <= t {
                low = middle;
            } else {
                high = middle;
            }
        }
        low
    }

    /// The length, metres.
    pub fn length(&self) -> f64 {
        self.length
    }

    /// The corners of a box, along the axes of the world, which the path is in.
    pub fn bounds(&self) -> (DVec3, DVec3) {
        // a curve stays among its control points
        let points = [self.start, self.controls[0], self.controls[1], self.end];
        let whole = (points.iter()).fold((self.start, self.start), |(low, high), point| {
            (low.min(*point), high.max(*point))
        });
        (self.pieces.iter().map(Self::bounds))
            .fold(whole, |(low, high), (start, end)| (low.min(start), high.max(end)))
    }

    /// The number of intervals the path is divided into.
    pub fn intervals(&self) -> usize {
        self.knots.len().saturating_sub(1).max(1)
    }

    /// The length of an interval, metres.
    pub fn step(&self) -> f64 {
        self.step
    }

    /// The parameter of the curve where an interval begins.
    pub(crate) fn knot(&self, interval: usize) -> f64 {
        self.knots.get(interval).map_or(1.0, |knot| knot.t)
    }

    /// The start (0) or the end (1).
    pub fn end(&self, end: usize) -> DVec3 {
        if end == 0 { self.start } else { self.end }
    }

    /// The control vector at the start (0) or the end (1): from that end into the path. Its length means nothing.
    pub fn end_direction(&self, end: usize) -> DVec3 {
        if end == 0 {
            self.controls[0] - self.start
        } else {
            self.controls[1] - self.end
        }
    }

    /// The cant at the ends, radians.
    pub fn rolls(&self) -> [f32; 2] {
        self.rolls
    }

    /// The cant at an end as the scenery gives it, radians.
    pub fn design_roll(&self, end: usize) -> f32 {
        self.design_rolls[end & 1]
    }

    /// The cant at a distance, radians.
    pub fn roll_at(&self, distance: f64) -> f32 {
        if !self.pieces.is_empty() {
            let (piece, start) = self.piece_at(distance);
            return piece.roll_at(distance - start);
        }
        lerp32(self.rolls[0], self.rolls[1], (distance / self.length) as f32)
    }

    /// By how much the start is raised because of its cant, metres: the ballast is made higher by as much.
    pub fn raised(&self) -> f32 {
        self.raised
    }

    /// Where the drawn end meets the neighbour halfway, if it does.
    pub(crate) fn joint(&self, end: usize) -> Option<(DVec3, DVec3)> {
        self.joints[end & 1]
    }

    /// Whether an end meets the neighbour just so, to the last bit.
    pub(crate) fn is_joined_so(&self, end: usize, place: Option<(DVec3, DVec3)>, roll: f32) -> bool {
        let bits = |place: Option<(DVec3, DVec3)>| {
            place.map(|(point, across)| [point, across].map(|at| at.to_array().map(f64::to_bits)))
        };
        bits(self.joints[end & 1]) == bits(place) && self.rolls[end & 1].to_bits() == roll.to_bits()
    }

    /// Sets how an end meets the neighbour: the place for what is drawn, the cant for everything.
    pub(crate) fn set_joint(&mut self, end: usize, place: Option<(DVec3, DVec3)>, roll: f32) {
        self.joints[end & 1] = place;
        self.rolls[end & 1] = roll;
    }

    /// The tightest radius in the plan, metres, by circles through points about 5 m apart. 0 for a straight one, and one
    /// over 15 km counts as straight.
    pub fn tightest_radius(&self) -> f64 {
        if self.length < 0.5 {
            return 0.0;
        }
        let intervals = clamp((self.length / 5.0).ceil() as i32, 2, MOST_INTERVALS as i32);
        let points: Vec<DVec3> = (0..=intervals)
            .map(|index| self.point(f64::from(index) / f64::from(intervals)))
            .collect();
        tightest_plan_radius(&points)
    }
}

fn radians(degrees: f64) -> f64 {
    degrees * 0.017_453_292_519_943_295
}

/// The share of the way from `start` to `end`, 0 to 1, of the point nearest to `point`.
pub(crate) fn nearest_on(start: DVec3, end: DVec3, point: DVec3) -> f64 {
    let v = end - start;
    let c1 = (point - start).dot(v);
    if c1 <= 0.0 {
        return 0.0;
    }
    let c2 = v.dot(v);
    if c2 <= c1 {
        return 1.0;
    }
    c1 / c2
}

/// The unit vector across a direction in the plan, or across the chord where the path goes straight up.
pub(crate) fn across_of(direction: DVec3, chord: DVec3) -> DVec3 {
    for along in [direction, chord] {
        let across = DVec3::new(-along.z, 0.0, along.x);
        if across.dot(across) > 0.0 {
            return across.normalize();
        }
    }
    DVec3::ZERO
}

/// The same for what is drawn, in `f32`.
pub(crate) fn drawn_across(direction: DVec3, chord: DVec3) -> Vec3 {
    let direction = direction.as_vec3();
    let mut across = Vec3::new(-direction.z, 0.0, direction.x);
    if across.length_squared() == 0.0 {
        // control points placed above the ends
        across = chord.as_vec3();
    }
    across.normalize()
}

/// The tightest circle through three points in a row, in the plan. 0 for none under 15 km.
fn tightest_plan_radius(points: &[DVec3]) -> f64 {
    let mut tightest = 0.0;
    for three in points.windows(3) {
        let [a, b, c] = [three[0], three[1], three[2]].map(|point| DVec2::new(point.x, point.z));
        let (ab, ac) = (b - a, c - a);
        let area2 = (ab.x * ac.y - ab.y * ac.x).abs();
        if area2 < 1e-9 {
            continue;
        }
        let radius = ab.length() * (c - b).length() * ac.length() / (2.0 * area2);
        if radius < 15_000.0 && (tightest == 0.0 || radius < tightest) {
            tightest = radius;
        }
    }
    tightest
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn make(start: DVec3, controls: Option<[DVec3; 2]>, end: DVec3, cant: [f64; 2]) -> Segment {
        let shape = Shape {
            start,
            controls,
            end,
            cant,
            step: 5.0,
        };
        Segment::new(&shape, &Division::default(), &mut |fault| panic!("{fault:?}"))
    }

    /// A quarter of a circle of the radius, bending to the left of +z.
    fn quarter(radius: f64) -> Segment {
        const K: f64 = 0.552_284_749_830_793_4;
        make(
            DVec3::ZERO,
            Some([
                DVec3::new(0.0, 0.0, K * radius),
                DVec3::new(radius - K * radius, 0.0, radius),
            ]),
            DVec3::new(radius, 0.0, radius),
            [0.0; 2],
        )
    }

    #[test]
    fn a_straight_is_walked_evenly() {
        let segment = make(DVec3::ZERO, None, DVec3::new(0.0, 0.0, 100.0), [0.0; 2]);
        assert!((segment.length() - 100.0).abs() < 1e-9);
        assert_eq!(segment.intervals(), 20);
        for distance in [0.0, 0.3, 17.0, 50.0, 99.9, 100.0] {
            assert!(
                (segment.point_at(distance).z - distance).abs() < 2e-3,
                "{distance}"
            );
        }
        let place = segment.placement(40.0);
        assert_eq!((place.roll, place.slope, place.heading), (0.0, 0.0, 0.0));
        assert_eq!(place.across(), DVec3::new(-1.0, 0.0, 0.0));
        assert_eq!(segment.tightest_radius(), 0.0);
        // past the ends it goes on
        assert!((segment.point_at(101.0).z - 101.0).abs() < 1e-2);
    }

    #[test]
    fn a_curve_is_walked_by_its_length() {
        let radius = 300.0;
        let segment = quarter(radius);
        let length = radius * std::f64::consts::FRAC_PI_2;
        assert!((segment.length() - length).abs() < 0.1, "{}", segment.length());
        for step in 0..=60 {
            let distance = segment.length() * f64::from(step) / 60.0;
            let angle = distance / radius;
            let point = segment.point_at(distance);
            let there = DVec3::new(radius * (1.0 - math::cos(angle)), 0.0, radius * math::sin(angle));
            assert!((point - there).length() < 0.12, "{distance}: {point} {there}");
            assert!((f64::from(segment.placement(distance).heading) + angle).abs() < 1.5e-3);
        }
        let tightest = segment.tightest_radius();
        assert!((tightest - radius).abs() < 3.0, "{tightest}");
    }

    #[test]
    fn the_cant_raises_the_ends_and_runs_between_them() {
        let segment = make(DVec3::ZERO, None, DVec3::new(0.0, 0.0, 60.0), [3.0, -6.0]);
        let lift = |degrees: f64| 0.75 * math::sin(degrees.to_radians());
        assert!((segment.end(0).y - lift(3.0)).abs() < 1e-7);
        assert!((segment.end(1).y - lift(6.0)).abs() < 1e-7);
        assert!((f64::from(segment.raised()) - lift(3.0)).abs() < 1e-7);
        assert!((f64::from(segment.roll_at(20.0)) - 0.0).abs() < 1e-6);
        assert!((f64::from(segment.placement(60.0).roll) + 6.0_f64.to_radians()).abs() < 1e-6);
        let back = segment.placement(10.0).reversed();
        assert!((back.heading - std::f32::consts::PI).abs() < 1e-6);
        assert_eq!(back.roll, -segment.placement(10.0).roll);
    }

    #[test]
    fn pieces_make_one_path() {
        let point = |z: f64| DVec3::new(0.0, 0.0, z);
        let pieces = [(0.0, 10.0), (10.0, 35.0), (35.0, 40.0)]
            .map(|(from, to)| make(point(from), None, point(to), [0.0; 2]));
        let chain = Segment::chain(pieces.to_vec()).unwrap();
        assert!((chain.length() - 40.0).abs() < 1e-9);
        for distance in [0.0, 9.9, 10.0, 20.0, 36.0, 40.0] {
            assert!((chain.point_at(distance).z - distance).abs() < 1e-3);
            assert!((chain.placement(distance).position.z - distance).abs() < 1e-3);
        }
        assert!(Segment::chain(Vec::new()).is_none());
    }

    #[test]
    fn the_nearest_point_of_a_curve() {
        let segment = quarter(200.0);
        for distance in [0.0, 12.0, 111.0, 300.0] {
            let (point, across) = segment.plan_frame(distance);
            let found = segment.nearest_distance(point + across * 3.0);
            assert!((found - distance).abs() < 0.3, "{distance} {found}");
        }
        assert_eq!(
            segment.nearest_distance(DVec3::new(900.0, 0.0, 200.0)),
            segment.length()
        );
    }

    #[test]
    fn faults_are_told_and_the_path_can_be_used() {
        for (end, expected) in [(DVec3::ZERO, Fault::NoLength), (DVec3::NAN, Fault::NotFinite)] {
            let mut faults = Vec::new();
            let shape = Shape {
                end,
                step: f64::NAN,
                ..Shape::default()
            };
            let segment = Segment::new(&shape, &Division::default(), &mut |fault| faults.push(fault));
            assert_eq!(faults[0], expected);
            assert_eq!(segment.length(), 0.01);
            segment.placement(0.005);
            segment.nearest_distance(DVec3::ONE);
        }
    }

    /// A curve as a track could be laid: it leaves its ends no more than 40 degrees off the way to the other one.
    fn some_curve() -> impl Strategy<Value = Shape> {
        let control = || (-0.7..0.7_f64, 0.2..0.45_f64);
        let points = (
            -300.0..300.0_f64,
            -10.0..10.0_f64,
            5.0..300.0_f64,
            control(),
            control(),
        );
        points.prop_map(|(x, y, z, one, other)| {
            let (start, end) = (DVec3::new(-x, 0.0, -z), DVec3::new(x, y, z));
            let chord = end - start;
            let aside = DVec3::new(-chord.z, 0.0, chord.x);
            let control = |(angle, share): (f64, f64), way: f64| {
                (chord * f64::cos(angle) * way + aside * f64::sin(angle)) * share
            };
            Shape {
                start,
                controls: Some([start + control(one, 1.0), end + control(other, -1.0)]),
                end,
                cant: [2.0, 5.0],
                step: 7.0,
            }
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn any_curve_can_be_walked(shape in some_curve(), switch: bool) {
            let division = Division { switch, ..Division::default() };
            let segment = Segment::new(&shape, &division, &mut |_| ());
            let mut last = 0.0;
            for i in 0..=100 {
                let t = segment.parameter(segment.length() * f64::from(i) / 100.0);
                // the way never turns back
                prop_assert!(t >= last - 1e-9, "{t} after {last}");
                last = t;
            }
            prop_assert!((segment.point_at(segment.length()) - segment.end(1)).length() < 1e-6);
        }

        #[test]
        fn no_points_break_it(numbers in proptest::array::uniform16(any::<f64>())) {
            let at = |i: usize| DVec3::new(numbers[i], numbers[i + 1], numbers[i + 2]);
            let shape = Shape {
                start: at(0),
                controls: Some([at(3), at(6)]),
                end: at(9),
                cant: [numbers[12], numbers[13]],
                step: numbers[14],
            };
            // the length of such curves takes a million steps, so only a few cases
            if (shape.end - shape.start).length() < 1000.0 || !shape.end.is_finite() {
                let segment = Segment::new(&shape, &Division::default(), &mut |_| ());
                segment.placement(numbers[15]);
            }
        }
    }
}
