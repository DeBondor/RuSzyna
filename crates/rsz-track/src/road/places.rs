// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RoadPoint.cpp, world/Road.cpp
//! The points on the roads tied to the lanes and the rails, and the barriers of the pieces joined to one another.

use rsz_core::TrackId;
use rsz_core::glam::DVec3;
use rsz_scenery::{TrackKind, Way};
use rsz_text::Diagnostics;

use super::axis::Axis;
use super::barrier::{Barrier, BarrierEnd, BarrierLine, BarrierSide, Ending, MEETING, REACH};
use super::busbay::{barrier_parts, first_clear};
use super::lay::ARM_REACH;
use super::point::{RoadPointDefinition, RoadPointKind};
use super::{CrossingPoint, OrderId, PlacedRoadPoint, RoadPoint, Roads, StopLine};
use crate::network::Network;
use crate::settings::Names;
use crate::words::Described;

/// Half the length a vehicle is presumed to have before it is made, metres.
const HALF_VEHICLE: f64 = 2.5;
/// How far a spawn point may be from its lane, metres.
const LANE_REACH: f64 = 3.0;
/// What is farther up or down is on another level, metres.
const LEVEL: f64 = 3.0;
/// How far back from a closed crossing the vehicles standing on the lanes are taken to wait for it, metres.
const QUEUE: f64 = 250.0;
/// The most tracks the rails of a crossing are looked for over.
const MOST_RAILS: usize = 10_000;
/// A barrier ends this far before a junction, metres.
const SETBACK: f64 = 3.0;

/// Whether a track passes a point within a distance, on its level: the distance along the path of it.
fn passes(network: &Network, track: TrackId, point: DVec3, reach: f64) -> Option<(f64, Axis)> {
    let owner = &network.tracks[track.index()];
    // of a crossing the two paths the scenery gives, or a road is made of
    let count = if owner.kind == TrackKind::Plain { 1 } else { 2 };
    owner.design.iter().take(count).find_map(|path| {
        let axis = Axis::of_path(&path.whole);
        let (t, away) = axis.nearest(point);
        let level = (axis.point(t).y - point.y).abs() <= LEVEL;
        (away <= reach && level).then(|| (axis.station(t), axis))
    })
}

impl Roads {
    /// Ties the points to the lanes and the rails.
    pub(super) fn bind_points(
        &mut self,
        network: &Network,
        points: &[Described<RoadPointDefinition>],
        names: &dyn Names,
        diagnostics: &Diagnostics,
    ) {
        for (junction, described) in self.junctions.iter().enumerate() {
            for (gate, lane) in described.gates.iter().enumerate() {
                self.orders
                    .entry(lane.entry)
                    .or_default()
                    .push(OrderId::Gate(junction, gate));
            }
        }
        for described in points {
            let mut position = described.what.position;
            let what = match &described.what.kind {
                RoadPointKind::Crossing {
                    clearance,
                    warning,
                    stop_lines,
                    cell,
                } => {
                    let own = (!described.name().is_empty()).then(|| format!("{}:block", described.name()));
                    let cell_name = cell.clone().or(own);
                    let stops = self.stops(network, position, f64::from(*clearance), described, diagnostics);
                    let crossing = CrossingPoint {
                        clearance: *clearance,
                        warning: *warning,
                        stop_lines: *stop_lines,
                        cell: cell_name.as_deref().and_then(|name| names.cell(name)),
                        cell_name,
                        rails: rails(network, position, f64::from(*clearance), f64::from(*warning)),
                        queue: queue(network, &stops),
                        stops,
                    };
                    for (stop, line) in crossing.stops.iter().enumerate() {
                        let id = OrderId::Stop(self.points.len(), stop);
                        self.orders.entry(line.track).or_default().push(id);
                    }
                    RoadPoint::Crossing(crossing)
                }
                RoadPointKind::Spawn(spawn) => {
                    let lane = self.nearest_lane(network, position).map(|(lane, distance)| {
                        // at the very start of a lane from nowhere the vehicle would hang over its end
                        let from_nowhere = network.live[lane.index()].links[0][0].is_none();
                        (
                            lane,
                            if from_nowhere {
                                distance.max(2.0 * HALF_VEHICLE)
                            } else {
                                distance
                            },
                        )
                    });
                    if lane.is_none() {
                        let message = "it isn't on a lane of a road, there is nowhere to put its vehicles";
                        described.report("spawn", message, diagnostics);
                    }
                    RoadPoint::Spawn {
                        spawn: spawn.clone(),
                        lane,
                    }
                }
                RoadPointKind::Despawn { radius } => {
                    let reach = f64::from(*radius);
                    let lanes = self
                        .roads
                        .iter()
                        .flat_map(|road| road.tracks.iter().chain(&road.links));
                    RoadPoint::Despawn {
                        radius: *radius,
                        lanes: lanes
                            .copied()
                            .filter(|lane| passes(network, *lane, position, reach).is_some())
                            .collect(),
                    }
                }
                RoadPointKind::Crosswalk { length } => {
                    let road = self.road_under(position).map(|(road, t)| {
                        let definition = &self.roads[road].definition;
                        let axis = Axis::of_path(&definition.axis);
                        // the point may be off the axis, the stripes aren't
                        position = axis.point(t);
                        (axis.direction(t), 0.5 * definition.span(t))
                    });
                    RoadPoint::Crosswalk {
                        length: *length,
                        road,
                    }
                }
            };
            self.points.push(PlacedRoadPoint {
                name: described.name().to_owned(),
                position,
                what,
            });
        }
    }

