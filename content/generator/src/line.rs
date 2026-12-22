// SPDX-License-Identifier: MPL-2.0
//! The course of the line: where it is, how high, which way it goes and how it leans, by the distance along it.
//!
//! Beside the line, `right` counts metres to the right of somebody looking towards station B.

use crate::math::{V3, cos, sin, v};

/// Where the axis of track 1 starts, at the height of the rail foot.
const START: V3 = v(0.0, 0.2, -390.0);
/// The rail head is this much above the height a track is given by.
pub const RAIL: f64 = 0.18;
/// The end of the rails at station B.
pub const LENGTH: f64 = 3900.0;

/// A stretch whose curvature and superelevation change evenly.
#[derive(Clone, Copy, Debug)]
struct Stretch {
    from: f64,
    to: f64,
    /// 1/radius, above 0 to the left.
    bend: (f64, f64),
    /// Degrees, above 0 with the right rail lower.
    roll: (f64, f64),
}

const fn stretch(from: f64, to: f64, bend: (f64, f64), roll: (f64, f64)) -> Stretch {
    Stretch { from, to, bend, roll }
}

const R1: f64 = -1.0 / 600.0;
const R2: f64 = 1.0 / 450.0;
/// 90 mm and 100 mm between rails 1.5 m apart.
const ROLL1: f64 = 3.44;
const ROLL2: f64 = -3.82;

const STRETCHES: [Stretch; 9] = [
    stretch(0.0, 950.0, (0.0, 0.0), (0.0, 0.0)),
    stretch(950.0, 1010.0, (0.0, R1), (0.0, ROLL1)),
    stretch(1010.0, 1360.0, (R1, R1), (ROLL1, ROLL1)),
    stretch(1360.0, 1420.0, (R1, 0.0), (ROLL1, 0.0)),
    stretch(1420.0, 1700.0, (0.0, 0.0), (0.0, 0.0)),
    stretch(1700.0, 1750.0, (0.0, R2), (0.0, ROLL2)),
    stretch(1750.0, 2000.0, (R2, R2), (ROLL2, ROLL2)),
    stretch(2000.0, 2050.0, (R2, 0.0), (ROLL2, 0.0)),
    stretch(2050.0, LENGTH, (0.0, 0.0), (0.0, 0.0)),
];

/// How steep the line is at some places; between them it changes evenly.
const GRADES: [(f64, f64); 12] = [
    (0.0, 0.0),
    (980.0, 0.0),
    (1020.0, 0.008),
    (1500.0, 0.008),
    (1540.0, 0.0),
    (1580.0, 0.0),
    (1620.0, 0.010),
    (1960.0, 0.010),
    (2000.0, 0.0),
    (2230.0, 0.0),
    (2270.0, -0.006),
    (2800.0, -0.006),
];
/// Level again from here on.
const LEVEL: f64 = 2840.0;

/// The line at one place.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    /// The axis of the track, at the height of the rail foot.
    pub at: V3,
    /// Level, towards station B.
    pub ahead: V3,
    /// Level, to the right of that.
    pub right: V3,
    /// Metres up for a metre ahead.
    pub grade: f64,
    /// From `+z` towards `+x`, radians.
    pub heading: f64,
    /// Degrees, above 0 with the right rail lower.
    pub roll: f64,
}

impl Place {
    /// A point beside the line and above the rail foot.
    pub fn beside(&self, right: f64, up: f64) -> V3 {
        self.at + self.right * right + v(0.0, up, 0.0)
    }

    /// Which way the track goes, climbing as it does.
    pub fn along(&self) -> V3 {
        v(self.ahead.x, self.grade, self.ahead.z)
    }
}

/// The course of the line.
#[derive(Clone, Debug)]
pub struct Line {
    /// The place and heading at the start of every stretch.
    starts: Vec<(V3, f64)>,
}

impl Default for Line {
    fn default() -> Self {
        Self::new()
    }
}

impl Line {
    pub fn new() -> Self {
        let mut starts = vec![(START, 0.0)];
        for s in &STRETCHES {
            let last = starts[starts.len() - 1];
            starts.push(Self::run(s, last, s.to));
        }
        Self { starts }
    }

    fn turned(s: &Stretch, d: f64) -> f64 {
        s.bend.0 * d + (s.bend.1 - s.bend.0) * d * d / (2.0 * (s.to - s.from))
    }

    /// Follows a stretch from its start to `to`.
    fn run(s: &Stretch, (start, heading): (V3, f64), to: f64) -> (V3, f64) {
        let d = to - s.from;
        if s.bend == (0.0, 0.0) {
            return (start + v(sin(heading), 0.0, cos(heading)) * d, heading);
        }
        // Simpson's rule in steps of about two metres is exact to far less than a micrometre here
        let n = ((d / 2.0).ceil() as usize).max(1);
        let h = d / n as f64;
        let way = |x: f64| {
            let a = heading + Self::turned(s, x);
            v(sin(a), 0.0, cos(a))
        };
        let mut at = start;
        for i in 0..n {
            let x = i as f64 * h;
            at += (way(x) + way(x + h * 0.5) * 4.0 + way(x + h)) * (h / 6.0);
        }
        (at, heading + Self::turned(s, d))
    }

