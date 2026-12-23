// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/GaugeLine.h, world/GaugeLine.cpp
//! The gauge line of a rail: the running edge of its head, along a path and on past its ends along the tangents.

use rsz_core::glam::{DVec2, DVec3};

use super::knots::mix;
use crate::segment::Segment;

/// `x` and `z`.
pub(super) fn plan(v: DVec3) -> DVec2 {
    DVec2::new(v.x, v.z)
}

pub(super) fn unit(v: DVec2) -> DVec2 {
    v.normalize_or(DVec2::X)
}

/// Where two lines in plan meet, as shares of `a` and of `b`. None for parallel ones.
pub(super) fn meet(a0: DVec2, a: DVec2, b0: DVec2, b: DVec2, parallel: f64) -> Option<(f64, f64)> {
    let denominator = a.perp_dot(b);
    (denominator.abs() >= parallel).then(|| {
        (
            (b0 - a0).perp_dot(b) / denominator,
            (b0 - a0).perp_dot(a) / denominator,
        )
    })
}

/// The points of a line, to look for what is near it.
#[derive(Clone, Debug)]
pub(super) struct GaugePoints {
    /// Across the path, to the running edge: to the right above zero.
    pub offset: f64,
    pub points: Vec<DVec3>,
    pub distances: Vec<f64>,
    pub low: DVec2,
    pub high: DVec2,
}

impl GaugePoints {
    pub fn new(segment: &Segment, offset: f64, from: f64) -> Self {
        let length = segment.length();
        let count = segment.intervals().max(((length - from) / 5.0).ceil() as usize);
        let distances: Vec<f64> = (0..=count)
            .map(|i| from + (length - from) * i as f64 / count as f64)
            .collect();
        let points: Vec<DVec3> = distances.iter().map(|at| frame(segment, offset, *at).0).collect();
        let low = points.iter().map(|p| plan(*p)).fold(DVec2::INFINITY, DVec2::min);
        let high = points
            .iter()
            .map(|p| plan(*p))
            .fold(DVec2::NEG_INFINITY, DVec2::max);
        Self {
            offset,
            points,
            distances,
            low,
            high,
        }
    }

    pub fn of<'a>(&'a self, segment: &'a Segment) -> Gauge<'a> {
        Gauge { segment, line: self }
    }
}

/// The point and the unit tangent at a distance along the path.
fn frame(segment: &Segment, offset: f64, distance: f64) -> (DVec3, DVec3) {
    let length = segment.length();
    let local = |at: f64| {
        let (point, across) = segment.plan_frame(at);
        point + across * offset
    };
    let inside = distance.clamp(0.0, length);
    let delta = (0.5 * length).min(0.05);
    let tangent =
        (local((inside + delta).min(length)) - local((inside - delta).max(0.0))).normalize_or(DVec3::X);
    (local(inside) + tangent * (distance - inside), tangent)
}

/// A gauge line on its path.
#[derive(Clone, Copy, Debug)]
pub(super) struct Gauge<'a> {
    pub segment: &'a Segment,
    pub line: &'a GaugePoints,
}

impl Gauge<'_> {
    /// The point and the unit tangent.
    pub fn at(&self, distance: f64) -> (DVec3, DVec3) {
        frame(self.segment, self.line.offset, distance)
    }

    /// Across, into the track for the rail of `side`.
    pub fn normal(&self, distance: f64, side: f64) -> DVec3 {
        self.segment.plan_frame(distance).1 * -side
    }

    /// How far out from the line a point is, `distance` along it moved to where it is.
    pub fn lateral(&self, side: f64, point: DVec3, distance: &mut f64) -> f64 {
        for _ in 0..8 {
            let (here, tangent) = self.at(*distance);
            let ahead = plan(point - here).dot(unit(plan(tangent)));
            *distance += ahead;
            if ahead.abs() < 1e-7 {
                break;
            }
        }
        let (here, _) = self.at(*distance);
        -plan(point - here).dot(plan(self.normal(*distance, side)))
    }

    /// The distance of the nearest of the points of the line.
    pub fn nearest(&self, point: DVec3) -> f64 {
        let place = plan(point);
        let mut best = (f64::MAX, 0.0);
        for (at, distance) in self.line.points.iter().zip(&self.line.distances) {
            let gap = plan(*at).distance_squared(place);
            if gap < best.0 {
                best = (gap, *distance);
            }
        }
        best.1
    }

    /// The distance at a share of the interval before the point `index`.
    pub fn between(&self, index: usize, share: f64) -> f64 {
        mix(self.line.distances[index - 1], self.line.distances[index], share)
    }
}