    /// The road which passes under a point, the one whose axis is nearest, and the parameter of its axis there.
    fn road_under(&self, point: DVec3) -> Option<(usize, f64)> {
        let mut best: Option<(f64, (usize, f64))> = None;
        for (index, road) in self.roads.iter().enumerate() {
            let axis = Axis::of_path(&road.definition.axis);
            let (t, away) = axis.nearest(point);
            let on_it =
                away <= 0.5 * road.definition.span(t) + 1.0 && (axis.point(t).y - point.y).abs() <= LEVEL;
            if on_it && best.is_none_or(|(nearest, _)| away < nearest) {
                best = Some((away, (index, t)));
            }
        }
        best.map(|(_, found)| found)
    }

    /// The lane nearest to a point and the distance along it.
    fn nearest_lane(&self, network: &Network, point: DVec3) -> Option<(TrackId, f64)> {
        let mut best: Option<(f64, (TrackId, f64))> = None;
        for lane in self.roads.iter().flat_map(|road| &road.tracks) {
            let path = &network.tracks[lane.index()].design[0].whole;
            let axis = Axis::of_path(path);
            let (t, away) = axis.nearest(point);
            let level = (axis.point(t).y - point.y).abs() <= LEVEL;
            if away < best.map_or(LANE_REACH, |(nearest, _)| nearest) && level {
                best = Some((away, (*lane, axis.station(t))));
            }
        }
        // where the buses turn off into a bay the lane is a fork, which nothing can be put on: that is the end of the lane before it
        for bay in &self.bus_stops {
            let axis = Axis::of_path(&network.tracks[bay.fork.index()].design[0].whole);
            let (t, away) = axis.nearest(point);
            let level = (axis.point(t).y - point.y).abs() <= LEVEL;
            if away < best.map_or(LANE_REACH, |(nearest, _)| nearest) && level {
                let before = Axis::of_path(&network.tracks[bay.before.index()].design[0].whole);
                best = Some((away, (bay.before, before.length())));
            }
        }
        best.map(|(_, found)| found)
    }

    /// Where the vehicles of each lane stop before a level crossing: back along the lane by the clearance.
    fn stops(
        &self,
        network: &Network,
        point: DVec3,
        clearance: f64,
        described: &Described<RoadPointDefinition>,
        diagnostics: &Diagnostics,
    ) -> Vec<StopLine> {
        const MOST_PIECES: usize = 16;
        let Some((index, where_on_axis)) = self.road_under(point) else {
            return Vec::new();
        };
        let road = &self.roads[index];
        if road.definition.is_changing() {
            let message =
                "it lies on a piece of road which gains or loses lanes, the vehicles stop before that piece";
            described.report("crossing", message, diagnostics);
        }
        let mut stops = Vec::new();
        for (number, data) in road.definition.lanes.iter().enumerate() {
            // the path the traffic of the lane comes onto the piece by
            let end = usize::from(!road.definition.is_along(number));
            let Some(mut lane) = road.lanes[end][number] else {
                continue;
            };
            // past the bays for the buses before the crossing it is the part of the lane there
            let own = Axis::of_path(&road.definition.axis);
            for bay in (self.bus_stops.iter()).filter(|bay| bay.road == index && bay.way.lane == number) {
                for (track, station) in [
                    (bay.beside, bay.way.stations[1]),
                    (bay.after, bay.way.stations[3]),
                ] {
                    let start = own.parameter(station);
                    if (bay.way.along && start < where_on_axis) || (!bay.way.along && start > where_on_axis) {
                        lane = track;
                    }
                }
            }
            let curve = |lane: TrackId| Axis::of_path(&network.tracks[lane.index()].design[0].whole);
            let mut axis = curve(lane);
            let mut station = axis.station(axis.nearest(point).0);
            let mut left = clearance;
            for _ in 0..MOST_PIECES {
                if station >= left {
                    station -= left;
                    break;
                }
                // it is on the piece before this one, if there is any: the same lane, not a way through a junction
                let before = network.live[lane.index()].links[0][0]
                    .map(|link| link.track)
                    .filter(|before| {
                        self.road_of(*before)
                            .is_some_and(|road| road.tracks.contains(before))
                            && network.live[before.index()].links[0][1].map(|link| link.track) == Some(lane)
                    });
                // where the lane forks into a bay for the buses, the vehicles stop before the fork, whichever way they go
                let before = before.or_else(|| {
                    let fork = network.live[lane.index()].links[0][0]?.track;
                    let bay = self.bus_stops.iter().find(|bay| bay.fork == fork)?;
                    left = station.max(left - network.tracks[fork.index()].path(0).length());
                    Some(bay.before)
                });
                let Some(before) = before else {
                    station = 0.0;
                    break;
                };
                left -= station;
                lane = before;
                axis = curve(lane);
                station = axis.length();
            }
            let mut add = |track: TrackId, axis: &Axis, station: f64| {
                let t = axis.parameter(station);
                stops.push(StopLine {
                    track,
                    position: axis.point(t),
                    direction: axis.direction(t),
                    width: data.width,
                });
                axis.point(t)
            };
            let across = add(lane, &axis, station);
            // the buses in a bay beside that place don't come by it
            if let Some(bay) = self.bus_stops.iter().find(|bay| bay.beside == lane) {
                let [stand, out] = [bay.stand, bay.out].map(|track| {
                    let axis = curve(track);
                    let station = axis.station(axis.nearest(across).0);
                    (track, axis, station)
                });
                let (track, axis, station) = if out.2 > 0.1 { out } else { stand };
                add(track, &axis, station);
            }
        }
        stops
    }

