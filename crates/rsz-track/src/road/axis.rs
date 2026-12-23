// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Road.cpp, world/RoadPoint.cpp, world/RoadRough.cpp
//! The axis of a road, a cubic Bezier curve as the paths of the tracks are, and lines beside it.

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::math;
use rsz_scenery::Stretch;

use crate::num::{clamp, lerp, lerp32};

/// The samples the distances along an axis are measured by.
const AXIS_SAMPLES: usize = 64;
/// The same of a path a place is looked for on.
const PATH_SAMPLES: usize = 32;

/// A point seen from above.
pub(crate) fn plan(point: DVec3) -> DVec2 {
    DVec2::new(point.x, point.z)
}

/// The direction to the left of a direction, level.
pub(crate) fn left_of(direction: DVec3) -> DVec3 {
    DVec3::new(direction.z, 0.0, -direction.x)
}

/// A cross-section of a road.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// On the axis.
    pub position: DVec3,
    /// The direction of the axis, a unit vector.
    pub tangent: DVec3,
    /// Across the road to its left, tilted by the roll; a unit vector.
    pub left: DVec3,
    /// The roll, radians: positive lowers the right side.
    pub roll: f64,
}

/// The axis of a road.
#[derive(Clone, Debug, PartialEq)]
pub struct Axis {
    points: [DVec3; 4],
    rolls: [f64; 2],
    radius: f64,
    curved: bool,
    /// The distances along it for even values of its parameter.
    stations: Vec<f64>,
}

fn control_points(path: &Stretch) -> ([DVec3; 4], bool) {
    let (start, end) = (path.start, path.end);
    let curved = path.control1 != DVec3::ZERO || path.control2 != DVec3::ZERO;
    let points = if curved {
        [start, start + path.control1, end + path.control2, end]
    } else {
        // a straight has its control points in the thirds of it, as the tracks do
        let third = (end - start) / 3.0;
        [start, start + third, end - third, end]
    };
    (points, curved)
}

pub(crate) fn bezier(p: &[DVec3; 4], t: f64) -> DVec3 {
    let u = 1.0 - t;
    u * u * u * p[0] + 3.0 * u * u * t * p[1] + 3.0 * u * t * t * p[2] + t * t * t * p[3]
}

impl Axis {
    /// The axis a path makes.
    pub fn new(path: &Stretch) -> Self {
        Self::sampled(path, AXIS_SAMPLES)
    }

    /// A lane or another path, for the places on it.
    pub(crate) fn of_path(path: &Stretch) -> Self {
        Self::sampled(path, PATH_SAMPLES)
    }

    fn sampled(path: &Stretch, samples: usize) -> Self {
        let (points, curved) = control_points(path);
        let mut stations = Vec::with_capacity(samples + 1);
        stations.push(0.0);
        let mut previous = points[0];
        let mut length = 0.0;
        for sample in 1..=samples {
            let point = bezier(&points, sample as f64 / samples as f64);
            length += previous.distance(point);
            stations.push(length);
            previous = point;
        }
        Self {
            points,
            rolls: path.roll.map(|roll| f64::from(roll).to_radians()),
            radius: f64::from(path.radius).abs(),
            curved,
            stations,
        }
    }

    fn samples(&self) -> usize {
        self.stations.len() - 1
    }

    /// Its length, metres.
    pub fn length(&self) -> f64 {
        self.stations[self.samples()]
    }

    /// Whether it is a curve.
    pub fn is_curved(&self) -> bool {
        self.curved
    }

    /// The point at a parameter, 0 to 1.
    pub fn point(&self, t: f64) -> DVec3 {
        bezier(&self.points, t)
    }

    fn derivative(&self, t: f64) -> DVec3 {
        let u = 1.0 - t;
        let p = &self.points;
        3.0 * u * u * (p[1] - p[0]) + 6.0 * u * t * (p[2] - p[1]) + 3.0 * t * t * (p[3] - p[2])
    }

    /// Its direction at a parameter, a unit vector.
    pub(crate) fn direction(&self, t: f64) -> DVec3 {
        let direction = self.derivative(t);
        if direction.length_squared() > 1e-12 {
            direction.normalize()
        } else {
            DVec3::Z
        }
    }

