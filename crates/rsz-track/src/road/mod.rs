// SPDX-License-Identifier: MPL-2.0
//! Roads for wheeled traffic: pieces of roads with lanes, junctions with priorities, level crossings which stop the traffic, and the
//! points vehicles appear and vanish at.
//!
//! - [`RoadPlan`] is what a scenery says of them. [`crate::Network::with_roads`] lays their lanes as tracks and gives the [`Roads`].
//! - [`Traffic`] is what changes: who may drive on. [`Roads::orders`] is what a driver sees on a lane, as a signal is to the driver of
//!   a train; [`Roads::update`] moves it on, asking [`Vehicles`] where they are.
//! - The older sceneries have roads which are tracks of their own. They need nothing of this.

mod axis;
pub mod barrier;
mod bay_lanes;
pub mod bridge;
pub mod busbay;
mod busstop;
mod definition;
mod gates;
mod hatch;
mod junction;
mod lay;
mod places;
mod point;
mod read;
mod shape;
#[cfg(test)]
mod tests;
mod traffic;

use std::collections::BTreeMap;

use rsz_core::glam::DVec3;
use rsz_core::{MemCellId, TrackId};
use rsz_scenery::Stretch;
use serde::{Deserialize, Serialize};

pub use axis::{Axis, Frame, rough_lift, rough_step};
pub use bay_lanes::{BayWay, BusStop};
pub use busstop::{LaneUser, StopState};
pub use definition::{
    Bank, LaneChange, Markings, Median, MedianKind, RoadDefinition, Side, SideKind, SurfaceType,
};
pub use gates::GateState;
pub use junction::{Arm, JunctionDefinition, RightOfWay, Turns, WayKind};
pub use lay::RoadPlan;
pub use point::{RoadPointDefinition, RoadPointKind, Spawn, SpawnVehicle};
pub use shape::{Cover, RoadMesh, barrier_shape, crosswalk, road_shape, stop_lines};
pub use traffic::{
    CrossingState, Removal, RoadEffect, RoadVehicle, SpawnState, SpawnedVehicle, Traffic, Vehicles,
};

use crate::connect::Over;

/// A piece of a road, laid.
#[derive(Clone, Debug, PartialEq)]
pub struct Road {
    /// Its name; empty for none.
    pub name: String,
    /// What the scenery says of it.
    pub definition: RoadDefinition,
    /// The path of each lane at the start and at the end of the axis: the same one for a lane which is there all along.
    pub lanes: [Vec<Option<TrackId>>; 2],
    /// The paths of the lanes.
    pub tracks: Vec<TrackId>,
    /// The paths from the lanes at one end to those at the other, of a piece which gains or loses lanes, and those of the bays the buses
    /// stop in.
    pub links: Vec<TrackId>,
    /// The paths which turn the vehicles back at an end which leads nowhere.
    pub turns: Vec<TrackId>,
}

/// A way through a junction from a lane which leads into it.
#[derive(Clone, Debug, PartialEq)]
pub struct GateWay {
    /// The number of the arm it leaves by.
    pub exit: usize,
    /// Which way that is.
    pub kind: WayKind,
    /// The way over the crossing a driver picks for it. None: there is no choice.
    pub over: Option<Over>,
    /// The lane it leads to.
    pub track: TrackId,
    /// Its shape.
    pub path: Stretch,
    /// The ways it can't be taken along with: the number of the lane which leads in, and that of its way.
    pub conflicts: Vec<(usize, usize)>,
}

/// A path the vehicles heading for a junction are looked for on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lane {
    /// The path.
    pub track: TrackId,
    /// Of one on which the road forks: the way a vehicle has to have picked to be heading for the junction.
    pub way: Option<Over>,
}

/// A lane which leads into a junction.
#[derive(Clone, Debug, PartialEq)]
pub struct Gate {
    /// The number of the arm.
    pub arm: usize,
    /// The number of the lane, from the middle of the road, from 1.
    pub lane: i32,
    /// The lane.
    pub entry: TrackId,
    /// The path on from it, or the crossing of paths.
    pub link: TrackId,
    /// Where the lane ends.
    pub line: DVec3,
    /// The ways through.
    pub ways: Vec<GateWay>,
    /// Where the vehicles which come are, the nearest first.
    pub approach: Vec<Lane>,
}

/// A junction, laid.
#[derive(Clone, Debug, PartialEq)]
pub struct Junction {
    /// Its name; empty for none.
    pub name: String,
    /// What the scenery says of it.
    pub definition: JunctionDefinition,
    /// The paths through it.
    pub links: Vec<TrackId>,
    /// The lanes which lead into it, if anybody has to give way there: where three roads meet or more.
    pub gates: Vec<Gate>,
}

/// Where the vehicles of a lane stop before a closed level crossing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StopLine {
    /// The lane.
    pub track: TrackId,
    /// The place.
    pub position: DVec3,
    /// The way the lane goes there, a unit vector.
    pub direction: DVec3,
    /// The width of the lane, metres.
    pub width: f32,
}