    /// The barriers of a piece with their ends worked out from what is around it, for who draws them. One broken along a bay for the
    /// buses is as many as the parts of it which stand.
    pub fn barriers(&self, road: usize) -> Vec<BarrierLine> {
        let Some(own) = self.roads.get(road) else {
            return Vec::new();
        };
        let bays = self.bays(road);
        (own.definition.barriers.iter())
            .flat_map(|barrier| barrier_parts(self.barrier_line(road, barrier), barrier.lengths, &bays))
            .collect()
    }

    fn barrier_line(&self, index: usize, barrier: &Barrier) -> BarrierLine {
        let road = &self.roads[index];
        let mut line = line_of(barrier, road.definition.length());
        for end in [0, 1] {
            let (found, neighbour) = self.barrier_end(index, barrier, end);
            line.ends[end] = found;
            if let Some(neighbour) = neighbour {
                // one of the two pieces puts the post they share: the first by name, and otherwise the one kept first
                line.posted[end] = (&road.name, index) < (&self.roads[neighbour].name, neighbour);
                continue;
            }
            let axis = &road.definition.axis;
            let tip = if end == 0 { axis.start } else { axis.end };
            let mut arms = self
                .junctions
                .iter()
                .flat_map(|junction| &junction.definition.arms);
            if barrier.reaches(end) && arms.any(|arm| arm.position.distance(tip) < ARM_REACH) {
                // one led away from the road would get into the corner of the junction
                line.ends[end].style = Ending::Ramp;
                if end == 0 {
                    line.from += SETBACK;
                } else {
                    line.to -= SETBACK;
                }
            }
        }
        line
    }

    /// Follows a barrier from an end of its piece over those it goes on along to where it really ends. The second value is the piece it
    /// goes on to first.
    fn barrier_end(&self, road: usize, barrier: &Barrier, end: usize) -> (BarrierEnd, Option<usize>) {
        /// One around a roundabout has no end to find.
        const MOST_PIECES: usize = 64;
        let mut at = (road, barrier, end);
        let mut neighbour = None;
        let mut beyond = 0.0;
        for _ in 0..MOST_PIECES {
            if beyond > REACH {
                break;
            }
            let next = at.1.reaches(at.2).then(|| self.barrier_next(at)).flatten();
            let Some((next, going_on, joined)) = next else {
                let found = BarrierEnd {
                    beyond: Some(beyond),
                    style: at.1.endings[at.2],
                    length: f64::from(at.1.lengths[at.2]),
                };
                return (found, neighbour);
            };
            neighbour.get_or_insert(next);
            let from = f64::from(going_on.from);
            let to = going_on.end(self.roads[next].definition.length());
            let on_left = going_on.side == BarrierSide::Left;
            let open = first_clear(&self.bays(next), on_left, (from, to), joined == 1);
            if open < to - from {
                // it is broken there along a bay for the buses
                let found = BarrierEnd {
                    beyond: Some(beyond + open),
                    style: Ending::Ramp,
                    length: f64::from(going_on.lengths[1 - joined]),
                };
                return (found, neighbour);
            }
            beyond += to - from;
            at = (next, going_on, 1 - joined);
        }
        let distant = BarrierEnd {
            beyond: None,
            style: barrier.endings[end],
            length: f64::from(barrier.lengths[end]),
        };
        (distant, neighbour)
    }

