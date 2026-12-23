// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/switchfork.cpp
//! A switch thrown under a train, and a switch run through.
//!
//! The wheels past the tips of the blades stay on the way they ran onto, those which come after the throw take the other
//! one: the train is split between the two. Where two axles which follow each other took two ways, the vehicle between
//! them, or the coupling, runs forked, and it derails once the ways are too far apart for it.

use std::f64::consts::{FRAC_PI_2, PI};

use rsz_core::math;
use rsz_core::{TrackId, glam::DVec2};
use serde::{Deserialize, Serialize};

use crate::num::clamp;

/// The path to leave a switch by: the axle ran onto `path`, the switch is set to `set` now. None while it is set the way
/// the axle ran onto it.
pub fn leaving_path(path: Option<u8>, set: u8) -> Option<u8> {
    path.filter(|path| *path < 2 && *path != set & 1)
}

/// The ways of the switches an axle ran over last, the newest last.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathMemory(Vec<(TrackId, u8)>);

impl PathMemory {
    /// How many it keeps.
    pub const SIZE: usize = 4;

    /// The axle ran onto a switch, this path of it.
    pub fn record(&mut self, switch: TrackId, path: u8) {
        self.0.retain(|(other, _)| *other != switch);
        if self.0.len() >= Self::SIZE {
            self.0.remove(0);
        }
        self.0.push((switch, path));
    }

    /// The way it ran over a switch the last time. None if it isn't remembered.
    pub fn path_of(&self, switch: TrackId) -> Option<u8> {
        self.0
            .iter()
            .rev()
            .find(|(other, _)| *other == switch)
            .map(|(_, path)| *path)
    }

    /// The records, the oldest first.
    pub fn entries(&self) -> &[(TrackId, u8)] {
        &self.0
    }

    /// Forgets all.
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// Whether two axles run on two ways of a switch: this one took `path`, the one ahead of it in the train `ahead`.
pub fn forked(path: Option<u8>, ahead: Option<u8>) -> bool {
    matches!((path, ahead), (Some(path), Some(ahead)) if path != ahead)
}

/// The tightest curve a rail vehicle runs through when its definition gives none, metres (TSI LOC&PAS 4.2.3.6).
pub const MINIMUM_CURVE: f64 = 150.0;
/// The width of the buffer heads, metres: coupled ends further apart sideways than that have no buffer face against the
/// other one (UIC 527-1).
pub const BUFFER_HEAD_WIDTH: f64 = 0.45;
/// The speed above which running through a switch derails the vehicle that does it, km/h. An assumption of the original:
/// above the run-throughs the Polish accident board looked into, which didn't derail the train.
pub const RUN_THROUGH_SPEED_KMH: f64 = 60.0;

/// The angle a bogie turns by under the body in the tightest curve, radians, with the pivots `pivots` metres apart.
pub fn bogie_limit(pivots: f64, radius: f64) -> f64 {
    if radius <= 0.0 {
        return 0.0;
    }
    math::asin(clamp(pivots.abs() / (2.0 * radius), 0.0, 1.0))
}

/// The angle the line of a track is turned by from a body, either way round, from -pi/2 to pi/2. Radians.
pub fn turn(track_heading: f64, body_heading: f64) -> f64 {
    let difference = track_heading - body_heading;
    // `std::remainder`: to the nearest multiple of pi, the even one of two
    let turns = (difference / PI).round_ties_even();
    let angle = difference - turns * PI;
    if angle <= -FRAC_PI_2 { angle + PI } else { angle }
}

/// The angle of a direction in the plan, radians, as everywhere here: `atan2(-x, z)`.
pub fn heading(x: f64, z: f64) -> f64 {
    math::atan2(-x, z)
}

/// The sideways distance between the ends of two coupled vehicles, metres: the couplers are at `coupler` and `other` in the
/// plan (x, z), the vehicles have these headings.
pub fn end_offset(coupler: DVec2, heading: f64, other: DVec2, other_heading: f64) -> f64 {
    let mean = heading + 0.5 * turn(other_heading, heading);
    ((other.x - coupler.x) * math::cos(mean) + (other.y - coupler.y) * math::sin(mean)).abs()
}

/// How forked a vehicle or a coupling runs, and how much it takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strain {
    /// The turn of a bogie in radians, or the distance of the ends in metres.
    pub value: f64,
    /// What it takes.
    pub limit: f64,
}

