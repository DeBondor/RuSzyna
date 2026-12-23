// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Fouling.h, world/Fouling.cpp, editor/editorGauge.cpp (widenings)
//! The fouling point of two tracks running apart from a switch, where the W17 marker stands: where their axes are 3.50 m
//! apart, more where a track lies there in a curve under 250 m, or on a cant its cars lean towards the other track on.

use rsz_core::glam::{DVec2, DVec3};

use crate::num::{lerp, plan};

/// Between the axes of the tracks at the fouling point on the straight \[m\].
pub const NOMINAL: f64 = 3.5;
/// The height over the rails the leaning of the cars on a cant is taken at \[m\]: the top of their widest part.
pub const LEAN_HEIGHT: f64 = 3.25;

/// The polyline on each side of a point its radius is taken over \[m\].
const RADIUS_SPAN: f64 = 5.0;
/// Above this radius the polyline is straight \[m\].
const STRAIGHT: f64 = 20_000.0;
/// The radius the table of the widenings goes down to \[m\].
const TABLE_LOWEST: f64 = 150.0;

/// The widening of the gauge from the radius of a curve \[m\], on its inner or its outer side: none from 250 m up, where the
/// gauge includes it, and below 150 m that of 150 m.
pub fn curve_widening(radius: f64, inner: bool) -> f64 {
    if radius <= 0.0 {
        return 0.0;
    }
    let radius = radius.max(TABLE_LOWEST);
    if radius >= 250.0 {
        0.0
    } else if inner {
        (50.0 / radius - 0.185).max(0.0)
    } else {
        (60.0 / radius - 0.225).max(0.0)
    }
}

/// The widening of the gauge at a height \[m\] towards the centre of a curve on its cant, the raise of one rail over the other
/// \[m\]: the cars lean in, the more the higher.
pub fn cant_widening(cant: f64, height: f64) -> f64 {
    cant.abs() * height / 1.5
}

/// The nearest point of a polyline to a point, seen from above.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nearest {
    pub point: DVec3,
    /// To it \[m\].
    pub distance: f64,
    /// The index of the point the segment it lies on starts from.
    pub segment: usize,
}

/// The nearest point of a polyline; the point itself, very far away, for one of less than two points.
pub fn nearest_on(line: &[DVec3], point: DVec3) -> Nearest {
    let mut result = Nearest {
        point,
        distance: f64::MAX,
        segment: 0,
    };
    let from = plan(point);
    for (segment, ends) in line.windows(2).enumerate() {
        let &[start, end] = ends else { continue };
        let a = plan(start);
        let ab = plan(end) - a;
        let length2 = ab.length_squared();
        let t = if length2 > 1e-12 {
            ((from - a).dot(ab) / length2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let distance = (from - (a + ab * t)).length();
        if distance < result.distance {
            result = Nearest {
                point: start.lerp(end, t),
                distance,
                segment,
            };
        }
    }
    result
}

/// From a point of the polyline along it at least so far \[m\], or to its end: the point there and how far it is.
fn reach(line: &[DVec3], index: usize, forward: bool, span: f64) -> (usize, f64) {
    let (mut to, mut length) = (index, 0.0);
    while length < span {
        let next = if forward { to + 1 } else { to.wrapping_sub(1) };
        let (Some(here), Some(there)) = (line.get(to), line.get(next)) else {
            break;
        };
        length += (plan(*there) - plan(*here)).length();
        to = next;
    }
    (to, length)
}

/// The radius of the polyline about one of its points seen from above, none where it is straight, and whether the other point
/// lies on the side of the centre of the curve.
pub fn radius_at(line: &[DVec3], index: usize, other: DVec3) -> Option<(f64, bool)> {
    if line.len() < 3 || index >= line.len() {
        return None;
    }
    // the points before and after it, twice as far on one side at an end of the line
    let (mut low, mut behind) = reach(line, index, false, RADIUS_SPAN);
    let (mut high, mut ahead) = reach(line, index, true, RADIUS_SPAN);
    if behind < RADIUS_SPAN {
        (high, ahead) = reach(line, index, true, 2.0 * RADIUS_SPAN - behind);
    }
    if ahead < RADIUS_SPAN {
        (low, behind) = reach(line, index, false, 2.0 * RADIUS_SPAN - ahead);
    }
    if high < low + 2 {
        return None;
    }
    // the middle one between them, by the length
    let half = 0.5 * (behind + ahead);
    let (mut middle, mut length) = (low, 0.0);
    while middle + 1 < high && length < half {
        length += (plan(line[middle + 1]) - plan(line[middle])).length();
        middle += 1;
    }
    let (a, b, c) = (plan(line[low]), plan(line[middle]), plan(line[high]));
    let bulge = (c - a).perp_dot(b - a);
    if bulge.abs() < 1e-9 {
        return None;
    }
    let radius = (b - a).length() * (c - b).length() * (c - a).length() / (2.0 * bulge.abs());
    if radius > STRAIGHT {
        return None;
    }
    // the middle point bulges away from the centre: the other point is on the inner side when it lies across the chord
    Some((radius, (c - a).perp_dot(plan(other) - a) * bulge < 0.0))
}

/// The widening of the gauge of the polyline at one of its points towards another point \[m\]: from its radius there, and from
/// its cant when the cars lean towards the point. The cant is positive with the cars leaning to the left of the way the line
/// runs.
pub fn widening_at(line: &[DVec3], index: usize, other: DVec3, cant: f64) -> f64 {
    let curve = radius_at(line, index, other).map_or(0.0, |(radius, inner)| curve_widening(radius, inner));
    let (Some(here), true) = (line.get(index), cant != 0.0 && line.len() >= 2) else {
        return curve;
    };
    let before = line[index.saturating_sub(1)];
    let after = line.get(index + 1).unwrap_or(here);
    let way = plan(*after) - plan(before);
    // positive on the left, as the cars lean with a positive cant
    let left = DVec2::new(-way.y, way.x);
    let towards = (plan(other) - plan(*here)).dot(left) * cant > 0.0;
    curve
        + if towards {
            cant_widening(cant, LEAN_HEIGHT)
        } else {
            0.0
        }
}

/// A fouling point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fouling {
    /// On the axis of the main track.
    pub main: DVec3,
    /// On the axis of the branch.
    pub branch: DVec3,
    /// Along the branch towards the start of the switch, seen from above.
    pub back: DVec2,
    /// Between the axes there: the nominal spacing with the widenings \[m\].
    pub spacing: f64,
    /// Of it from the cant \[m\].
    pub cant: f64,
}

/// An axis of a track from the start of a switch on: points a metre or so apart, and the cant at each, as [`widening_at`] takes
/// it, none when there are fewer.
#[derive(Clone, Copy, Debug)]
pub struct Axis<'a> {
    pub points: &'a [DVec3],
    pub cant: &'a [f64],
}