/// A point on a road, with what it does in the network.
#[derive(Clone, Debug, PartialEq)]
pub enum RoadPoint {
    /// A level crossing.
    Crossing(CrossingPoint),
    /// Vehicles appear.
    Spawn {
        /// What the scenery says of it.
        spawn: Spawn,
        /// The lane they are put on, and the distance along it, metres. None: the point is on no lane.
        lane: Option<(TrackId, f64)>,
    },
    /// Vehicles are taken away.
    Despawn {
        /// Metres.
        radius: f32,
        /// The lanes they are taken from.
        lanes: Vec<TrackId>,
    },
    /// A pedestrian crossing, for who paints it.
    Crosswalk {
        /// Along the road, metres.
        length: f32,
        /// The way the road goes, and half its width, metres. None: the point is on no road.
        road: Option<(DVec3, f64)>,
    },
}

/// A level crossing in the network.
#[derive(Clone, Debug, PartialEq)]
pub struct CrossingPoint {
    /// Along the road to the stops, metres.
    pub clearance: f32,
    /// How far along the rails a train closes it, metres.
    pub warning: f32,
    /// Lines are painted at the stops.
    pub stop_lines: bool,
    /// The name of the memory cell the scenery tells it by. None: it has neither a cell nor a name.
    pub cell_name: Option<String>,
    /// That cell. None: there is no such, and who makes the cells is to make it, at the place of the point, not to be saved.
    ///
    /// Its first value above 0 closes the crossing, below 0 keeps it open, and 0 leaves it to the trains. The second one is set by the
    /// crossing: 1 while it is closed.
    pub cell: Option<MemCellId>,
    /// Where the vehicles stop.
    pub stops: Vec<StopLine>,
    /// The rails a train closes it from.
    pub rails: Vec<TrackId>,
    /// The lanes the vehicles it holds wait on.
    pub queue: Vec<TrackId>,
}

/// A [`RoadPoint`] with its name and its place.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedRoadPoint {
    /// Its name; empty for none.
    pub name: String,
    /// Where it is; of a pedestrian crossing on the axis of the road.
    pub position: DVec3,
    /// What it is.
    pub what: RoadPoint,
}

/// Who gives an order on a lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OrderId {
    /// A junction, by its number and that of the lane which leads in.
    Gate(usize, usize),
    /// A level crossing, by the number of the point and of the stop.
    Stop(usize, usize),
    /// A bay, by its number, for the bus in it.
    BusStand(usize),
    /// The same, for the lane beside it.
    BusLane(usize),
}

/// An order for the drivers who go along a lane to its end: to them it is what a signal is to the driver of a train.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoadOrder {
    /// Who gives it.
    pub id: OrderId,
    /// Where to stop.
    pub position: DVec3,
    /// To stop there; otherwise there is no limit but `slow`.
    pub stop: bool,
    /// The speed up to there, km/h.
    pub slow: Option<f64>,
}

/// The roads of a scenery in its network. Nothing here changes while the simulation runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Roads {
    roads: Vec<Road>,
    junctions: Vec<Junction>,
    points: Vec<PlacedRoadPoint>,
    /// The road of each path of a road.
    owners: BTreeMap<TrackId, usize>,
    /// The orders on each lane.
    orders: BTreeMap<TrackId, Vec<OrderId>>,
    /// The pieces which have bays for the buses.
    with_bays: Vec<usize>,
    /// The bays the buses stop in.
    bus_stops: Vec<BusStop>,
}

impl Roads {
    /// The pieces of the roads.
    pub fn roads(&self) -> &[Road] {
        &self.roads
    }

    /// The junctions.
    pub fn junctions(&self) -> &[Junction] {
        &self.junctions
    }

    /// The points on the roads.
    pub fn points(&self) -> &[PlacedRoadPoint] {
        &self.points
    }

    /// The bays the buses stop in.
    pub fn bus_stops(&self) -> &[BusStop] {
        &self.bus_stops
    }

    /// Whether there is nothing here to be moved on.
    pub fn is_empty(&self) -> bool {
        self.roads.is_empty() && self.junctions.is_empty() && self.points.is_empty()
    }

    /// The road a lane is of. None for the paths through junctions and those which turn back.
    pub fn road_of(&self, lane: TrackId) -> Option<&Road> {
        self.roads.get(*self.owners.get(&lane)?)
    }

    /// The orders on a lane, as they are now.
    pub fn orders<'a>(&'a self, traffic: &'a Traffic, lane: TrackId) -> impl Iterator<Item = RoadOrder> + 'a {
        let orders = self.orders.get(&lane).map_or(&[][..], Vec::as_slice);
        orders.iter().filter_map(|id| {
            let mut slow = None;
            let (position, stop) = match *id {
                OrderId::Gate(junction, gate) => {
                    let line = self.junctions.get(junction)?.gates.get(gate)?.line;
                    (
                        line,
                        traffic.gate(junction, gate).is_some_and(|gate| gate.blocked),
                    )
                }
                OrderId::Stop(point, stop) => {
                    let RoadPoint::Crossing(crossing) = &self.points.get(point)?.what else {
                        return None;
                    };
                    let closed = traffic.crossing(point).is_some_and(|crossing| crossing.closed);
                    (crossing.stops.get(stop)?.position, closed)
                }
                OrderId::BusStand(bay) => {
                    let held = traffic.bus_stop(bay).is_some_and(StopState::holds_bus);
                    (self.bus_stops.get(bay)?.bus_place, held)
                }
                OrderId::BusLane(bay) => {
                    let stop;
                    (stop, slow) = traffic.bus_stop(bay).map_or((false, None), StopState::lane);
                    (self.bus_stops.get(bay)?.lane_place, stop)
                }
            };
            Some(RoadOrder {
                id: *id,
                position,
                stop,
                slow,
            })
        })
    }
}