impl Strain {
    /// Of the bogies of a vehicle, turned under its body by these angles.
    pub fn of_bogies(front: f64, rear: f64, pivots: f64, radius: f64) -> Self {
        Self {
            value: front.abs().max(rear.abs()),
            limit: bogie_limit(pivots, radius),
        }
    }

    /// Of a coupling, with the ends this far apart sideways.
    pub fn of_coupling(offset: f64) -> Self {
        Self {
            value: offset.abs(),
            limit: BUFFER_HEAD_WIDTH,
        }
    }

    /// Whether it is more than it takes.
    pub fn past(&self) -> bool {
        self.value > self.limit
    }
}

/// Whether an axle coming from the frog by `path` runs through a switch set to `set`.
pub fn runs_through(path: u8, set: u8) -> bool {
    path < 2 && path != set & 1
}

/// The way the loose blades of a switch run through before go to under a wheel coming from the points: the other one.
pub fn pushed_over(set: u8) -> u8 {
    1 - (set & 1)
}

/// Whether running through a switch at a speed derails the vehicle.
pub fn run_through_derails(speed_kmh: f64) -> bool {
    speed_kmh.abs() > RUN_THROUGH_SPEED_KMH
}

/// What a switch run through leads to (`physics.derailment` of the original).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunThroughModel {
    /// It is only marked as damaged.
    #[default]
    Legacy,
    /// The log tells what `Physical` would do.
    Monitor,
    /// It derails, and its damage has consequences.
    Physical,
}

/// The rules of a [`RunThroughModel`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunThroughRules {
    /// The throws of the events are refused.
    pub refuses_throws: bool,
    /// A vehicle coming from the points pushes the loose blades over, and runs forked.
    pub splits: bool,
    /// A vehicle running through it too fast leaves the rails.
    pub derails: bool,
    /// The log tells a throw which would be refused and a vehicle which would be split.
    pub tells_damage: bool,
    /// The log tells a vehicle which would derail.
    pub tells_derail: bool,
}

