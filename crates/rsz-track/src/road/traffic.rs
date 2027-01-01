// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RoadPoint.cpp, world/Road.cpp
//! What changes on the roads: the junctions letting the vehicles in, the level crossings closing, the vehicles which appear and vanish.

use std::collections::BTreeMap;

use rsz_core::glam::DVec3;
use rsz_core::{MemCellId, Rng, TrackId, VehicleId};
use serde::{Deserialize, Serialize};

use super::axis::plan;
use super::busstop::{LaneUser, StopState};
use super::gates::{GateState, JunctionState};
use super::{CrossingPoint, RoadPoint, Roads, Spawn};
use crate::connect::Over;
use crate::network::Network;

/// Between two looks at the rails of a crossing, seconds.
const SCAN: f64 = 0.2;
/// A crossing stays closed so long after the last train was seen, seconds.
const HOLD: f64 = 4.0;
/// A rail vehicle this close to the stops keeps the crossing closed whichever way it goes, metres.
const NEAR_ZONE: f64 = 30.0;
/// A vehicle isn't put on the road with another one this close, metres.
const CLEAR_ZONE: f64 = 20.0;
/// To the next try, when a vehicle can't be put on the road, seconds.
const RETRY: f64 = 1.0;
/// A vehicle of a spawn point which stands still longer is taken off the road, seconds.
const STUCK: f64 = 15.0;
/// Slower than this is standing still, m/s.
const STILL: f64 = 0.1;
/// A vehicle which goes back faster than this is taken off the road, m/s.
const BACKWARDS: f64 = 0.5;

/// What the roads want to know of a vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoadVehicle {
    /// Its middle, in the world.
    pub position: DVec3,
    /// The way its front looks, m/s.
    pub velocity: f64,
    /// Metres.
    pub length: f64,
    /// It is a road vehicle.
    pub on_road: bool,
    /// A player drives it: it isn't taken away.
    pub by_player: bool,
}

/// The vehicles of the simulation, as the roads ask for them. Which are on a track they know of the network.
pub trait Vehicles {
    /// A vehicle, on rails or on a road. None: it isn't on any track, as one of a spawn point which waits for its turn.
    fn vehicle(&self, vehicle: VehicleId) -> Option<RoadVehicle>;

    /// The way over a crossing of paths its driver has picked. None: not yet.
    fn way_over(&self, vehicle: VehicleId, crossing: TrackId) -> Option<Over>;

    /// Where a vehicle on a road is on its lane, for the bays of the buses. None: it isn't on any, or nobody knows.
    fn on_lane(&self, vehicle: VehicleId) -> Option<LaneUser> {
        let _ = vehicle;
        None
    }

    /// The length of a vehicle and of all it pulls, metres.
    fn train_length(&self, vehicle: VehicleId) -> f64 {
        self.vehicle(vehicle).map_or(0.0, |vehicle| vehicle.length)
    }

    /// The first value of a memory cell. 0 by default.
    fn cell(&self, cell: MemCellId) -> f64 {
        let _ = cell;
        0.0
    }
}

/// Why a vehicle is taken off the road.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Removal {
    /// It came to where vehicles vanish.
    Arrived,
    /// It stood still for too long.
    Stuck,
    /// It went backwards.
    Backwards,
}

/// Something to be done by who moves the simulation on.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum RoadEffect {
    /// A vehicle of a spawn point which waits is put on the road, whole, facing the way the lane goes; its driver is told the speed as by
    /// the command `Timetable:`, and forgets the road known before.
    Put {
        /// The vehicle.
        vehicle: VehicleId,
        /// The lane.
        track: TrackId,
        /// Of its middle from the start of the lane, metres.
        distance: f64,
        /// It goes so fast at once, km/h.
        velocity: f32,
    },
    /// A vehicle is taken off its track. One of a spawn point waits there for its next turn ([`Traffic::keeps`]); any other is taken out
    /// of the simulation.
    Remove {
        /// The vehicle.
        vehicle: VehicleId,
        /// Why.
        why: Removal,
    },
    /// The driver of a bus is told to stand where it is, in a bay or before it. He goes on once he is no longer told.
    HoldBus {
        /// The bus.
        vehicle: VehicleId,
    },
    /// The doors of a bus in a bay, and of all it pulls, are opened or closed.
    BusDoors {
        /// The bus.
        vehicle: VehicleId,
        /// Those to the right of the traffic.
        right: bool,
        /// Opened.
        open: bool,
    },
    /// The second value of the memory cell of a level crossing: 1 while it is closed.
    Cell {
        /// The cell.
        cell: MemCellId,
        /// The value.
        closed: bool,
    },
}

