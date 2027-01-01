// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RoadBusBay.cpp (ways), world/Road.cpp (bay_path, create_bay_lane, create_bay_links)
//! The ways of the buses through the bays beside a road, laid as tracks: the lane forks into the bay and past it, and the two come
//! together again. What goes on there is in [`super::busstop`].

use rsz_core::TrackId;
use rsz_core::glam::DVec3;
use rsz_scenery::Stretch;

use super::Road;
use super::axis::Axis;
use super::busbay::BusBay;
use super::definition::{RoadDefinition, lane_shape};
use super::lay::{LanePath, Layer, Surface, crossing, levelled, named, start_of};
use crate::network::Network;
use crate::state::Link;

/// How short and shallow a bay can be for the buses to drive into it: the ways in and out, the part they stop at and the depth, metres.
const SHORTEST_DRIVE: f32 = 10.0;
const SHORTEST_STAND: f32 = 10.0;
const SHALLOWEST_STAND: f32 = 2.5;
/// Of the lane before a way and past it, metres.
const LANE_LEFT: f64 = 1.0;
/// Of the lane between two ways, metres: a bus which comes out of a bay can stop there, before the next one which is taken.
const LANE_BETWEEN: f64 = 20.0;
/// From the edge of the bay to the middle of a bus: half of one and a bit, metres.
const EDGE_ROOM: f64 = 1.5;
/// How fast the place for the buses and the way out are gone along, km/h.
const STAND_VELOCITY: f32 = 20.0;
const OUT_VELOCITY: f32 = 30.0;
/// From the place the buses stop at to the end of the part of the bay for them, metres.
pub(super) const STAND_MARGIN: f64 = 1.0;

/// The way of the buses through a bay which lies on its piece whole, with the lane it leaves and comes back to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BayWay {
    /// Its number among the bays of the piece.
    pub bay: usize,
    /// The number of the lane.
    pub lane: usize,
    /// The lane goes along the axis.
    pub along: bool,
    /// The bay is to the left of the axis.
    pub on_left: bool,
    /// Metres.
    pub depth: f64,
    /// Metres from the start of the axis, in the order the traffic gets there: where the way leaves the lane, where it is in the bay,
    /// where it leaves the bay and where it is back in the lane.
    pub stations: [f64; 4],
}

/// A bay the buses stop in, with the tracks there in the order of the traffic.
#[derive(Clone, Debug, PartialEq)]
pub struct BusStop {
    /// The number of the piece of the road.
    pub road: usize,
    /// Where it lies.
    pub way: BayWay,
    /// The lane up to the bay.
    pub before: TrackId,
    /// Where the way into the bay leaves the lane: a crossing of paths, the first of which is that of the lane.
    pub fork: TrackId,
    /// The lane beside the bay.
    pub beside: TrackId,
    /// The part of the bay the buses stand on.
    pub stand: TrackId,
    /// The way out.
    pub out: TrackId,
    /// The lane past the bay.
    pub after: TrackId,
    /// From the place the traffic of the lane is held at to the one the bus comes back at, metres.
    pub line: f64,
    /// Where the buses stop.
    pub bus_place: DVec3,
    /// Where the traffic of the lane is held.
    pub lane_place: DVec3,
}

impl BusStop {
    /// The bay is to the right of the traffic.
    pub fn on_right(&self) -> bool {
        self.way.on_left != self.way.along
    }
}

/// The ways through the bays of a piece, by the lanes and in the order of the traffic of each. There is none through a bay which is too
/// small, reaches past an end of the piece or is too close to the bay before it. `lanes`: how many the piece has, `backward` of them
/// against the axis; `length` is that of the axis.
pub(super) fn ways(bays: &[BusBay], lanes: usize, backward: usize, length: f64) -> Vec<BayWay> {
    let Some(last) = lanes.checked_sub(1) else {
        return Vec::new();
    };
    let mut found: Vec<BayWay> = (bays.iter().enumerate())
        .filter_map(|(number, bay)| {
            let lying = bay.placed();
            let fits = bay.stops
                && bay.depth >= SHALLOWEST_STAND
                && bay.length >= SHORTEST_STAND
                && bay.start.min(bay.end) >= SHORTEST_DRIVE
                && lying.from >= LANE_LEFT
                && lying.to() <= length - LANE_LEFT;
            if !fits {
                return None;
            }
            let lane = if lying.on_left { 0 } else { last };
            let along = lane >= backward;
            let mut stations = [
                lying.from,
                lying.from + lying.start,
                lying.to() - lying.end,
                lying.to(),
            ];
            if !along {
                stations.reverse();
            }
            Some(BayWay {
                bay: number,
                lane,
                along,
                on_left: lying.on_left,
                depth: bay.depth.into(),
                stations,
            })
        })
        .collect();
    found.sort_by(|a, b| {
        let order = a.stations[0].total_cmp(&b.stations[0]);
        a.lane
            .cmp(&b.lane)
            .then(if a.along { order } else { order.reverse() })
    });
    // of two bays in each other's way, on the two sides of a single lane, the first one is driven into
    let mut kept: Vec<BayWay> = Vec::new();
    for way in found {
        let too_near = kept.last().is_some_and(|before| {
            let between = way.stations[0] - before.stations[3];
            before.lane == way.lane && (if way.along { between } else { -between }) < LANE_BETWEEN
        });
        if !too_near {
            kept.push(way);
        }
    }
    kept
}