impl RunThroughModel {
    /// `damage` (`physics.derailment.runthrough`): the damage has consequences.
    pub fn rules(self, damage: bool) -> RunThroughRules {
        let none = RunThroughRules::default();
        match self {
            Self::Legacy => none,
            Self::Monitor => RunThroughRules {
                tells_damage: damage,
                tells_derail: true,
                ..none
            },
            Self::Physical => RunThroughRules {
                refuses_throws: damage,
                splits: damage,
                derails: true,
                ..none
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::approx;

    /// A place on one of the ways of a switch: in the plan, and the heading there.
    #[derive(Clone, Copy)]
    struct Place(DVec2, f64);

    fn straight(s: f64) -> Place {
        Place(DVec2::new(0.0, s), 0.0)
    }

    fn curved(s: f64, radius: f64) -> Place {
        let (sin, cos) = (math::sin(s / radius), math::cos(s / radius));
        Place(DVec2::new(radius * (1.0 - cos), radius * sin), heading(sin, cos))
    }

    /// The place on the way `rear` which is `pivots` from the front pivot, by halving.
    fn rear_pivot(front: Place, pivots: f64, rear: &dyn Fn(f64) -> Place, range: [f64; 2]) -> Place {
        let [mut low, mut high] = range;
        for _ in 0..80 {
            let middle = 0.5 * (low + high);
            if front.0.distance(rear(middle).0) > pivots {
                low = middle;
            } else {
                high = middle;
            }
        }
        rear(0.5 * (low + high))
    }

    fn body(front: Place, rear: Place) -> f64 {
        heading(front.0.x - rear.0.x, front.0.y - rear.0.y)
    }

    /// The turns of the bogies, and how far the rear pivot is from the line of the front one.
    fn turns(front: Place, pivots: f64, way: &dyn Fn(f64) -> Place, guess: f64) -> [f64; 3] {
        let rear = rear_pivot(front, pivots, way, [guess - pivots, guess + pivots]);
        let body = body(front, rear);
        [
            turn(front.1, body),
            turn(rear.1, body),
            (rear.0.x - front.0.x).abs(),
        ]
    }

    #[test]
    fn the_way_an_axle_leaves_a_switch_by() {
        assert_eq!(leaving_path(Some(0), 0), None);
        assert_eq!(leaving_path(Some(1), 1), None);
        assert_eq!(leaving_path(Some(0), 1), Some(0));
        assert_eq!(leaving_path(Some(1), 0), Some(1));
        assert_eq!(leaving_path(Some(1), 3), None);
        assert_eq!(leaving_path(Some(0), 3), Some(0));
        assert_eq!(leaving_path(None, 1), None);
    }

    fn memory(records: &[(u32, u8)]) -> PathMemory {
        let mut memory = PathMemory::default();
        for (switch, path) in records {
            memory.record(TrackId(*switch), *path);
        }
        memory
    }

    #[test]
    fn the_ways_an_axle_remembers() {
        let kept = memory(&[(1, 0), (2, 1)]);
        assert_eq!(
            [1, 2, 3].map(|n| kept.path_of(TrackId(n))),
            [Some(0), Some(1), None]
        );
        let kept = memory(&[(1, 0), (2, 1), (1, 1)]);
        assert_eq!((kept.path_of(TrackId(1)), kept.entries().len()), (Some(1), 2));
        let kept = memory(&[(1, 0), (2, 1), (3, 0), (4, 0), (5, 1)]);
        assert_eq!(kept.entries().len(), PathMemory::SIZE);
        assert_eq!(
            [1, 2, 5].map(|n| kept.path_of(TrackId(n))),
            [None, Some(1), Some(1)]
        );
        let mut kept = memory(&[(1, 0), (2, 1), (3, 0), (1, 1), (4, 1), (5, 0)]);
        let listed = [(3, 0), (1, 1), (4, 1), (5, 0)];
        assert_eq!(kept, memory(&listed));
        kept.clear();
        assert_eq!(kept, PathMemory::default());
    }

    #[test]
    fn two_axles_on_the_two_ways() {
        assert!(!forked(Some(0), Some(0)) && !forked(Some(1), Some(1)));
        assert!(forked(Some(1), Some(0)) && forked(Some(0), Some(1)));
        assert!(!forked(Some(1), None) && !forked(None, Some(0)));
    }

    #[test]
    fn the_angle_a_bogie_takes() {
        let degrees = |pivots, radius| bogie_limit(pivots, radius).to_degrees();
        approx(degrees(19.5, MINIMUM_CURVE), 3.727, 0.001);
        approx(degrees(8.55, MINIMUM_CURVE), 1.633, 0.001);
        approx(degrees(19.5, 80.0), 7.0, 0.001);
        approx(degrees(8.55, 80.0), 3.063, 0.001);
        assert_eq!((bogie_limit(0.0, 150.0), bogie_limit(1.0, 0.0)), (0.0, 0.0));
        approx(bogie_limit(400.0, 150.0), FRAC_PI_2, 1e-9);
        let strain = Strain::of_bogies(-0.05, 0.07, 19.0, MINIMUM_CURVE);
        assert!(strain.value == 0.07 && strain.past());
        assert!(!Strain::of_bogies(0.03, -0.03, 19.0, MINIMUM_CURVE).past());
        assert!(!Strain::of_bogies(-0.05, 0.07, 19.0, 80.0).past());
    }

    #[test]
    fn the_angle_between_a_track_and_the_body() {
        for (track, body, expected) in [
            (0.1, 0.0, 0.1),
            (-0.1, 0.0, -0.1),
            (PI + 0.1, 0.0, 0.1),
            (0.1 - PI, 0.0, 0.1),
            (0.0, PI, 0.0),
            (PI - 0.05, -PI + 0.05, -0.1),
        ] {
            approx(turn(track, body), expected, 1e-12);
        }
        approx(turn(FRAC_PI_2, 0.0).abs(), FRAC_PI_2, 1e-12);
    }

    #[test]
    fn the_ends_of_coupled_vehicles_apart_sideways() {
        let at = DVec2::new(0.0, 10.0);
        approx(end_offset(at, 0.0, DVec2::new(0.3, 10.0), 0.0), 0.3, 1e-9);
        approx(end_offset(at, 0.0, DVec2::new(0.0, 11.0), 0.0), 0.0, 1e-9);
        approx(end_offset(at, PI, DVec2::new(0.3, 10.0), 0.0), 0.3, 1e-9);
        let other = DVec2::new(math::cos(0.05), math::sin(0.05));
        approx(end_offset(DVec2::ZERO, 0.1, other, 0.0), 1.0, 1e-9);
        assert!(!Strain::of_coupling(0.44).past() && Strain::of_coupling(-0.46).past());
    }

    #[test]
    fn a_vehicle_takes_a_curve() {
        for pivots in [19.5, 8.55] {
            let in_curve = |radius: f64| {
                turns(
                    curved(30.0, radius),
                    pivots,
                    &|s| curved(s, radius),
                    30.0 - pivots,
                )
            };
            let strain = |[front, rear, _]: [f64; 3]| Strain::of_bogies(front, rear, pivots, MINIMUM_CURVE);
            let curve = in_curve(300.0);
            approx(curve[0], -curve[1], 0.01);
            approx(curve[0].abs(), math::asin(pivots / 600.0), 0.01);
            assert!(!strain(curve).past());
            approx(
                strain(in_curve(150.0)).value,
                bogie_limit(pivots, MINIMUM_CURVE),
                0.01,
            );
            assert!(strain(in_curve(140.0)).past());
            let line = turns(straight(40.0), pivots, &straight, 40.0 - pivots);
            approx(line[0], 0.0, 1e-9);
            approx(line[1], 0.0, 1e-9);
        }
    }

    /// How far into a switch of 300 m the rear bogie of a vehicle running forked is when it derails, and how far apart the
    /// ways are there.
    fn derails(pivots: f64, radius: f64, step: f64) -> (f64, f64) {
        let mut last = 0.0;
        for index in 1..=(34.0 / step) as i32 {
            let rear = step * f64::from(index);
            let [front_turn, rear_turn, apart] =
                turns(straight(rear + pivots), pivots, &|s| curved(s, 300.0), rear);
            let strain = Strain::of_bogies(front_turn, rear_turn, pivots, radius);
            // the same way round, not opposite as in a curve
            assert!(front_turn * rear_turn > 0.0 && strain.value > last);
            last = strain.value;
            if strain.past() {
                return (rear, apart);
            }
        }
        panic!("it never derails");
    }

    #[test]
    fn a_vehicle_forked_on_a_switch_derails_soon() {
        let (rear, apart) = derails(19.5, 80.0, 0.5);
        approx(rear, 23.0, 0.03);
        approx(apart, 0.88, 0.05);
        approx(derails(19.5, MINIMUM_CURVE, 0.25).0, 14.5, 0.03);
        approx(derails(8.55, 80.0, 0.25).0, 10.25, 0.03);
    }

    #[test]
    fn coupled_vehicles_forked_on_a_switch() {
        let (overhang, pivots) = (3.65, 19.5);
        let way = |s: f64| if s >= 0.0 { curved(s, 300.0) } else { straight(s) };
        let derails = (1..=68).map(|step| 0.5 * f64::from(step)).find(|front| {
            let pivot = way(*front);
            let rear = rear_pivot(pivot, pivots, &way, [front - pivots - 1.0, *front]);
            let body = body(pivot, rear);
            let end = pivot.0 + overhang * DVec2::new(-math::sin(body), math::cos(body));
            Strain::of_coupling(end_offset(end, body, DVec2::new(0.0, end.y), 0.0)).past()
        });
        approx(derails.unwrap(), 15.5, 0.03);
    }

    #[test]
    fn a_switch_run_through() {
        assert!(!runs_through(0, 0) && !runs_through(1, 1) && !runs_through(1, 3) && !runs_through(2, 0));
        assert!(runs_through(0, 1) && runs_through(1, 0) && runs_through(0, 3));
        assert_eq!([0, 1, 3].map(pushed_over), [1, 0, 0]);
        for speed in [0.0, 25.0, 39.0, 53.0, 60.0, -20.0] {
            assert!(!run_through_derails(speed));
        }
        for speed in [60.5, 80.0, -80.0] {
            assert!(run_through_derails(speed));
        }
    }

    #[test]
    fn what_a_run_through_leads_to() {
        let rules = |refuses_throws, splits, derails, tells_damage, tells_derail| RunThroughRules {
            refuses_throws,
            splits,
            derails,
            tells_damage,
            tells_derail,
        };
        let (physical, monitor) = (RunThroughModel::Physical, RunThroughModel::Monitor);
        assert_eq!(physical.rules(true), rules(true, true, true, false, false));
        assert_eq!(physical.rules(false), rules(false, false, true, false, false));
        assert_eq!(monitor.rules(true), rules(false, false, false, true, true));
        assert_eq!(monitor.rules(false), rules(false, false, false, false, true));
        assert_eq!(RunThroughModel::Legacy.rules(true), RunThroughRules::default());
    }
}