/// What goes on at a level crossing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CrossingState {
    /// The vehicles stop.
    pub closed: bool,
    /// What its memory cell was told last.
    told: Option<bool>,
    /// It stays closed so long after the last train was seen, seconds.
    hold: f64,
    scan: f64,
    /// The rail vehicles near, with how far each was the last time, metres.
    seen: BTreeMap<VehicleId, f64>,
}

/// A vehicle of a spawn point.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Pooled {
    vehicle: VehicleId,
    /// Half its length, metres.
    half_length: f64,
    /// How long it has been standing still on the road, seconds.
    standing: f64,
}

/// What goes on at a spawn point.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpawnState {
    pool: Vec<Pooled>,
    /// To the next vehicle, seconds.
    timer: f64,
    rng: Rng,
}

impl SpawnState {
    /// The vehicles made for the point.
    pub fn vehicles(&self) -> impl Iterator<Item = VehicleId> {
        self.pool.iter().map(|entry| entry.vehicle)
    }
}

/// What goes on at a point.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum PointState {
    Crossing(CrossingState),
    Spawn(SpawnState),
    /// Nothing which has to be remembered.
    Plain,
    /// A bay the buses stop in, as it is written down: behind all points, so that a scenery without any is written as it was before there
    /// were these.
    BusStop(StopState),
}

/// A vehicle to be made for a spawn point as the scenery is loaded, so that it needn't be later. It waits off the road, and is given to the
/// point by [`Traffic::keep`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpawnedVehicle {
    /// The number of the point.
    pub point: usize,
    /// Which of [`Spawn::vehicles`] it is.
    pub kind: usize,
    /// Its name.
    pub name: String,
}

/// What changes on the roads of a scenery. It can be saved, and sent over a network.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Written", into = "Written")]
pub struct Traffic {
    junctions: Vec<JunctionState>,
    points: Vec<PointState>,
    bus_stops: Vec<StopState>,
}

/// The same as it is written down.
#[derive(Serialize, Deserialize)]
#[serde(rename = "Traffic")]
struct Written {
    junctions: Vec<JunctionState>,
    points: Vec<PointState>,
}

impl From<Traffic> for Written {
    fn from(traffic: Traffic) -> Self {
        let mut points = traffic.points;
        points.extend(traffic.bus_stops.into_iter().map(PointState::BusStop));
        Self {
            junctions: traffic.junctions,
            points,
        }
    }
}

impl From<Written> for Traffic {
    fn from(written: Written) -> Self {
        let mut traffic = Self {
            junctions: written.junctions,
            ..Self::default()
        };
        for point in written.points {
            match point {
                PointState::BusStop(stop) => traffic.bus_stops.push(stop),
                point => traffic.points.push(point),
            }
        }
        traffic
    }
}

impl Traffic {
    /// At the start of the scenery. `seed` is that of the session. The second value is the vehicles to be made for the spawn points: the
    /// listed ones over and over from a random one on, so that there are some of each.
    pub fn new(roads: &Roads, seed: u64) -> (Self, Vec<SpawnedVehicle>) {
        let mut wanted = Vec::new();
        let mut state = |point: usize| match &roads.points[point].what {
            RoadPoint::Crossing(_) => PointState::Crossing(CrossingState::default()),
            RoadPoint::Spawn { spawn, lane } => {
                let mut rng = Rng::named(seed, &format!("road point {point}"));
                // not all points of one interval start at once
                let timer = rng.range(0.0, f64::from(spawn.interval));
                let kinds = spawn.vehicles.len();
                if kinds > 0 && lane.is_some() {
                    let first = rng.next_u64() as usize % kinds;
                    let name = match &roads.points[point].name {
                        name if name.is_empty() => format!("roadspawn{}", point + 1),
                        name => name.clone(),
                    };
                    wanted.extend((0..spawn.count as usize).map(|number| SpawnedVehicle {
                        point,
                        kind: (first + number) % kinds,
                        name: format!("{name}:{}", number + 1),
                    }));
                }
                PointState::Spawn(SpawnState {
                    pool: Vec::new(),
                    timer,
                    rng,
                })
            }
            _ => PointState::Plain,
        };
        let points = (0..roads.points.len()).map(&mut state).collect();
        let junctions = roads.junctions.iter().map(JunctionState::new).collect();
        let bus_stops = vec![StopState::default(); roads.bus_stops.len()];
        let traffic = Self {
            junctions,
            points,
            bus_stops,
        };
        (traffic, wanted)
    }

    /// Gives a vehicle made for a spawn point to it, with its length in metres. False: there is no such point.
    pub fn keep(&mut self, point: usize, vehicle: VehicleId, length: f64) -> bool {
        let Some(PointState::Spawn(state)) = self.points.get_mut(point) else {
            return false;
        };
        state.pool.push(Pooled {
            vehicle,
            half_length: 0.5 * length,
            standing: 0.0,
        });
        true
    }