    /// Its curvature seen from above, 1/m, positive to the left.
    pub fn curvature(&self, t: f64) -> f64 {
        let p = &self.points;
        let first = self.derivative(t);
        let second = 6.0 * (1.0 - t) * (p[2] - 2.0 * p[1] + p[0]) + 6.0 * t * (p[3] - 2.0 * p[2] + p[1]);
        let squared = first.x * first.x + first.z * first.z;
        if squared < 1e-9 {
            return 0.0;
        }
        (second.x * first.z - second.z * first.x) / (squared * squared.sqrt())
    }

    /// The cross-section at a parameter.
    pub fn frame(&self, t: f64) -> Frame {
        let position = self.point(t);
        let flat = |direction: &DVec3| direction.length_squared() >= 1e-9;
        // a control point right at the end of the curve gives no direction there
        let direction = [
            self.derivative(t),
            self.derivative(clamp(t, 0.01, 0.99)),
            self.points[3] - self.points[0],
        ]
        .into_iter()
        .find(flat)
        .unwrap_or(DVec3::Z);
        let tangent = direction.normalize();
        let across = Some(left_of(tangent))
            .filter(flat)
            .map_or(DVec3::X, DVec3::normalize);
        let roll = lerp(self.rolls[0], self.rolls[1], t);
        Frame {
            position,
            tangent,
            left: across * math::cos(roll) + DVec3::Y * math::sin(roll),
            roll,
        }
    }

    /// The cross-section at a distance from its start.
    pub fn at(&self, distance: f64) -> Frame {
        self.frame(self.parameter(distance))
    }

    /// The control vector of an end of a part of it, from that end.
    fn control(&self, end: usize, from: f64, to: f64) -> DVec3 {
        let p = &self.points;
        if from <= 0.0 && to >= 1.0 {
            return if end == 0 { p[1] - p[0] } else { p[2] - p[3] };
        }
        // a part of a cubic curve is a cubic curve, with the tangents as much shorter as the part is
        if end == 0 {
            self.derivative(from) * ((to - from) / 3.0)
        } else {
            self.derivative(to) * (-(to - from) / 3.0)
        }
    }

    /// The parameter at a distance from its start.
    pub fn parameter(&self, distance: f64) -> f64 {
        // 0 too for what isn't a number
        if distance.is_nan() || distance <= 0.0 {
            return 0.0;
        }
        if distance >= self.length() {
            return 1.0;
        }
        let next = self
            .stations
            .partition_point(|station| *station <= distance)
            .clamp(1, self.samples());
        let (from, to) = (self.stations[next - 1], self.stations[next]);
        let share = if to > from {
            (distance - from) / (to - from)
        } else {
            0.0
        };
        ((next - 1) as f64 + share) / self.samples() as f64
    }

    /// The distance from its start at a parameter.
    pub(crate) fn station(&self, t: f64) -> f64 {
        let position = clamp(t, 0.0, 1.0) * self.samples() as f64;
        let before = (position as usize).min(self.samples() - 1);
        let (from, to) = (self.stations[before], self.stations[before + 1]);
        from + (to - from) * (position - before as f64)
    }

    /// The part of its length which lies before a parameter.
    pub fn fraction(&self, t: f64) -> f64 {
        if t <= 0.0 || self.length() <= 0.0 {
            0.0
        } else if t >= 1.0 {
            1.0
        } else {
            self.station(t) / self.length()
        }
    }

    /// How long the pieces are it is divided into, as for the tracks, metres.
    pub fn step(&self, fidelity: f64) -> f64 {
        if !self.curved {
            return 10.0;
        }
        let fidelity = fidelity.max(1.0);
        let step = if self.radius != 0.0 {
            self.radius * 0.02 / fidelity
        } else {
            self.length() * 0.1
        };
        clamp(step, 2.0 / fidelity, 10.0 / fidelity)
    }

    /// The parameter of its point nearest to a point, seen from above, and how far that is.
    pub(crate) fn nearest(&self, point: DVec3) -> (f64, f64) {
        let target = plan(point);
        let away = |t: f64| plan(self.point(t)).distance(target);
        let samples = self.samples();
        let mut best = 0.0;
        for sample in 1..=samples {
            let t = sample as f64 / samples as f64;
            if away(t) < away(best) {
                best = t;
            }
        }
        let mut step = 1.0 / samples as f64;
        for _ in 0..16 {
            step *= 0.5;
            if best - step >= 0.0 && away(best - step) < away(best) {
                best -= step;
            } else if best + step <= 1.0 && away(best + step) < away(best) {
                best += step;
            }
        }
        (best, away(best))
    }

