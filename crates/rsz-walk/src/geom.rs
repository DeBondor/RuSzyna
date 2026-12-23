// SPDX-License-Identifier: MPL-2.0
//! Boxes, triangles and the few exact questions the walker asks of them.
//!
//! The body of a person is upright, so its contact with a triangle is a question in two dimensions: the triangle is cut to
//! the heights the body takes and seen from above ([`Flat`]). A wall becomes a line, a table top a polygon, and the push away
//! from them is always horizontal, which is what keeps people from being lifted or squeezed through a floor.

use rsz_core::glam::{DQuat, DVec2, DVec3};
use rsz_core::{Pose, math};
use serde::{Deserialize, Serialize};

/// The horizontal part of a vector: `x` and `z`.
pub fn flat(v: DVec3) -> DVec2 {
    DVec2::new(v.x, v.z)
}

/// A horizontal place at a height.
pub fn lift(v: DVec2, y: f64) -> DVec3 {
    DVec3::new(v.x, y, v.y)
}

/// A box along the axes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Aabb {
    /// The lowest corner.
    pub min: DVec3,
    /// The highest corner.
    pub max: DVec3,
}

impl Aabb {
    /// The box of nothing: growing it by a point gives the box of that point.
    pub const EMPTY: Aabb = Aabb {
        min: DVec3::INFINITY,
        max: DVec3::NEG_INFINITY,
    };

    /// From the lowest corner to the highest. Not in order, it is an empty box.
    pub fn new(min: DVec3, max: DVec3) -> Self {
        Self { min, max }
    }

    /// The box of some points.
    pub fn of(points: impl IntoIterator<Item = DVec3>) -> Self {
        points.into_iter().fold(Self::EMPTY, Self::with)
    }

    /// This box, grown to hold a point.
    pub fn with(self, point: DVec3) -> Self {
        Self {
            min: self.min.min(point),
            max: self.max.max(point),
        }
    }

    /// The box around both.
    pub fn union(self, other: Aabb) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    /// The box grown by this much at every side.
    pub fn inflate(self, by: DVec3) -> Self {
        Self {
            min: self.min - by,
            max: self.max + by,
        }
    }

    /// Whether there is nothing in it.
    pub fn is_empty(&self) -> bool {
        !(self.min.cmple(self.max).all())
    }

    /// Whether they share a point.
    pub fn intersects(&self, other: &Aabb) -> bool {
        self.min.cmple(other.max).all() && other.min.cmple(self.max).all()
    }

    /// Whether a point is in it or on its side.
    pub fn contains(&self, point: DVec3) -> bool {
        self.min.cmple(point).all() && point.cmple(self.max).all()
    }

    /// The middle.
    pub fn center(&self) -> DVec3 {
        (self.min + self.max) * 0.5
    }

    /// From the lowest corner to the highest.
    pub fn size(&self) -> DVec3 {
        self.max - self.min
    }

    /// The eight corners.
    pub fn corners(&self) -> [DVec3; 8] {
        std::array::from_fn(|i| {
            DVec3::new(
                if i & 1 == 0 { self.min.x } else { self.max.x },
                if i & 2 == 0 { self.min.y } else { self.max.y },
                if i & 4 == 0 { self.min.z } else { self.max.z },
            )
        })
    }

    /// The box, in the frame the pose is given in, which holds this box of the frame of the pose.
    pub fn to_parent(&self, pose: &Pose) -> Aabb {
        let (center, half) = (pose.to_parent(self.center()), self.size() * 0.5);
        let reach = (pose.rotation * DVec3::X * half.x).abs()
            + (pose.rotation * DVec3::Y * half.y).abs()
            + (pose.rotation * DVec3::Z * half.z).abs();
        Aabb::new(center - reach, center + reach)
    }
}

/// The horizontal unit vector of a yaw, as `x` and `z`.
pub fn direction(yaw: f64) -> DVec2 {
    DVec2::new(math::sin(yaw), math::cos(yaw))
}

/// The yaw of a horizontal vector, 0 for `+z` and growing towards `+x`.
pub fn yaw_of(way: DVec2) -> f64 {
    math::atan2(way.x, way.y)
}

/// A rotation around a unit vector. `glam` asks the system for sines, which differ from one to the next.
pub fn about(axis: DVec3, angle: f64) -> DQuat {
    let half = 0.5 * angle;
    DQuat::from_vec4((axis * math::sin(half)).extend(math::cos(half)))
}

/// The poses are always rotations and never scale, so the inverse is this simple.
pub fn inverse(pose: &Pose) -> Pose {
    let rotation = pose.rotation.inverse();
    Pose {
        position: rotation * -pose.position,
        rotation,
    }
}