    /// Whether a vehicle is one of a spawn point, which it is put on the road by again after it was taken off.
    pub fn keeps(&self, vehicle: VehicleId) -> bool {
        self.points.iter().any(|point| match point {
            PointState::Spawn(state) => state.vehicles().any(|kept| kept == vehicle),
            _ => false,
        })
    }

    /// What goes on at a lane which leads into a junction.
    pub fn gate(&self, junction: usize, gate: usize) -> Option<&GateState> {
        self.junctions.get(junction)?.gates.get(gate)
    }

    /// What goes on at a point which is a level crossing.
    pub fn crossing(&self, point: usize) -> Option<&CrossingState> {
        match self.points.get(point)? {
            PointState::Crossing(state) => Some(state),
            _ => None,
        }
    }

    /// What goes on at a bay the buses stop in.
    pub fn bus_stop(&self, bay: usize) -> Option<&StopState> {
        self.bus_stops.get(bay)
    }

    /// What goes on at a point which is a spawn point.
    pub fn spawn(&self, point: usize) -> Option<&SpawnState> {
        match self.points.get(point)? {
            PointState::Spawn(state) => Some(state),
            _ => None,
        }
    }
}

/// Between two points seen from above, metres.
fn apart(one: DVec3, other: DVec3) -> f64 {
    plan(one).distance(plan(other))
}

impl Roads {
    /// Moves the traffic on by `dt` seconds, before the drivers decide what to do and the vehicles move.
    pub fn update(
        &self,
        traffic: &mut Traffic,
        network: &Network,
        vehicles: &dyn Vehicles,
        dt: f64,
        effects: &mut Vec<RoadEffect>,
    ) {
        for (state, junction) in traffic.junctions.iter_mut().zip(&self.junctions) {
            state.update(junction, network, vehicles, dt);
        }
        for (state, stop) in traffic.bus_stops.iter_mut().zip(&self.bus_stops) {
            state.update((self, stop), network, vehicles, dt, effects);
        }
        for (index, point) in self.points.iter().enumerate() {
            match &point.what {
                RoadPoint::Crossing(crossing) => {
                    if let Some(PointState::Crossing(state)) = traffic.points.get_mut(index) {
                        state.update(crossing, point.position, network, vehicles, dt, effects);
                    }
                }
                RoadPoint::Spawn { spawn, lane } => {
                    self.watch(traffic, index, network, vehicles, dt, effects);
                    if let Some(PointState::Spawn(state)) = traffic.points.get_mut(index) {
                        state.put_on(spawn, *lane, point.position, network, vehicles, dt, effects);
                    }
                }
                RoadPoint::Despawn { radius, lanes } => {
                    for vehicle in lanes.iter().flat_map(|lane| &network.state(*lane).vehicles) {
                        let gone = vehicles.vehicle(*vehicle).is_some_and(|found| {
                            let reach = f64::from(*radius) + 0.5 * found.length;
                            found.on_road
                                && !found.by_player
                                && apart(found.position, point.position) <= reach
                        });
                        let effect = RoadEffect::Remove {
                            vehicle: *vehicle,
                            why: Removal::Arrived,
                        };
                        if gone && !effects.contains(&effect) {
                            effects.push(effect);
                        }
                    }
                }
                RoadPoint::Crosswalk { .. } => {}
            }
        }
    }

    /// Whether a closed level crossing holds the vehicles of a lane.
    pub fn is_held(&self, traffic: &Traffic, lane: TrackId) -> bool {
        self.points
            .iter()
            .enumerate()
            .any(|(index, point)| match &point.what {
                RoadPoint::Crossing(crossing) => {
                    crossing.queue.contains(&lane)
                        && traffic.crossing(index).is_some_and(|state| state.closed)
                }
                _ => false,
            })
    }