    /// The barrier of another piece which goes on from an end of one, and by which end of its own.
    fn barrier_next(
        &self,
        (road, barrier, end): (usize, &Barrier, usize),
    ) -> Option<(usize, &Barrier, usize)> {
        let tip = self.barrier_tip(road, barrier, end);
        self.roads
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != road)
            .find_map(|(other, piece)| {
                let definition = &piece.definition;
                let within = 0.5 * definition.span(0.0).max(definition.span(1.0)) + 60.0;
                [0, 1].into_iter().find_map(|end| {
                    let start = if end == 0 {
                        definition.axis.start
                    } else {
                        definition.axis.end
                    };
                    // most of the pieces are nowhere near, which their ends tell
                    if definition.barriers.is_empty() || start.distance(tip) > within {
                        return None;
                    }
                    let found = definition.barriers.iter().find(|other_barrier| {
                        other_barrier.kind == barrier.kind
                            && other_barrier.material == barrier.material
                            && other_barrier.reaches(end)
                            && self.barrier_tip(other, other_barrier, end).distance(tip) < MEETING
                    })?;
                    Some((other, found, end))
                })
            })
    }

    /// Where the line a barrier stands on is at an end of the axis.
    fn barrier_tip(&self, road: usize, barrier: &Barrier, end: usize) -> DVec3 {
        let definition = &self.roads[road].definition;
        let axis = Axis::new(&definition.axis);
        let distance = if end == 0 { 0.0 } else { axis.length() };
        let edge = 0.5 * definition.span(end as f64);
        line_of(barrier, axis.length()).point(&axis.at(distance), edge, distance)
    }
}

/// A barrier with nothing known of its ends.
fn line_of(barrier: &Barrier, length: f64) -> BarrierLine {
    let end = BarrierEnd {
        beyond: None,
        style: Ending::Flare,
        length: 12.0,
    };
    BarrierLine {
        kind: barrier.kind,
        material: barrier.material.clone(),
        on_left: barrier.side == BarrierSide::Left,
        offset: f64::from(barrier.offset),
        from: f64::from(barrier.from),
        to: barrier.end(length),
        ends: [end; 2],
        posted: [true; 2],
    }
}

/// The rails of a crossing: the tracks which pass between the stops, and what leads to them within the warning distance, over both ways
/// of a switch.
fn rails(network: &Network, point: DVec3, clearance: f64, warning: f64) -> Vec<TrackId> {
    let is_rail = |track: TrackId| {
        let owner = &network.tracks[track.index()];
        owner.way == Way::Rail && !owner.made
    };
    // each with how far its two ends are along the rails from the crossing
    let mut found: Vec<(TrackId, [f64; 2])> = Vec::new();
    let mut known = std::collections::BTreeSet::new();
    for track in network
        .near(point, clearance)
        .into_iter()
        .filter(|track| is_rail(*track))
    {
        if let Some((station, axis)) = passes(network, track, point, clearance) {
            // the crossing may be anywhere along the track, which may be much longer than the warning distance
            found.push((track, [station, axis.length() - station]));
            known.insert(track);
        }
    }
    let mut next = 0;
    while let Some((track, ends)) = found.get(next).copied()
        && next < MOST_RAILS
    {
        next += 1;
        for path in &network.live[track.index()].links {
            for (link, gone) in path.iter().zip(ends) {
                let Some(link) = link.filter(|link| gone <= warning && is_rail(link.track)) else {
                    continue;
                };
                if known.insert(link.track) {
                    let paths = network.tracks[link.track.index()].paths.iter();
                    let length = paths.map(|path| path.length()).fold(0.0, f64::max);
                    found.push((link.track, [gone + length; 2]));
                }
            }
        }
    }
    found.into_iter().map(|(track, _)| track).collect()
}

/// The lanes the vehicles wait on while a crossing is closed: those with the stops, and what leads to them.
fn queue(network: &Network, stops: &[StopLine]) -> Vec<TrackId> {
    const MOST_PIECES: usize = 64;
    let mut queue = Vec::new();
    for stop in stops {
        let mut lane = Some(stop.track);
        let mut reach = 0.0;
        for _ in 0..MOST_PIECES {
            let Some(track) = lane.filter(|_| reach < QUEUE) else {
                break;
            };
            if !queue.contains(&track) {
                queue.push(track);
            }
            let owner = &network.tracks[track.index()];
            reach += owner.path(0).end(0).distance(owner.path(0).end(1));
            // the start of a path on which a road forks is that of its first way
            lane = network.live[track.index()].links[0][0].map(|link| link.track);
        }
    }
    queue
}
