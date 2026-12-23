// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/WayCrossing.h, world/WayCrossing.cpp
//! Where two ways, the axes of tracks or of roads, cross seen from above, or come so close that the vehicles on them can't
//! pass each other: a road over the rails, two roads at a junction.

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::math;

use crate::flank::fouling::{Nearest, nearest_on};
use crate::num::plan;

/// A way: its axis, points a metre or so apart, and how far the room of a vehicle on it reaches out to each side.
#[derive(Clone, Copy, Debug)]
pub struct Way<'a> {
    /// `y` is the height.
    pub points: &'a [DVec3],
    /// \[m\]
    pub half_width: f64,
}

/// What is taken for a crossing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    /// Axes further apart in height than this don't meet \[m\]: one goes over the other on a bridge.
    pub height: f64,
    /// Two ways nearer to parallel than this don't cross, they run side by side \[rad\]: the tracks of a tram along a street.
    /// Ten degrees, under the sharpest level crossings.
    pub angle: f64,
    /// Ways meeting end to end don't cross there: two lanes going on from each other. Not for a road and the rails, where the
    /// tracks of either may be cut at the crossing.
    pub shared_ends: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            height: 3.0,
            angle: 0.17,
            shared_ends: false,
        }
    }
}

/// A place the rooms of the vehicles of two ways overlap at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overlap {
    /// Along the first way from its first point, where the overlap begins and ends \[m\].
    pub first: [f64; 2],
    /// The same along the second way.
    pub second: [f64; 2],
    /// Where the axes come nearest to each other.
    pub point: DVec3,
    /// Between the axes there, up to a right angle \[rad\].
    pub angle: f64,
}

/// Along a polyline to each of its points, seen from above \[m\].
pub fn distances(points: &[DVec3]) -> Vec<f64> {
    let mut along = 0.0;
    let steps = points
        .windows(2)
        .map(|ends| (plan(ends[1]) - plan(ends[0])).length());
    std::iter::once(0.0)
        .take(points.len())
        .chain(steps.map(|step| {
            along += step;
            along
        }))
        .collect()
}

/// A stretch of one way within the room of the other one.
#[derive(Clone, Copy)]
struct Run {
    first: usize,
    last: usize,
    /// Along the other way \[m\].
    feet: [f64; 2],
    /// The least distance seen from above \[m\].
    nearest: f64,
    point: DVec3,
    angle: f64,
}

/// Between two directions, folded into 0 to a right angle; a right angle where either is none.
fn angle_between(first: DVec2, second: DVec2) -> f64 {
    let lengths = first.length() * second.length();
    if lengths < 1e-12 {
        return std::f64::consts::FRAC_PI_2;
    }
    math::acos((first.dot(second).abs() / lengths).clamp(0.0, 1.0))
}

/// Finds the stretches of one way within the room of another.
struct Finder<'a> {
    one: Way<'a>,
    along: Vec<f64>,
    other: Way<'a>,
    other_along: Vec<f64>,
    height: f64,
}

impl Finder<'_> {
    fn angle_at(&self, index: usize, segment: usize) -> f64 {
        let points = self.one.points;
        let after = (index + 1).min(points.len() - 1);
        let own = plan(points[after]) - plan(points[index.saturating_sub(1)]);
        let other = plan(self.other.points[segment + 1]) - plan(self.other.points[segment]);
        angle_between(own, other)
    }

    fn runs(&self) -> Vec<Run> {
        let mut runs: Vec<Run> = Vec::new();
        if self.other.points.len() < 2 {
            return runs;
        }
        let reach = self.one.half_width + self.other.half_width;
        let mut open = false;
        for (index, at) in self.one.points.iter().enumerate() {
            let Nearest {
                point: foot,
                distance,
                segment,
            } = nearest_on(self.other.points, *at);
            // false too for a place which isn't a number
            if !(distance < reach && (at.y - foot.y).abs() < self.height) {
                open = false;
                continue;
            }
            let foot_along =
                self.other_along[segment] + (plan(foot) - plan(self.other.points[segment])).length();
            let here = || (0.5 * (*at + foot), self.angle_at(index, segment));
            match runs.last_mut().filter(|_| open) {
                None => {
                    let (point, angle) = here();
                    let feet = [foot_along; 2];
                    runs.push(Run {
                        first: index,
                        last: index,
                        feet,
                        nearest: distance,
                        point,
                        angle,
                    });
                }
                Some(run) => {
                    run.last = index;
                    run.feet = [run.feet[0].min(foot_along), run.feet[1].max(foot_along)];
                    if distance < run.nearest {
                        run.nearest = distance;
                        (run.point, run.angle) = here();
                    }
                }
            }
            open = true;
        }
        runs
    }

    /// Where a run begins and ends along the way \[m\]: from the point before its first one to the one after its last, the
    /// room is entered and left between them.
    fn span(&self, run: &Run) -> [f64; 2] {
        let to = (run.last + 1).min(self.along.len() - 1);
        [self.along[run.first.saturating_sub(1)], self.along[to]]
    }

    /// Whether a run takes in an end of the way which meets an end of the other one.
    fn at_shared_end(&self, run: &Run) -> bool {
        let reach = self.one.half_width + self.other.half_width;
        let meets = |index: usize| {
            let point = plan(self.one.points[index]);
            let ends = [self.other.points.first(), self.other.points.last()];
            ends.into_iter()
                .flatten()
                .any(|end| (point - plan(*end)).length() < reach)
        };
        (run.first == 0 && meets(0)) || (run.last + 1 == self.one.points.len() && meets(run.last))
    }
}