    /// Takes the vehicles of a spawn point off the road which got stuck, unless they wait at a level crossing or for a bus in its bay, and those which began to go
    /// backwards.
    fn watch(
        &self,
        traffic: &mut Traffic,
        index: usize,
        network: &Network,
        vehicles: &dyn Vehicles,
        dt: f64,
        effects: &mut Vec<RoadEffect>,
    ) {
        let Some(state) = traffic.spawn(index) else { return };
        let mut pool = state.pool.clone();
        for entry in &mut pool {
            let Some(found) = vehicles.vehicle(entry.vehicle).filter(|found| !found.by_player) else {
                entry.standing = 0.0;
                continue;
            };
            let held = || {
                self.points
                    .iter()
                    .enumerate()
                    .any(|(index, point)| match &point.what {
                        RoadPoint::Crossing(crossing) => {
                            traffic.crossing(index).is_some_and(|state| state.closed)
                                && (crossing.queue.iter())
                                    .any(|lane| network.state(*lane).vehicles.contains(&entry.vehicle))
                        }
                        _ => false,
                    })
            };
            let for_bus = || {
                (traffic.bus_stops.iter().zip(&self.bus_stops))
                    .any(|(state, stop)| state.holds(stop, network, entry.vehicle))
            };
            if found.velocity.abs() > STILL || held() || for_bus() {
                entry.standing = 0.0;
            } else {
                entry.standing += dt;
            }
            let why = if found.velocity < -BACKWARDS {
                Removal::Backwards
            } else if entry.standing > STUCK {
                Removal::Stuck
            } else {
                continue;
            };
            entry.standing = 0.0;
            effects.push(RoadEffect::Remove {
                vehicle: entry.vehicle,
                why,
            });
        }
        if let Some(PointState::Spawn(state)) = traffic.points.get_mut(index) {
            state.pool = pool;
        }
    }
}

impl CrossingState {
    fn update(
        &mut self,
        crossing: &CrossingPoint,
        position: DVec3,
        network: &Network,
        vehicles: &dyn Vehicles,
        dt: f64,
        effects: &mut Vec<RoadEffect>,
    ) {
        self.scan -= dt;
        self.hold -= dt;
        if self.scan <= 0.0 {
            self.scan = SCAN;
            self.look(crossing, position, network, vehicles);
        }
        // the scenery can close it, or keep it open, whatever the trains do
        let control = crossing.cell.map_or(0.0, |cell| vehicles.cell(cell));
        self.closed = control > 0.0 || (control == 0.0 && self.hold > 0.0);
        if self.told != Some(self.closed) {
            self.told = Some(self.closed);
            effects.extend(crossing.cell.map(|cell| RoadEffect::Cell {
                cell,
                closed: self.closed,
            }));
        }
    }

    /// Looks at the rail vehicles near: one on its way here keeps the crossing closed for a while.
    fn look(
        &mut self,
        crossing: &CrossingPoint,
        position: DVec3,
        network: &Network,
        vehicles: &dyn Vehicles,
    ) {
        let mut seen = BTreeMap::new();
        for vehicle in crossing
            .rails
            .iter()
            .flat_map(|rail| &network.state(*rail).vehicles)
        {
            let Some(found) = vehicles.vehicle(*vehicle) else {
                continue;
            };
            let distance = apart(found.position, position);
            seen.entry(*vehicle).or_insert(distance);
            // one which stands still or goes away isn't on its way here, unless it is at the crossing itself. A track may reach farther than
            // the warning distance
            let comes = self
                .seen
                .get(vehicle)
                .is_some_and(|before| distance < before - 0.01);
            if distance < f64::from(crossing.clearance) + NEAR_ZONE
                || (comes && distance <= f64::from(crossing.warning))
            {
                self.hold = HOLD;
            }
        }
        self.seen = seen;
    }
}

impl SpawnState {
    /// Puts a vehicle which waits on the road when its time comes.
    #[allow(clippy::too_many_arguments)]
    fn put_on(
        &mut self,
        spawn: &Spawn,
        lane: Option<(TrackId, f64)>,
        position: DVec3,
        network: &Network,
        vehicles: &dyn Vehicles,
        dt: f64,
        effects: &mut Vec<RoadEffect>,
    ) {
        let Some((lane, distance)) = lane.filter(|_| !self.pool.is_empty()) else {
            return;
        };
        self.timer -= dt;
        if self.timer > 0.0 {
            return;
        }
        self.timer = RETRY;
        // not with something in the way
        let around = [0, 1].map(|end| network.onward(lane, 0, end).map(|(link, _)| link.track));
        let mut near = around
            .into_iter()
            .flatten()
            .chain([lane])
            .flat_map(|track| &network.state(track).vehicles);
        let in_the_way = near.any(|other| {
            vehicles
                .vehicle(*other)
                .is_some_and(|other| apart(other.position, position) < CLEAR_ZONE)
        });
        let ready: Vec<_> = (self.pool.iter())
            .filter(|entry| vehicles.vehicle(entry.vehicle).is_none())
            .copied()
            .collect();
        if in_the_way || ready.is_empty() {
            return;
        }
        let entry = ready[self.rng.next_u64() as usize % ready.len()];
        effects.push(RoadEffect::Put {
            vehicle: entry.vehicle,
            track: lane,
            distance,
            velocity: spawn.velocity,
        });
        let varied = f64::from(spawn.variation) * self.rng.range(-1.0, 1.0);
        self.timer = f64::from(spawn.interval) * (1.0 + varied);
    }
}
