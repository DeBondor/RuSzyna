// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Knots.h
//! Values along a rail, as a line of knots: `x` is the distance, `y` the value. A line goes on flat past its ends.

use rsz_core::glam::{DVec2, dvec2};

/// Knots in the order of the distance.
pub(super) type Line = Vec<DVec2>;

pub(super) fn mix(a: f64, b: f64, t: f64) -> f64 {
    a * (1.0 - t) + b * t
}

pub(super) fn smoothstep(from: f64, to: f64, x: f64) -> f64 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(super) fn sort(line: &mut [DVec2]) {
    line.sort_by(|a, b| a.x.total_cmp(&b.x));
}

pub(super) fn sample(line: &[DVec2], at: f64, default: f64) -> f64 {
    let Some(first) = line.first() else {
        return default;
    };
    if at <= first.x {
        return first.y;
    }
    let next = 1 + line[1..].partition_point(|knot| knot.x < at);
    match line.get(next) {
        Some(after) => {
            let before = line[next - 1];
            mix(
                before.y,
                after.y,
                (at - before.x) / (after.x - before.x).max(1e-6),
            )
        }
        None => line[line.len() - 1].y,
    }
}

pub(super) fn shifted(line: &[DVec2], value: f64) -> Line {
    line.iter().map(|knot| dvec2(knot.x, knot.y + value)).collect()
}

/// The distances of the knots of both lines.
pub(super) fn stations(a: &[DVec2], b: &[DVec2]) -> Vec<f64> {
    let mut all: Vec<f64> = a.iter().chain(b).map(|knot| knot.x).collect();
    all.sort_by(f64::total_cmp);
    all
}

/// Where the lines cross.
pub(super) fn meetings(a: &[DVec2], b: &[DVec2]) -> Vec<f64> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let apart = |at: f64| sample(a, at, 0.0) - sample(b, at, 0.0);
    stations(a, b)
        .windows(2)
        .filter_map(|pair| {
            let (before, after) = (apart(pair[0]), apart(pair[1]));
            (before * after < 0.0).then(|| pair[0] + (pair[1] - pair[0]) * before / (before - after))
        })
        .collect()
}

/// The lower or the upper of two lines; the one there is where the other has no knots.
pub(super) fn bound(a: &[DVec2], b: &[DVec2], lower: bool) -> Line {
    if a.is_empty() || b.is_empty() {
        return if a.is_empty() { b.to_vec() } else { a.to_vec() };
    }
    let mut all = stations(a, b);
    all.extend(meetings(a, b));
    all.sort_by(f64::total_cmp);
    all.into_iter()
        .map(|at| {
            let (one, other) = (sample(a, at, 0.0), sample(b, at, 0.0));
            dvec2(at, if lower { one.min(other) } else { one.max(other) })
        })
        .collect()
}

pub(super) fn sum(a: &[DVec2], b: &[DVec2]) -> Line {
    if a.is_empty() || b.is_empty() {
        return if a.is_empty() { b.to_vec() } else { a.to_vec() };
    }
    let mut result = Line::new();
    for at in stations(a, b) {
        if result.last().is_none_or(|last| at - last.x >= 1e-9) {
            result.push(dvec2(at, sample(a, at, 0.0) + sample(b, at, 0.0)));
        }
    }
    result
}

/// The line without the knots which lie within `tolerance` of the straights between the others.
pub(super) fn simplified(line: &[DVec2], tolerance: f64) -> Line {
    if line.len() < 3 {
        return line.to_vec();
    }
    let mut result = vec![line[0]];
    let mut kept = 0;
    for i in 2..line.len() {
        let (a, b) = (line[kept], line[i]);
        let strays = line[kept + 1..i].iter().any(|knot| {
            let t = (knot.x - a.x) / (b.x - a.x).max(1e-9);
            (mix(a.y, b.y, t) - knot.y).abs() > tolerance
        });
        if strays {
            kept = i - 1;
            result.push(line[kept]);
        }
    }
    result.push(line[line.len() - 1]);
    result
}