impl RoadDefinition {
    /// The ways of the buses through the bays of the piece; none on one which gains or loses lanes.
    pub fn bay_ways(&self) -> Vec<BayWay> {
        if self.is_changing() || self.busbays.is_empty() {
            return Vec::new();
        }
        let backward = usize::try_from(self.backward).unwrap_or(0);
        ways(&self.busbays, self.lanes.len(), backward, self.length())
    }

    /// The path of a lane between two places along the axis, in metres from its start and in any order.
    fn part_path(&self, lane: usize, from: f64, to: f64, raised: bool) -> Stretch {
        let axis = Axis::new(&self.axis);
        let range = [from.min(to), from.max(to)].map(|station| axis.parameter(station));
        self.way_path(lane, lane, range, raised)
    }

    /// The path of the way in (0), of the place for the buses (1) and of the way out (2).
    fn bay_path(&self, way: &BayWay, leg: usize, raised: bool) -> Stretch {
        let axis = Axis::new(&self.axis);
        let stations = [way.stations[leg], way.stations[leg + 1]];
        let from = axis.parameter(stations[0].min(stations[1]));
        let to = axis.parameter(stations[0].max(stations[1]));
        let side = if way.on_left { 1.0 } else { -1.0 };
        let beside = |t: f64| side * (0.5 * self.span(t) + way.depth - EDGE_ROOM);
        let lane = |t: f64| self.lane_position(way.lane, axis.fraction(t));
        // the lane is at one end of the way in and of the way out: where the traffic starts, or where it gets to
        let lane_first = leg != 1 && (leg == 0) == way.along;
        let lane_last = leg != 1 && (leg == 0) != way.along;
        let offsets = [
            if lane_first { lane(from) } else { beside(from) },
            if lane_last { lane(to) } else { beside(to) },
        ];
        lane_shape(axis.beside(&self.axis, from, to, offsets), !way.along, raised)
    }
}

/// The name of what is at a bay of a lane; the bays of a lane count from 1.
fn bay_name(lane: &str, number: usize) -> String {
    named(lane, &format!("bay{number}"))
}

/// The paths of a lane the buses leave for the bays: one up to each bay, one beside it and one on from it. Returns false for a lane
/// without bays.
pub(super) fn bay_lane_paths(
    (index, road, surface): (usize, &RoadDefinition, &Surface),
    (lane, name): (usize, &str),
    raised: bool,
    paths: &mut Vec<LanePath>,
) -> bool {
    let ways: Vec<_> = (road.bay_ways().into_iter())
        .filter(|way| way.lane == lane)
        .collect();
    if ways.is_empty() {
        return false;
    }
    let (along, length, data) = (road.is_along(lane), road.length(), &road.lanes[lane]);
    let mut add = |name: String, from: f64, to: f64, ends: [bool; 2]| {
        let path = road.part_path(lane, from, to, raised);
        paths.push(LanePath {
            road: index,
            lane,
            ends,
            track: surface.track(name, vec![path], data.width, data.velocity),
        });
    };
    let mut at = if along { 0.0 } else { length };
    let mut ends = [along, !along];
    let mut part = name.to_owned();
    for (number, way) in (1..).zip(&ways) {
        let bay = bay_name(name, number);
        add(part, at, way.stations[0], ends);
        add(
            named(&bay, "beside"),
            way.stations[1],
            way.stations[3],
            [false; 2],
        );
        part = named(&bay, "past");
        at = way.stations[3];
        ends = [false; 2];
    }
    add(part, at, if along { length } else { 0.0 }, [!along, along]);
    true
}