/// The places the rooms of the vehicles of two ways overlap at, in the order along the first one.
pub fn find_overlaps(first: Way<'_>, second: Way<'_>, rules: &Rules) -> Vec<Overlap> {
    let along = [distances(first.points), distances(second.points)];
    let one = Finder {
        one: first,
        along: along[0].clone(),
        other: second,
        other_along: along[1].clone(),
        height: rules.height,
    };
    let runs = one.runs();
    if runs.is_empty() {
        return Vec::new();
    }
    let [other_along, along] = along;
    let two = Finder {
        one: second,
        along,
        other: first,
        other_along,
        height: rules.height,
    };
    let other_runs = two.runs();
    let mut overlaps = Vec::new();
    for run in &runs {
        if run.angle < rules.angle || (rules.shared_ends && one.at_shared_end(run)) {
            continue;
        }
        // the stretch of the second way within the room of the first one which this one is nearest to
        let matching = other_runs.iter().find(|candidate| {
            let [from, to] = two.span(candidate);
            from <= run.feet[1] && to >= run.feet[0]
        });
        if rules.shared_ends && matching.is_some_and(|matching| two.at_shared_end(matching)) {
            continue;
        }
        overlaps.push(Overlap {
            first: one.span(run),
            second: matching.map_or(run.feet, |matching| two.span(matching)),
            point: run.point,
            angle: run.angle,
        });
    }
    overlaps
}

#[cfg(test)]
mod tests {
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

    use super::*;
    use crate::num::{near, near_eps};

    /// A straight axis, so long at an angle off +z towards +x, a point each metre.
    fn line(from: DVec3, angle: f64, length: i32) -> Vec<DVec3> {
        let way = DVec3::new(math::sin(angle), 0.0, math::cos(angle));
        (0..=length).map(|metre| from + way * f64::from(metre)).collect()
    }

    /// A quarter of a circle, along +z at first, turning towards +x.
    fn quarter(from: DVec3, radius: f64) -> Vec<DVec3> {
        (0..=(FRAC_PI_2 * radius) as i32)
            .map(|metre| {
                let turn = f64::from(metre) / radius;
                from + DVec3::new(radius * (1.0 - math::cos(turn)), 0.0, radius * math::sin(turn))
            })
            .collect()
    }

    fn at(x: f64, y: f64, z: f64) -> DVec3 {
        DVec3::new(x, y, z)
    }

    fn overlaps(first: (&[DVec3], f64), second: (&[DVec3], f64), shared_ends: bool) -> Vec<Overlap> {
        let way = |(points, half_width)| Way { points, half_width };
        find_overlaps(
            way(first),
            way(second),
            &Rules {
                shared_ends,
                ..Rules::default()
            },
        )
    }

    #[test]
    fn a_road_across_the_rails_overlaps_them_over_the_width_of_both() {
        let rails = line(at(0.0, 0.0, -50.0), 0.0, 100);
        let road = line(at(-50.0, 0.0, 0.0), FRAC_PI_2, 100);
        let found = overlaps((&rails, 1.7), (&road, 3.5), false);
        assert_eq!(found.len(), 1);
        // 5.2 m to each side, rounded out to the points a metre apart
        for (value, expected) in found[0]
            .first
            .iter()
            .chain(&found[0].second)
            .zip([44.0, 56.0, 44.0, 56.0])
        {
            assert!(near(*value, expected), "{found:?}");
        }
        assert!(near(found[0].angle, FRAC_PI_2) && found[0].point.length() < 1e-6);
        let turned = overlaps((&road, 3.5), (&rails, 1.7), false);
        assert!(near(turned[0].first[0], found[0].second[0]));
        // at an acute angle it is longer, by the half widths over the sine
        let angle = PI / 6.0;
        let road = line(
            at(-50.0 * math::sin(angle), 0.0, -50.0 * math::cos(angle)),
            angle,
            100,
        );
        let found = overlaps((&rails, 1.7), (&road, 3.0), false);
        let reach = (1.7 + 3.0) / math::sin(angle);
        assert!((found[0].first[0] - (50.0 - reach)).abs() <= 1.0);
        assert!((found[0].first[1] - (50.0 + reach)).abs() <= 1.0);
        assert!(near_eps(found[0].angle, angle, 0.01));
    }

