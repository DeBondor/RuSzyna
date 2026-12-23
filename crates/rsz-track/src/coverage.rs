// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/aiwire.h, vehicle/aiwire.cpp
//! Where along a route there is a wire, for a train which has to stop with its pantograph under it.

use std::ops::RangeInclusive;

use crate::network::Network;
use crate::pantograph::still;
use crate::wayside::RouteStretch;
use crate::wire::Wires;

/// The wire ahead of the pantograph a stop is to have, metres.
pub const STOP_MARGIN: f64 = 3.0;
/// The step a place under the wire is looked for by, metres.
pub const STOP_STEP: f64 = 2.0;
/// The farthest back a place under the wire is looked for, metres.
pub const STOP_WALK_BACK: f64 = 300.0;

/// How the stop under the wire is looked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StopSearch {
    /// [`STOP_MARGIN`].
    pub margin: f64,
    /// [`STOP_STEP`].
    pub step: f64,
    /// [`STOP_WALK_BACK`].
    pub walk_back: f64,
}

impl Default for StopSearch {
    fn default() -> Self {
        Self {
            margin: STOP_MARGIN,
            step: STOP_STEP,
            walk_back: STOP_WALK_BACK,
        }
    }
}

/// How far short of its target a train has to stop so that its pantograph stays under the wire, metres.
///
/// The distances are along the route from the head of the train: `stop` the target of the head, `pantograph` how far behind the
/// head the pantograph is which the train relies on (the rearmost one it raises). `covered` tells whether there is a wire over the
/// route at a distance. 0 when the pantograph is fine at the target, and when no place within the walk back is: stopping short
/// won't help there.
pub fn wire_shortfall(
    mut covered: impl FnMut(f64) -> bool,
    pantograph: f64,
    stop: f64,
    search: &StopSearch,
) -> f64 {
    /// A walk of a hostile length ends.
    const MOST_STEPS: f64 = 100_000.0;
    let StopSearch {
        margin,
        step,
        walk_back,
    } = *search;
    if step.is_nan() || step <= 0.0 {
        return 0.0;
    }
    let mut fine = |place: f64| covered(place) && covered(place + margin);
    let target = stop - pantograph;
    if fine(target) {
        return 0.0;
    }
    // counted from the target, not added up, so that the steps don't drift
    let steps = (walk_back / step + 1e-9).floor().clamp(0.0, MOST_STEPS) as u32;
    (1..=steps)
        .map(|number| f64::from(number) * step)
        .find(|back| fine(target - back))
        .unwrap_or(0.0)
}

/// The wire over a route, for [`wire_shortfall`].
#[derive(Clone, Debug)]
pub struct WireAhead<'a> {
    /// The tracks.
    pub network: &'a Network,
    /// The wires.
    pub wires: &'a Wires,
    /// The route ahead of the head of the train: [`Network::route_ahead`].
    pub route: &'a [RouteStretch],
    /// The route behind it, the way back: [`Network::route_ahead`] of the place turned round.
    pub behind: &'a [RouteStretch],
    /// Half the width of the working part of the slide, metres.
    pub half_width: f64,
    /// The heights over the rail the pantograph can reach, metres. They keep out the wires of bridges and of lines below.
    pub heights: RangeInclusive<f64>,
}