/// A pose given in the frame of another one, in the frame that one is given in.
pub fn compose(outer: &Pose, inner: &Pose) -> Pose {
    Pose {
        position: outer.to_parent(inner.position),
        rotation: (outer.rotation * inner.rotation).normalize(),
    }
}

/// The unit normal turned upwards. `None` for a triangle without an area.
pub fn up_normal(t: &[DVec3; 3]) -> Option<DVec3> {
    let n = (t[1] - t[0]).cross(t[2] - t[0]);
    let length = n.length();
    (length > 1e-12).then(|| if n.y < 0.0 { -n / length } else { n / length })
}

/// The part of a triangle between two heights, seen from above: a convex polygon, which for a wall is just a line.
#[derive(Clone, Copy, Debug)]
pub struct Flat {
    points: [DVec2; 8],
    len: usize,
    solid: bool,
}

impl Flat {
    /// A wall seen from above.
    pub fn line(a: DVec2, b: DVec2) -> Self {
        let mut points = [DVec2::ZERO; 8];
        points[0] = a;
        points[1] = b;
        Self {
            points,
            len: 2,
            solid: false,
        }
    }

    /// Cuts a triangle to the heights between `low` and `high`. `None` when it only touches them.
    pub fn cut(t: &[DVec3; 3], low: f64, high: f64) -> Option<Self> {
        const TOUCH: f64 = 1e-4;
        let (min, max) = (t[0].y.min(t[1].y).min(t[2].y), t[0].y.max(t[1].y).max(t[2].y));
        if max <= low + TOUCH || min >= high - TOUCH || high <= low {
            return None;
        }
        let mut points = [DVec3::ZERO; 8];
        points[..3].copy_from_slice(t);
        let mut len = 3;
        if min < low {
            len = clip(&mut points, len, |p| p.y - low);
        }
        if max > high {
            len = clip(&mut points, len, |p| high - p.y);
        }
        if len == 0 {
            return None;
        }
        let points = points.map(flat);
        let mut area = 0.0;
        for i in 1..len.saturating_sub(1) {
            area += (points[i] - points[0]).perp_dot(points[i + 1] - points[0]);
        }
        Some(Self {
            points,
            len,
            solid: area.abs() > 1e-9,
        })
    }

    /// The corners, one after the other around the edge.
    pub fn points(&self) -> &[DVec2] {
        &self.points[..self.len]
    }

    fn edges(&self) -> impl Iterator<Item = (DVec2, DVec2)> + '_ {
        let n = if self.len == 2 { 1 } else { self.len };
        (0..n).map(move |i| (self.points[i], self.points[(i + 1) % self.len]))
    }

    /// Whether a place is within the polygon. Never true of a wall.
    pub fn holds(&self, p: DVec2) -> bool {
        if !self.solid {
            return false;
        }
        let (mut left, mut right) = (false, false);
        for (a, b) in self.edges() {
            let side = (b - a).perp_dot(p - a);
            left |= side > 0.0;
            right |= side < 0.0;
        }
        !(left && right)
    }

    /// The closest place of the outline.
    pub fn nearest(&self, p: DVec2) -> DVec2 {
        let mut best = (f64::INFINITY, self.points[0]);
        for (a, b) in self.edges() {
            let q = nearest_on_line(a, b, p);
            let d = (q - p).length_squared();
            if d < best.0 {
                best = (d, q);
            }
        }
        best.1
    }

    /// How far a place is; 0 within the polygon.
    pub fn distance(&self, p: DVec2) -> f64 {
        if self.holds(p) {
            0.0
        } else {
            (self.nearest(p) - p).length()
        }
    }

    /// Whether the way from `a` to `b` passes through.
    pub fn crossed(&self, a: DVec2, b: DVec2) -> bool {
        self.holds(b) || self.edges().any(|(p, q)| lines_cross(p, q, a, b))
    }
}

/// Cuts away the part of a polygon where `side` is negative. Returns how many points are left.
fn clip(points: &mut [DVec3; 8], len: usize, side: impl Fn(DVec3) -> f64) -> usize {
    let input = *points;
    let mut out = 0;
    for i in 0..len {
        let (a, b) = (input[i], input[(i + 1) % len]);
        let (da, db) = (side(a), side(b));
        if da >= 0.0 && out < 8 {
            points[out] = a;
            out += 1;
        }
        if (da >= 0.0) != (db >= 0.0) && out < 8 {
            points[out] = a + (b - a) * (da / (da - db));
            out += 1;
        }
    }
    out
}