    #[test]
    fn ways_side_by_side_do_not_cross() {
        let rails = line(DVec3::ZERO, 0.0, 100);
        // a tram track down the middle of a street, and one far away
        for x in [2.0, 20.0] {
            assert!(overlaps((&rails, 1.7), (&line(at(x, 0.0, 0.0), 0.0, 100), 3.5), false).is_empty());
        }
        // nor a road running into the line at a shallower angle than the rules take
        let slanted = line(at(-5.0, 0.0, 0.0), 0.1, 100);
        assert!(overlaps((&rails, 1.7), (&slanted, 3.5), false).is_empty());
    }

    #[test]
    fn a_road_ending_at_the_side_of_another_one_meets_it_there() {
        let main = line(at(0.0, 0.0, -50.0), 0.0, 100);
        let side = |length| line(at(-30.0, 0.0, 0.0), FRAC_PI_2, length);
        // a T junction: the side road ends on the axis of the main one
        let touching = overlaps((&main, 3.5), (&side(30), 3.0), true);
        assert_eq!(touching.len(), 1);
        assert!(near(touching[0].first[0], 43.0) && near(touching[0].first[1], 57.0));
        assert!(near(touching[0].second[1], 30.0));
        // 2 m short of the axis the rooms still overlap, 10 m short they don't
        assert_eq!(overlaps((&main, 3.5), (&side(28), 3.0), true).len(), 1);
        assert!(overlaps((&main, 3.5), (&side(20), 3.0), true).is_empty());
    }

    #[test]
    fn lanes_meeting_end_to_end_do_not_cross_there_unless_the_rules_take_the_ends_in() {
        // a fork at a junction, 20 degrees apart
        let straight = line(DVec3::ZERO, 0.0, 60);
        let turning = line(DVec3::ZERO, 0.35, 60);
        assert!(overlaps((&straight, 1.75), (&turning, 1.75), true).is_empty());
        // a road and the rails don't go on from each other
        assert_eq!(overlaps((&straight, 1.75), (&turning, 1.75), false).len(), 1);
    }

    #[test]
    fn the_ways_of_one_crossroads_cross_where_they_do_not_share_an_end() {
        let north = line(at(0.0, 0.0, -10.0), 0.0, 20);
        let east = line(at(-10.0, 0.0, 0.0), FRAC_PI_2, 20);
        let diagonal = line(at(-10.0, 0.0, -10.0), FRAC_PI_4, 28);
        let across = overlaps((&north, 1.75), (&east, 1.75), true);
        assert!(across.len() == 1 && near(across[0].angle, FRAC_PI_2));
        // the turn from the south side to the east one shares its ends with both
        let turn = quarter(at(0.0, 0.0, -10.0), 10.0);
        assert!(overlaps((&north, 1.75), (&turn, 1.75), true).is_empty());
        let found = overlaps((&east, 1.75), (&diagonal, 1.75), true);
        assert!(found.len() == 1 && near_eps(found[0].angle, FRAC_PI_4, 0.01));
    }

    #[test]
    fn a_road_over_the_rails_on_a_bridge_does_not_cross_them() {
        let rails = line(at(0.0, 0.0, -50.0), 0.0, 100);
        let bridge = |height| line(at(-50.0, height, 0.0), FRAC_PI_2, 100);
        assert!(overlaps((&rails, 1.7), (&bridge(6.5), 3.5), false).is_empty());
        assert_eq!(overlaps((&rails, 1.7), (&bridge(0.4), 3.5), false).len(), 1);
        assert!(overlaps((&[], 1.7), (&rails, 1.7), false).is_empty());
        assert!(overlaps((&rails, 1.7), (&rails[..1], 1.7), false).is_empty());
    }

    #[test]
    fn the_distances_along_a_polyline_are_those_seen_from_above() {
        assert_eq!(
            distances(&[DVec3::ZERO, at(3.0, 5.0, 4.0), at(3.0, 0.0, 10.0)]),
            [0.0, 5.0, 11.0]
        );
        assert!(distances(&[]).is_empty());
    }
}