impl<'a> From<&'a [DVec3]> for Axis<'a> {
    fn from(points: &'a [DVec3]) -> Self {
        Self { points, cant: &[] }
    }
}

impl Axis<'_> {
    fn cant_at(&self, index: usize) -> f64 {
        self.cant.get(index).copied().unwrap_or(0.0)
    }
}

/// The fouling point of two tracks running apart, if they get so far apart. `nominal` is the spacing on the straight.
pub fn find(main: Axis<'_>, branch: Axis<'_>, nominal: f64) -> Option<Fouling> {
    if main.points.len() < 2 || branch.points.len() < 2 {
        return None;
    }
    // how far the axes are apart at a point of the branch over what they have to be there, what they have to be, and how much
    // of that is from the cant
    let excess = |index: usize| {
        let at = branch.points[index];
        let foot = nearest_on(main.points, at);
        let widening = widening_at(branch.points, index, foot.point, 0.0);
        let other = widening_at(main.points, foot.segment, at, 0.0);
        let lean = widening_at(branch.points, index, foot.point, branch.cant_at(index)) - widening
            + widening_at(main.points, foot.segment, at, main.cant_at(foot.segment))
            - other;
        let wanted = nominal + widening + other + lean;
        (foot.distance - wanted, wanted, lean)
    };
    let mut before = excess(0);
    for index in 1..branch.points.len() {
        let now = excess(index);
        if now.0 < 0.0 {
            before = now;
            continue;
        }
        let share = if before.0 < 0.0 {
            before.0 / (before.0 - now.0)
        } else {
            1.0
        };
        let (last, here) = (branch.points[index - 1], branch.points[index]);
        let at = last.lerp(here, share);
        let back = plan(last - here);
        return Some(Fouling {
            main: nearest_on(main.points, at).point,
            branch: at,
            back: if back.length() > 1e-9 {
                back.normalize()
            } else {
                DVec2::Y
            },
            spacing: lerp(before.1, now.1, share),
            cant: lerp(before.2, now.2, share),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use rsz_core::math;

    use super::*;
    use crate::num::{near, near_eps};

    /// The axis from the origin along z, a point each metre; radius 0 straight, else a curve towards +x or, below 0, -x.
    fn axis(radius: f64, slope: f64) -> Vec<DVec3> {
        (0..=150)
            .map(|metre| {
                let s = f64::from(metre);
                if radius == 0.0 {
                    let along = s / (1.0 + slope * slope).sqrt();
                    DVec3::new(along * slope, 0.0, along)
                } else {
                    let r = radius.abs();
                    DVec3::new(
                        radius.signum() * r * (1.0 - math::cos(s / r)),
                        0.0,
                        r * math::sin(s / r),
                    )
                }
            })
            .collect()
    }

    fn found(main: &[DVec3], main_cant: &[f64], branch: &[DVec3], branch_cant: &[f64]) -> Fouling {
        let main = Axis {
            points: main,
            cant: main_cant,
        };
        find(
            main,
            Axis {
                points: branch,
                cant: branch_cant,
            },
            NOMINAL,
        )
        .expect("they run apart")
    }

    #[test]
    fn the_widening_from_the_radius_is_that_of_the_table() {
        assert!(near(curve_widening(200.0, true), 50.0 / 200.0 - 0.185));
        assert!(near(curve_widening(200.0, false), 60.0 / 200.0 - 0.225));
        assert!(near(curve_widening(180.0, false), 60.0 / 180.0 - 0.225));
        assert_eq!(curve_widening(250.0, true), 0.0);
        assert_eq!(curve_widening(300.0, false), 0.0);
        assert_eq!(curve_widening(0.0, false), 0.0);
        // the table ends at 150 m: the sharper curves get its value there
        assert!(near(curve_widening(40.0, true), 50.0 / 150.0 - 0.185));
        assert!(near(curve_widening(100.0, false), 60.0 / 150.0 - 0.225));
    }

    #[test]
    fn a_branch_fouls_where_the_axes_are_3_50_m_apart() {
        let place = found(&axis(0.0, 0.0), &[], &axis(0.0, 1.0 / 9.0), &[]);
        assert!(near(place.spacing, 3.5));
        assert!(near_eps(place.main.z, 31.5, 0.002) && near_eps(place.branch.x, 3.5, 0.002));
        assert!(place.back.y < -0.99);
        // in a curve of 300 m, which the gauge includes
        let place = found(&axis(0.0, 0.0), &[], &axis(300.0, 0.0), &[]);
        assert!(near(place.spacing, 3.5));
        assert!(near_eps(
            place.main.z,
            (300.0f64 * 300.0 - 296.5 * 296.5).sqrt(),
            0.002
        ));
        assert!(find(axis(0.0, 0.0)[..].into(), axis(0.0, 0.01)[..].into(), NOMINAL).is_none());
    }

    #[test]
    fn a_curve_under_250_m_adds_its_widening_on_the_side_of_the_other_track() {
        // the straight track lies on the outer side of the curve of the branch
        let place = found(&axis(0.0, 0.0), &[], &axis(200.0, 0.0), &[]);
        let wanted = 3.5 + 60.0 / 200.0 - 0.225;
        assert!(near_eps(place.spacing, wanted, 0.001) && near_eps(place.branch.x, wanted, 0.002));
        let along = (200.0f64 * 200.0 - (200.0 - wanted) * (200.0 - wanted)).sqrt();
        assert!(near_eps(place.main.z, along, 0.002));
        // both in curves: the branch inside the curve of the main track, both widenings summed
        let place = found(&axis(200.0, 0.0), &[], &axis(180.0, 0.0), &[]);
        let wanted = 3.5 + (50.0 / 200.0 - 0.185) + (60.0 / 180.0 - 0.225);
        assert!(near_eps(place.spacing, wanted, 0.001));
        let off = 200.0 - math::hypot(place.branch.x - 200.0, place.branch.z);
        assert!(near_eps(off, wanted, 0.003));
        // off a track curving away from it
        let place = found(&axis(-200.0, 0.0), &[], &axis(0.0, 1.0 / 9.0), &[]);
        assert!(near_eps(place.spacing, 3.5 + 60.0 / 200.0 - 0.225, 0.001));
    }

    #[test]
    fn the_cars_lean_on_a_cant_towards_the_other_track_at_any_radius() {
        // the curves turn to the right: their cant lowers the right rail, negative; positive the other way round
        let (cant, against) = (vec![-0.1; 200], vec![0.1; 200]);
        let lean = 0.1 * LEAN_HEIGHT / 1.5;
        assert!(near(cant_widening(-0.1, LEAN_HEIGHT), lean));
        // the branch inside the curve of the main track, which leans towards it
        let place = found(&axis(200.0, 0.0), &cant, &axis(180.0, 0.0), &[]);
        let wanted = 3.5 + (50.0 / 200.0 - 0.185) + lean + (60.0 / 180.0 - 0.225);
        assert!(near_eps(place.spacing, wanted, 0.001) && near_eps(place.cant, lean, 0.001));
        // the branch leans away from the main track, on the outer side of its curve
        let place = found(&axis(0.0, 0.0), &[], &axis(200.0, 0.0), &cant);
        assert!(near_eps(place.spacing, 3.5 + 60.0 / 200.0 - 0.225, 0.001) && near(place.cant, 0.0));
        // a branch on a cant against its curve leans towards it
        let place = found(&axis(0.0, 0.0), &[], &axis(200.0, 0.0), &against);
        assert!(near_eps(place.spacing, 3.5 + 60.0 / 200.0 - 0.225 + lean, 0.001));
        assert!(near_eps(place.cant, lean, 0.001));
        // from 250 m up nothing from the radius, but they lean all the same
        let place = found(&axis(300.0, 0.0), &cant, &axis(260.0, 0.0), &[]);
        assert!(near_eps(place.spacing, 3.5 + lean, 0.001));
        // and on the straight
        let place = found(&axis(0.0, 0.0), &against, &axis(0.0, -1.0 / 9.0), &[]);
        assert!(near_eps(place.spacing, 3.5 + lean, 0.001));
    }
}