/// The part of a triangle within a rectangle seen from above, as the lowest and the highest height of it.
pub fn heights_over(t: &[DVec3; 3], min: DVec2, max: DVec2) -> Option<(f64, f64)> {
    let mut points = [DVec3::ZERO; 8];
    points[..3].copy_from_slice(t);
    let mut len = clip(&mut points, 3, |p| p.x - min.x);
    len = clip(&mut points, len, |p| max.x - p.x);
    len = clip(&mut points, len, |p| p.z - min.y);
    len = clip(&mut points, len, |p| max.y - p.z);
    (len > 0).then(|| {
        points[..len]
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), p| {
                (low.min(p.y), high.max(p.y))
            })
    })
}

/// The place of the line from `a` to `b` closest to `p`.
pub fn nearest_on_line(a: DVec2, b: DVec2, p: DVec2) -> DVec2 {
    let ab = b - a;
    let l = ab.length_squared();
    if l < 1e-18 {
        return a;
    }
    a + ab * ((p - a).dot(ab) / l).clamp(0.0, 1.0)
}

fn lines_cross(p: DVec2, q: DVec2, a: DVec2, b: DVec2) -> bool {
    let (pq, ab) = (q - p, b - a);
    let (s1, s2) = (pq.perp_dot(a - p), pq.perp_dot(b - p));
    let (s3, s4) = (ab.perp_dot(p - a), ab.perp_dot(q - a));
    s1 * s2 < 0.0 && s3 * s4 <= 0.0
}

/// The height of the lowest point of a ball let down onto a triangle along the vertical through `center`. `None` when
/// the ball passes by.
///
/// It is the largest value over the triangle of a concave function, so it changes without a jump while the ball moves, also from
/// one triangle to the next. That is what makes a flight of stairs or the seam of two meshes smooth to walk on.
pub fn ball_rest(t: &[DVec3; 3], normal: DVec3, center: DVec2, radius: f64) -> Option<f64> {
    if normal.y > 1e-3 {
        let touch = center - radius * flat(normal);
        if holds_flat(t, touch) {
            let up = radius - normal.x * (center.x - t[0].x) - normal.z * (center.y - t[0].z);
            return Some(t[0].y + up / normal.y - radius);
        }
    }
    let mut best = f64::NEG_INFINITY;
    for i in 0..3 {
        let (a, b) = (t[i], t[(i + 1) % 3]);
        let run = flat(b - a);
        let length = run.length();
        if length < 1e-9 {
            let d2 = (flat(a) - center).length_squared();
            if d2 <= radius * radius {
                best = best.max(a.y.max(b.y) + (radius * radius - d2).sqrt());
            }
            continue;
        }
        let along = run / length;
        let to = center - flat(a);
        let foot = to.dot(along);
        let half2 = radius * radius - (to - along * foot).length_squared();
        if half2 < 0.0 {
            continue;
        }
        let half = half2.sqrt();
        let (from, until) = ((foot - half).max(0.0), (foot + half).min(length));
        if from > until {
            continue;
        }
        let slope = (b.y - a.y) / length;
        let s = (foot + slope * half / (1.0 + slope * slope).sqrt()).clamp(from, until);
        best = best.max(a.y + slope * s + (half2 - (s - foot) * (s - foot)).max(0.0).sqrt());
    }
    best.is_finite().then_some(best - radius)
}