    fn grade(s: f64) -> f64 {
        let table = GRADES.iter().copied().chain([(LEVEL, 0.0)]);
        let mut last = GRADES[0];
        for next in table {
            if s < next.0 {
                let t = ((s - last.0) / (next.0 - last.0)).max(0.0);
                return last.1 + (next.1 - last.1) * t;
            }
            last = next;
        }
        0.0
    }

    /// How much higher than at the start.
    fn climb(s: f64) -> f64 {
        let mut up = 0.0;
        let mut last = GRADES[0];
        for next in GRADES.iter().copied().chain([(LEVEL, 0.0)]).skip(1) {
            let to = next.0.min(s);
            if to <= last.0 {
                break;
            }
            up += (last.1 + Self::grade(to)) * 0.5 * (to - last.0);
            last = next;
        }
        up
    }

    /// The line at a distance from its start. Before the start and after the end it goes on straight.
    pub fn at(&self, s: f64) -> Place {
        let i = STRETCHES.iter().rposition(|t| t.from <= s).unwrap_or(0);
        let t = &STRETCHES[i];
        let (mut at, heading) = Self::run(t, self.starts[i], s);
        at.y = START.y + Self::climb(s);
        let ahead = v(sin(heading), 0.0, cos(heading));
        let share = ((s - t.from) / (t.to - t.from)).clamp(0.0, 1.0);
        Place {
            at,
            ahead,
            right: v(-ahead.z, 0.0, ahead.x),
            grade: Self::grade(s),
            heading,
            roll: t.roll.0 + (t.roll.1 - t.roll.0) * share,
        }
    }

    /// A point beside the line, `up` above the rail foot.
    pub fn beside(&self, s: f64, right: f64, up: f64) -> V3 {
        self.at(s).beside(right, up)
    }

    /// Whether the line is straight and evenly steep between two places.
    pub fn straight(from: f64, to: f64) -> bool {
        let bend = STRETCHES
            .iter()
            .any(|t| t.bend != (0.0, 0.0) && t.from < to && t.to > from);
        let corner = GRADES
            .iter()
            .copied()
            .chain([(LEVEL, 0.0)])
            .collect::<Vec<_>>()
            .windows(2)
            .any(|w| w[0].1 != w[1].1 && w[0].0 < to && w[1].0 > from);
        !bend && !corner
    }

    /// Where the curves begin and end, and the changes of the grade.
    pub fn marks() -> Vec<f64> {
        let mut out: Vec<f64> = STRETCHES.iter().map(|t| t.from).collect();
        out.extend(GRADES.iter().map(|g| g.0));
        out.extend([LEVEL, LENGTH]);
        out.sort_by(f64::total_cmp);
        out.dedup();
        out
    }

    /// The highest speed the curves and the stations allow at a place, km/h.
    pub fn limit(s: f64) -> f64 {
        match s {
            s if s < 800.0 => 60.0,
            s if s < 1700.0 => 80.0,
            s if s < 2050.0 => 70.0,
            s if s < 2950.0 => 80.0,
            _ => 60.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_is_smooth() {
        let line = Line::new();
        let mut s = 0.0;
        while s < LENGTH {
            let (a, b) = (line.at(s), line.at(s + 1.0));
            assert!(((b.at - a.at).length() - 1.0).abs() < 1e-3, "at {s}");
            assert!((b.heading - a.heading).abs() < 0.0025, "at {s}");
            assert!((b.roll - a.roll).abs() < 0.08, "at {s}");
            let up = (b.at.y - a.at.y) - (a.grade + b.grade) * 0.5;
            assert!(up.abs() < 1e-9, "at {s}: {up}");
            s += 1.0;
        }
    }

    #[test]
    fn it_climbs_and_comes_down() {
        let line = Line::new();
        assert_eq!(line.at(500.0).at.y, 0.2);
        // 0.008 over 520 m with half of the bends, 0.010 over 380 m
        assert!((line.at(1560.0).at.y - (0.2 + 4.16)).abs() < 1e-9);
        assert!((line.at(2100.0).at.y - (0.2 + 4.16 + 3.8)).abs() < 1e-9);
        assert!((line.at(3400.0).at.y - (0.2 + 7.96 - 3.42)).abs() < 1e-9);
    }

    #[test]
    fn right_curves_lean_to_the_right() {
        let line = Line::new();
        let (a, b) = (line.at(1100.0), line.at(1200.0));
        assert!((b.at - a.at).dot(a.right) > 0.0 && a.roll > 0.0);
        let (a, b) = (line.at(1800.0), line.at(1900.0));
        assert!((b.at - a.at).dot(a.right) < 0.0 && a.roll < 0.0);
        // looking along +z, the right hand is towards -x
        assert_eq!(line.at(0.0).right, v(-1.0, 0.0, 0.0));
    }
}