impl WireAhead<'_> {
    /// Whether there is a wire a pantograph can reach over the route so many metres ahead of the head of the train; behind it for a
    /// distance below 0. Not past the end of the tracks.
    pub fn is_covered(&self, distance: f64) -> bool {
        /// Each way of the place, for the way the route goes there, metres.
        const REACH: f64 = 0.5;
        let (route, along) = if distance < 0.0 {
            (self.behind, -distance)
        } else {
            (self.route, distance)
        };
        let point = |along: f64| self.network.route_point(route, along);
        let Some(here) = point(along) else { return false };
        let (before, after) = (point((along - REACH).max(0.0)), point(along + REACH));
        let Some(front) = (after.unwrap_or(here) - before.unwrap_or(here)).try_normalize() else {
            return false;
        };
        (self.wires).is_covered(here, front, self.half_width, self.heights.clone(), &still)
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::TrackId;
    use rsz_core::glam::DVec3;
    use rsz_scenery::{Item, Traction};
    use rsz_text::Diagnostics;

    use super::*;
    use crate::tests::{Layout, at};
    use crate::wayside::RoutePlace;

    fn shortfall(covered: impl FnMut(f64) -> bool) -> f64 {
        wire_shortfall(covered, 20.0, 130.0, &StopSearch::default())
    }

    fn to(end: f64) -> impl FnMut(f64) -> bool {
        move |distance| distance <= end
    }

    #[test]
    fn under_the_wire_a_stop_stays_where_it_is() {
        assert_eq!(shortfall(|_| true), 0.0);
        assert_eq!(shortfall(to(118.0)), 0.0);
        assert_eq!(shortfall(|distance| !(90.1..95.0).contains(&distance)), 0.0);
        // just the margin
        assert_eq!(shortfall(to(113.0)), 0.0);
    }

    #[test]
    fn past_the_end_of_the_wire_a_stop_is_moved_back() {
        assert_eq!(shortfall(to(100.0)), 14.0);
        assert_eq!(shortfall(to(110.0)), 4.0);
        assert_eq!(shortfall(to(112.9)), 2.0);
        assert_eq!(shortfall(|distance| distance <= 107.0 || distance >= 112.0), 6.0);
        let with = |margin, step, walk_back, end| {
            wire_shortfall(
                to(end),
                20.0,
                130.0,
                &StopSearch {
                    margin,
                    step,
                    walk_back,
                },
            )
        };
        assert_eq!(with(0.0, 1.0, 300.0, 100.0), 10.0);
        assert_eq!(with(5.0, 1.0, 300.0, 100.0), 15.0);
        // no wire within the walk back
        assert_eq!(shortfall(|_| false), 0.0);
        assert_eq!(shortfall(to(-200.0)), 0.0);
        assert_eq!(shortfall(to(-187.0)), 300.0);
        assert_eq!(with(3.0, 2.0, 298.0, -187.0), 0.0);
        // no step to go by
        for step in [0.0, -2.0, f64::NAN] {
            assert_eq!(with(3.0, step, 300.0, 100.0), 0.0);
        }
    }

    #[test]
    fn the_places_looked_at() {
        let mut asked = Vec::new();
        shortfall(|distance| {
            asked.push(distance);
            distance <= 100.0
        });
        assert_eq!(
            asked,
            [
                110.0, 108.0, 106.0, 104.0, 102.0, 100.0, 103.0, 98.0, 101.0, 96.0, 99.0
            ]
        );
    }

    #[test]
    fn the_wire_over_a_route() {
        let mut layout = Layout::default();
        layout.plain("a", at(0.0, 0.0), at(0.0, 100.0));
        layout.plain("b", at(0.0, 200.0), at(0.0, 100.0));
        let up = DVec3::new(0.0, 5.6, 0.0);
        for (from, to) in [(-10.0, 60.0), (60.0, 140.0)] {
            layout.item(Item::Traction(Box::new(Traction {
                contact: [at(0.0, from) + up, at(0.0, to) + up],
                ..Traction::default()
            })));
        }
        let network = layout.build();
        let wires = Wires::new(&layout.entries, &Diagnostics::default());
        let head = RoutePlace {
            track: TrackId(0),
            path: None,
            distance: 50.0,
            forwards: true,
        };
        let route = network.route_ahead(head, 500.0);
        let behind = network.route_ahead(
            RoutePlace {
                forwards: false,
                ..head
            },
            500.0,
        );
        let ahead = WireAhead {
            network: &network,
            wires: &wires,
            route: &route,
            behind: &behind,
            half_width: 0.6,
            heights: 4.5..=6.5,
        };
        let covered = [-60.0, -50.0, -10.0, 0.0, 49.0, 60.0, 89.0, 91.0, 149.0, 151.0]
            .map(|distance| ahead.is_covered(distance));
        assert_eq!(
            covered,
            [false, true, true, true, true, true, true, false, false, false]
        );
        // the head to 120 m ahead, the pantograph 20 m behind it, the wire to 90 m
        let short = wire_shortfall(
            |distance| ahead.is_covered(distance),
            20.0,
            120.0,
            &StopSearch::default(),
        );
        assert_eq!(short, 14.0);
    }
}