impl Layer<'_> {
    /// The paths of the bays of a piece: the forks the buses leave the lanes at, those they stop on and those back to the lanes.
    /// `tracks` are those of the lanes of the piece with the number of the lane of each, in the order of [`bay_lane_paths`].
    pub(super) fn lead_bays(
        &mut self,
        index: usize,
        road: &mut Road,
        tracks: &[(usize, TrackId)],
    ) -> Vec<BusStop> {
        let definition = &road.definition;
        let raised = self.network.settings.raise_cant;
        let surface = Surface::of_road(definition);
        let mut stops: Vec<BusStop> = Vec::new();
        for way in definition.bay_ways() {
            let number = stops.iter().filter(|stop| stop.way.lane == way.lane).count();
            let mut parts = (tracks.iter())
                .filter(|(lane, _)| *lane == way.lane)
                .map(|(_, track)| *track)
                .skip(2 * number);
            let (Some(before), Some(beside), Some(after)) = (parts.next(), parts.next(), parts.next()) else {
                continue;
            };
            let data = definition.lanes[way.lane];
            let slowed = |velocity: f32| {
                if data.velocity > 0.0 {
                    data.velocity.min(velocity)
                } else {
                    velocity
                }
            };
            let bay = bay_name(&named(&road.name, &definition.lane_name(way.lane)), number + 1);
            let [into, place, leave] = [0, 1, 2].map(|leg| definition.bay_path(&way, leg, raised));
            let past = definition.part_path(way.lane, way.stations[0], way.stations[1], raised);
            let stand = surface.track(
                named(&bay, "stop"),
                vec![place],
                data.width,
                slowed(STAND_VELOCITY),
            );
            let out = surface.track(named(&bay, "out"), vec![leave], data.width, slowed(OUT_VELOCITY));
            let [stand, out] = [stand, out].map(|track| self.add(&track, None));
            let level = [past, into].map(|path| levelled(&path, raised));
            let fork = surface.track(named(&bay, "fork"), crossing(&level), data.width, data.velocity);
            let fork = self.add(&fork, None);
            self.tie(fork, before, &[beside, stand]);
            // the drivers go on along the lane, those of the buses turn into the bay
            let track = &mut self.network.tracks[fork.index()];
            (track.route_weights, track.bus_fork) = ([100.0, 0.0, 0.0], true);
            self.network.live[beside.index()].links[0][1].get_or_insert(start_of(after));
            self.network.live[after.index()].links[0][0].get_or_insert(Link {
                track: beside,
                path: 0,
                end: 1,
            });
            // where the way out joins the lane, the lane carries on already
            self.tie(out, stand, &[after]);
            road.links.extend([fork, stand, out]);
            stops.push(BusStop::new(
                (index, way),
                [before, fork, beside, stand, out, after],
                self.network,
            ));
        }
        stops
    }
}

impl BusStop {
    fn new(
        (road, way): (usize, BayWay),
        [before, fork, beside, stand, out, after]: [TrackId; 6],
        network: &Network,
    ) -> Self {
        let path = |track: TrackId| network.tracks[track.index()].path(0);
        let line = path(out).length().min(path(beside).length()).max(0.0);
        let short = (STAND_MARGIN / path(stand).length().max(1.0)).min(0.5);
        Self {
            road,
            way,
            before,
            fork,
            beside,
            stand,
            out,
            after,
            line,
            bus_place: path(stand).point(1.0 - short),
            lane_place: path(beside).point(1.0 - line / path(beside).length().max(1.0)),
        }
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `test_road_busbay.cpp` about the ways.

    use super::*;

    /// 24 m in, 20 m along, 12 m out, 3 m deep.
    fn usual(on_left: bool, at: f32) -> BusBay {
        let side = if on_left { "left" } else { "right" };
        BusBay::parse(&format!("{side}:{at}:24:20:12:3:2.5:none")).expect("a bay")
    }

    #[test]
    fn a_way_goes_as_the_traffic_of_its_lane() {
        let mut left = usual(true, 60.0);
        (left.start, left.end) = (left.end, left.start);
        let ways = ways(&[usual(false, 60.0), left], 2, 1, 120.0);
        let found: Vec<_> = (ways.iter())
            .map(|way| (way.bay, way.lane, way.along, way.stations))
            .collect();
        assert_eq!(
            found,
            [
                (1, 0, false, [94.0, 70.0, 50.0, 38.0]),
                (0, 1, true, [26.0, 50.0, 70.0, 82.0])
            ]
        );
    }

    #[test]
    fn there_is_no_way_through_a_bay_too_small_off_the_piece_passed_by_or_across_from_another() {
        let count = |bays: &[BusBay], lanes, backward| ways(bays, lanes, backward, 120.0).len();
        let changed = |change: &dyn Fn(&mut BusBay)| {
            let mut bay = usual(false, 60.0);
            change(&mut bay);
            count(&[bay], 2, 1)
        };
        assert_eq!(changed(&|_| ()), 1);
        assert_eq!(changed(&|bay| bay.stops = false), 0);
        assert_eq!(changed(&|bay| bay.depth = 2.0), 0);
        assert_eq!(changed(&|bay| bay.length = 8.0), 0);
        assert_eq!(changed(&|bay| bay.end = 6.0), 0);
        assert_eq!(changed(&|bay| bay.at = 34.5), 0);
        assert_eq!(changed(&|bay| bay.at = 98.0), 0);
        assert_eq!(count(&[usual(false, 60.0)], 0, 0), 0);
        // both bays beside the only lane: the bus can't be in two of them
        assert_eq!(count(&[usual(false, 60.0), usual(true, 62.0)], 1, 0), 1);
        // one bay after another: a bus can stop between them
        let after = |left: f32| ways(&[usual(false, 60.0), usual(false, 116.0 + left)], 2, 1, 300.0).len();
        assert_eq!((after(19.0), after(21.0)), (1, 2));
    }
}