    /// A line beside a part of it, from one distance from the axis to another, positive to the left, laid the way the axis goes.
    pub(crate) fn beside(&self, path: &Stretch, from: f64, to: f64, offsets: [f64; 2]) -> Stretch {
        let (begin, end) = (self.frame(from), self.frame(to));
        let mut line = Stretch {
            start: begin.position + begin.left * offsets[0],
            end: end.position + end.left * offsets[1],
            ..Stretch::default()
        };
        if self.curved || offsets[0] != offsets[1] {
            // a line beside a bend is shorter or longer than the bend, and so are its control vectors. They go along the axis at both
            // ends, so that a lane meets the next piece without a bend
            let stretch = |offset: f64, frame: &Frame, t: f64| {
                (1.0 - offset * math::cos(frame.roll) * self.curvature(t)).max(0.05)
            };
            line.control1 = self.control(0, from, to) * stretch(offsets[0], &begin, from);
            line.control2 = self.control(1, from, to) * stretch(offsets[1], &end, to);
            // where the roll changes along the road, its sides rise or fall against the axis
            let climb = (offsets[1] * math::sin(end.roll) - offsets[0] * math::sin(begin.roll)) / 3.0;
            line.control1.y += climb;
            line.control2.y -= climb;
        }
        line.roll = [
            if from <= 0.0 {
                path.roll[0]
            } else {
                lerp32(path.roll[0], path.roll[1], from as f32)
            },
            if to >= 1.0 {
                path.roll[1]
            } else {
                lerp32(path.roll[0], path.roll[1], to as f32)
            },
        ];
        if path.radius != 0.0 {
            // the lanes inside of the bend are tighter
            let turn = if self.curvature(0.5 * (from + to)) >= 0.0 {
                1.0
            } else {
                -1.0
            };
            line.radius = (self.radius - turn * 0.5 * (offsets[0] + offsets[1])).max(1.0) as f32;
        }
        line
    }
}