fn holds_flat(t: &[DVec3; 3], p: DVec2) -> bool {
    let (a, b, c) = (flat(t[0]), flat(t[1]), flat(t[2]));
    let s = [
        (b - a).perp_dot(p - a),
        (c - b).perp_dot(p - b),
        (a - c).perp_dot(p - c),
    ];
    s.iter().all(|v| *v >= 0.0) || s.iter().all(|v| *v <= 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_core::glam::DQuat;

    fn floor(y: f64) -> [DVec3; 3] {
        [
            DVec3::new(-2.0, y, -2.0),
            DVec3::new(2.0, y, -2.0),
            DVec3::new(-2.0, y, 2.0),
        ]
    }

    #[test]
    fn a_wall_becomes_a_line_and_a_table_a_polygon() {
        let wall = [
            DVec3::new(1.0, 0.0, -1.0),
            DVec3::new(1.0, 0.0, 1.0),
            DVec3::new(1.0, 2.0, 0.0),
        ];
        let cut = Flat::cut(&wall, 0.35, 1.7).unwrap();
        assert!(!cut.holds(DVec2::new(1.0, 0.0)));
        assert!((cut.distance(DVec2::ZERO) - 1.0).abs() < 1e-12);
        assert!(cut.crossed(DVec2::ZERO, DVec2::new(1.5, 0.0)));
        assert!(!cut.crossed(DVec2::ZERO, DVec2::new(0.9, 0.0)));
        // the cut at 0.35 is narrower than the base
        assert!(!cut.crossed(DVec2::new(0.0, 0.95), DVec2::new(1.5, 0.95)));

        let table = Flat::cut(&floor(0.8), 0.35, 1.7).unwrap();
        assert!(table.holds(DVec2::new(-1.0, -1.0)));
        assert_eq!(table.distance(DVec2::new(-1.0, -1.0)), 0.0);
        assert!(table.crossed(DVec2::new(-3.0, -1.0), DVec2::new(-1.0, -1.0)));
        assert!(
            Flat::cut(&floor(0.35), 0.35, 1.7).is_none(),
            "touching is not contact"
        );
        assert!(Flat::cut(&floor(1.7), 0.35, 1.7).is_none());
    }

    #[test]
    fn a_ball_rests_on_a_floor_an_edge_and_a_slope() {
        let t = floor(1.0);
        let n = up_normal(&t).unwrap();
        assert!((ball_rest(&t, n, DVec2::new(-1.0, -1.0), 0.2).unwrap() - 1.0).abs() < 1e-12);
        // 0.1 past the edge at x = -2 it hangs lower, and past its radius it falls
        let h = ball_rest(&t, n, DVec2::new(-2.1, -1.0), 0.2).unwrap();
        assert!((h - (1.0 - 0.2 + (0.04_f64 - 0.01).sqrt())).abs() < 1e-12);
        assert!(ball_rest(&t, n, DVec2::new(-2.21, -1.0), 0.2).is_none());

        let turn = DQuat::from_rotation_z(0.4);
        let slope = t.map(|p| turn * (p - DVec3::Y));
        let n = up_normal(&slope).unwrap();
        let h = ball_rest(&slope, n, DVec2::new(-0.5, -0.5), 0.2).unwrap();
        let expected = -0.5 * 0.4_f64.tan() + 0.2 / 0.4_f64.cos() - 0.2;
        assert!((h - expected).abs() < 1e-12, "{h} {expected}");
    }

    #[test]
    fn a_ball_rolls_over_an_edge_without_a_jump() {
        // the same function by brute force over the points of the triangle
        let t = [
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(1.0, 0.5, 0.2),
            DVec3::new(0.3, -0.2, 0.9),
        ];
        let n = up_normal(&t).unwrap();
        let r = 0.3;
        let mut last: Option<f64> = None;
        for i in 0..400 {
            let c = DVec2::new(-0.4 + 0.005 * f64::from(i), 0.3);
            let exact = ball_rest(&t, n, c, r);
            let mut brute = f64::NEG_INFINITY;
            for u in 0..=60 {
                for v in 0..=(60 - u) {
                    let p =
                        t[0] + (t[1] - t[0]) * (f64::from(u) / 60.0) + (t[2] - t[0]) * (f64::from(v) / 60.0);
                    let d2 = (flat(p) - c).length_squared();
                    if d2 <= r * r {
                        brute = brute.max(p.y + (r * r - d2).sqrt() - r);
                    }
                }
            }
            if let Some(e) = exact {
                assert!(e >= brute - 1e-9, "{e} below {brute} at {c}");
                if brute.is_finite() && brute > e.min(-0.2) {
                    assert!(e - brute < 0.02, "{e} above {brute} at {c}");
                }
                if let Some(l) = last {
                    assert!((e - l).abs() < 0.06, "a jump at {c}: {l} {e}");
                }
            }
            last = exact;
        }
    }

    #[test]
    fn heights_over_a_cell() {
        let (low, high) = heights_over(&floor(1.0), DVec2::ZERO, DVec2::splat(0.1)).unwrap();
        assert_eq!((low, high), (1.0, 1.0));
        assert!(heights_over(&floor(1.0), DVec2::splat(1.5), DVec2::splat(1.6)).is_none());
    }

    #[test]
    fn poses_invert_and_compose() {
        let a = Pose {
            position: DVec3::new(90_000.0, 200.0, -40_000.0),
            rotation: DQuat::from_rotation_y(1.0) * DQuat::from_rotation_z(0.1),
        };
        let p = DVec3::new(1.0, 2.0, 3.0);
        assert!((inverse(&a).to_parent(a.to_parent(p)) - p).length() < 1e-9);
        let there = compose(&inverse(&a), &a);
        assert!(there.position.length() < 1e-9 && (there.to_parent(p) - p).length() < 1e-9);
        let b = Aabb::new(DVec3::splat(-1.0), DVec3::splat(1.0));
        let turned = b.to_parent(&Pose {
            position: DVec3::ZERO,
            rotation: DQuat::from_rotation_y(std::f64::consts::FRAC_PI_4),
        });
        assert!((turned.max.x - 2.0_f64.sqrt()).abs() < 1e-9 && (turned.max.y - 1.0).abs() < 1e-9);
    }
}