/// How far the taper of a road has got at a part of its length. It starts and ends level, so the pieces of a road meet without a
/// bend in their edges.
pub(crate) fn taper(fraction: f64) -> f64 {
    let t = clamp(fraction, 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A number of -1 to 1 for a square of the plan, always the same.
fn square_noise(x: i32, z: i32) -> f64 {
    let hash = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((z as u32).wrapping_mul(668_265_263));
    let mut hash = (hash ^ (hash >> 13)).wrapping_mul(1_274_126_177);
    hash ^= hash >> 16;
    f64::from(hash & 0xffff) / 32_767.5 - 1.0
}

/// How far an uneven road is up or down at a point, metres: waves of `rough` metres, about `wave` metres long, the same for every
/// piece over the same ground, so that the pieces meet. The traffic goes by the axis.
pub fn rough_lift(point: DVec3, rough: f64, wave: f64) -> f64 {
    let wave = wave.max(0.5);
    // as the plan of the original, of single precision
    let place = [point.x, point.z].map(|at| f64::from(at as f32) / wave);
    let (mut sum, mut height, mut scale) = (0.0, 1.0, 1.0);
    for octave in 0..2 {
        let [x, z] = place.map(|at| at * scale);
        let (column, row) = (x.floor(), z.floor());
        let smooth = |share: f64| share * share * (3.0 - 2.0 * share);
        let (across, along) = (smooth(x - column), smooth(z - row));
        let column = (column as i32).wrapping_add(octave * 131);
        let row = (row as i32).wrapping_add(octave * 71);
        let next = (column.wrapping_add(1), row.wrapping_add(1));
        let low = lerp(square_noise(column, row), square_noise(next.0, row), across);
        let high = lerp(square_noise(column, next.1), square_noise(next.0, next.1), across);
        sum += height * lerp(low, high, along);
        height *= 0.5;
        scale *= 2.3;
    }
    rough * sum / 1.5
}

/// The longest step along and across an uneven road which is drawn, metres, so that its surface, its sides and its markings follow
/// its waves alike: with markings an eighth of the waves. 0: the road is even.
pub fn rough_step(rough: f64, wave: f64, marked: bool) -> f64 {
    if rough <= 0.0 {
        0.0
    } else if marked {
        // a very short wave can't multiply the vertices without end
        (wave / 8.0).max(0.125)
    } else {
        (wave / 4.0).max(0.25)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bend() -> Stretch {
        // a quarter of a circle of 50 m, from along +z to +x: to the left
        const K: f64 = 0.552_284_75 * 50.0;
        Stretch {
            start: DVec3::ZERO,
            control1: DVec3::new(0.0, 0.0, K),
            control2: DVec3::new(-K, 0.0, 0.0),
            end: DVec3::new(50.0, 0.0, 50.0),
            radius: 50.0,
            ..Stretch::default()
        }
    }

    #[test]
    fn a_bend() {
        let axis = Axis::new(&bend());
        assert!((axis.length() - 25.0 * std::f64::consts::PI).abs() < 0.05);
        for t in [0.1, 0.5, 0.9] {
            assert!((axis.curvature(t) - 0.02).abs() < 2e-4, "{}", axis.curvature(t));
        }
        assert_eq!(axis.frame(0.0).left, DVec3::X);
        let half = 0.5 * axis.length();
        let middle = axis.parameter(half);
        assert!((axis.station(middle) - half).abs() < 1e-9 && (axis.fraction(middle) - 0.5).abs() < 1e-9);
        // 10 m outside of its middle
        let (t, away) = axis.nearest(DVec3::new(
            50.0 - 60.0 * 0.5_f64.sqrt(),
            9.0,
            60.0 * 0.5_f64.sqrt(),
        ));
        assert!((t - 0.5).abs() < 1e-3 && (away - 10.0).abs() < 0.05);
        assert_eq!(
            (axis.step(1.0), Axis::new(&Stretch::default()).step(1.0)),
            (2.0, 10.0)
        );
    }

    #[test]
    fn a_lane_beside_a_bend() {
        let axis = Axis::new(&bend());
        // to the left is inside
        let lane = axis.beside(&bend(), 0.0, 1.0, [2.0, 2.0]);
        assert_eq!(lane.radius, 48.0);
        let line = Axis::new(&lane);
        for t in [0.0, 0.3, 0.7, 1.0] {
            let from_centre = plan(line.point(t)).distance(DVec2::new(50.0, 0.0));
            assert!((from_centre - 48.0).abs() < 0.05, "{from_centre}");
        }
        // two parts are the whole
        let first = axis.beside(&bend(), 0.0, 0.4, [2.0, 2.0]);
        let second = axis.beside(&bend(), 0.4, 1.0, [2.0, 2.0]);
        assert!(first.end.distance(second.start) < 1e-12);
        let direction = |path: &Stretch, end: usize| if end == 0 { path.control1 } else { -path.control2 };
        assert!(
            direction(&first, 1)
                .normalize()
                .dot(direction(&second, 0).normalize())
                > 0.999_999
        );
    }

    #[test]
    fn a_rolled_road() {
        let mut path = bend();
        path.roll = [5.0, 5.0];
        let frame = Axis::new(&path).frame(0.0);
        assert!((frame.left.y - math::sin(5_f64.to_radians())).abs() < 1e-12);
    }

    #[test]
    fn the_waves_of_an_uneven_road() {
        let lift = |x: f64, z: f64| rough_lift(DVec3::new(x, 7.0, z), 0.15, 6.0);
        let mut most: f64 = 0.0;
        for step in 0..4000 {
            let x = f64::from(step) * 0.37 - 700.0;
            let (here, next) = (lift(x, 0.3 * x), lift(x + 0.01, 0.3 * x));
            most = most.max(here.abs());
            // no steps in it
            assert!((here - next).abs() < 0.002);
        }
        assert!(most > 0.05 && most <= 0.15);
        for (wave, marked, step) in [
            (6.0, true, 0.75),
            (1.0, true, 0.125),
            (0.5, true, 0.125),
            (1.0, false, 0.25),
            (6.0, false, 1.5),
        ] {
            assert_eq!(rough_step(0.15, wave, marked), step);
        }
        assert_eq!(rough_step(0.0, 6.0, true), 0.0);
    }

    #[test]
    fn a_point_is_no_road_and_breaks_nothing() {
        let axis = Axis::new(&Stretch::default());
        assert_eq!(
            (axis.length(), axis.parameter(1.0), axis.fraction(0.5)),
            (0.0, 1.0, 0.0)
        );
        assert_eq!(axis.frame(0.5).tangent, DVec3::Z);
        assert_eq!(axis.nearest(DVec3::X).1, 1.0);
    }
}
