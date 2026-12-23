// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Road.cpp
//! Who may drive into a junction: those who have to give way wait for those with the right of way, and where neither has it, for those
//! who come from the right, or from the opposite side when they turn left across their way.

use rsz_core::VehicleId;
use serde::{Deserialize, Serialize};

use super::axis::plan;
use super::junction::turn_angle;
use super::traffic::{RoadVehicle, Vehicles};
use super::{Gate, Junction, RightOfWay, WayKind};
use crate::network::Network;

/// Between two looks at the traffic, seconds.
const PERIOD: f64 = 0.2;
/// A vehicle so many seconds from the junction matters to the others and is told of them, and so does one this close, however slow.
const NEAR: (f64, f64) = (6.0, 15.0);
/// A vehicle let in this close to the junction is on its way: the others wait for it, metres.
const COMMIT: f64 = 8.0;
/// A vehicle let in which stands still is waited for so long, seconds.
const PATIENCE: f64 = 6.0;
/// A vehicle stops at a stop sign within this of the end of the lane, metres, slower than this, m/s.
const STOP: (f64, f64) = (6.0, 0.3);
/// Slower than this a vehicle stands and waits, m/s.
const STANDING: f64 = 0.5;

/// What goes on at a lane which leads into a junction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GateState {
    /// The vehicle nearest to the junction.
    pub first: Option<VehicleId>,
    /// From the end of the lane, metres.
    pub distance: f64,
    /// m/s, without a sign.
    pub speed: f64,
    half_length: f64,
    /// The ways that vehicle may take, a bit for each.
    taken: u32,
    /// The ways with a vehicle on them.
    inside: u32,
    /// The vehicle is near enough to matter.
    pub active: bool,
    /// It is told to wait.
    pub blocked: bool,
    /// It was let in: the others wait for it.
    pub committed: bool,
    /// It has made its stop at the stop sign.
    stopped: bool,
    /// How long it has been standing there, seconds.
    pub waited: f64,
    /// The same since it was let in.
    idle: f64,
}

/// What goes on at a junction.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct JunctionState {
    pub gates: Vec<GateState>,
    /// To the next look at the traffic, seconds.
    scan: f64,
}

/// The ways a vehicle is going to take, or is on: the one its driver picked, or any of them if none is picked yet.
fn ways_of(gate: &Gate, vehicle: VehicleId, vehicles: &dyn Vehicles) -> u32 {
    let all = (1 << gate.ways.len()) - 1;
    if gate.ways.len() < 2 {
        return all;
    }
    let picked = vehicles.way_over(vehicle, gate.link);
    let way = picked.and_then(|picked| gate.ways.iter().position(|way| way.over == Some(picked)));
    way.map_or(all, |way| 1 << way)
}

/// The numbers of the ways marked by bits.
fn marked(ways: u32) -> impl Iterator<Item = usize> {
    (0..32).filter(move |way| ways & (1 << way) != 0)
}

impl JunctionState {
    pub fn new(junction: &Junction) -> Self {
        Self {
            gates: vec![GateState::default(); junction.gates.len()],
            scan: 0.0,
        }
    }

    pub fn update(&mut self, junction: &Junction, network: &Network, vehicles: &dyn Vehicles, dt: f64) {
        if junction.gates.is_empty() || self.gates.len() != junction.gates.len() {
            return;
        }
        self.scan -= dt;
        if self.scan > 0.0 {
            return;
        }
        let elapsed = PERIOD - self.scan;
        self.scan = PERIOD;
        for (state, gate) in self.gates.iter_mut().zip(&junction.gates) {
            state.look(gate, network, vehicles);
        }
        self.decide(junction, elapsed);
    }

    fn decide(&mut self, junction: &Junction, elapsed: f64) {
        let arm = |gate: usize| &junction.definition.arms[junction.gates[gate].arm];
        let rank = |gate: usize| match arm(gate).priority {
            RightOfWay::Main => 2,
            RightOfWay::None => 1,
            RightOfWay::Yield | RightOfWay::Stop => 0,
        };
        // from the lanes with the right of way on, and among these from the one which waits the longest
        let mut order: Vec<usize> = (0..self.gates.len()).collect();
        order.sort_by(|a, b| {
            rank(*b)
                .cmp(&rank(*a))
                .then(self.gates[*b].waited.total_cmp(&self.gates[*a].waited))
        });
        for index in order {
            let mut state = self.gates[index];
            if state.first.is_none() || !state.active {
                // nobody to tell anything, or too far to be bothered
                (state.blocked, state.committed) = (false, false);
                self.gates[index] = state;
                continue;
            }
            // whether any of the ways of the one here gets in the way of any of those marked of another lane
            let clash = |other: usize, theirs: u32| {
                marked(state.taken).any(|way| {
                    (junction.gates[index].ways[way].conflicts.iter())
                        .any(|(gate, way)| *gate == other && theirs & (1 << way) != 0)
                })
            };
            let precedes = |rival: usize| {
                if rank(rival) != rank(index) {
                    return rank(rival) > rank(index);
                }
                let bearing = turn_angle(-arm(index).direction, arm(rival).direction).to_degrees();
                if bearing < -20.0 && bearing > -160.0 {
                    return true;
                }
                let turns_left = |gate: usize, taken: u32| {
                    taken != 0
                        && marked(taken).all(|way| junction.gates[gate].ways[way].kind == WayKind::Left)
                };
                bearing.abs() <= 20.0
                    && turns_left(index, state.taken)
                    && !turns_left(rival, self.gates[rival].taken)
            };
            let mut blocked = self.gates.iter().enumerate().any(|(other, rival)| {
                if junction.gates[other].arm == junction.gates[index].arm {
                    return false;
                }
                // those who drive through the junction
                if rival.inside != 0 && clash(other, rival.inside) {
                    return true;
                }
                // those who were let in, and those to give way to. One who stands waiting for somebody else isn't waited for: it will be
                // told to wait for this one in turn
                rival.first.is_some()
                    && rival.active
                    && clash(other, rival.taken)
                    && (rival.committed || (precedes(other) && !(rival.blocked && rival.speed < STANDING)))
            });
            if arm(index).priority == RightOfWay::Stop && !state.stopped {
                // the stop has to be made, whatever the traffic
                if state.speed < STOP.1 && state.distance < state.half_length + STOP.0 {
                    state.stopped = true;
                } else {
                    blocked = true;
                }
            }
            state.wait(blocked, elapsed);
            self.gates[index] = state;
        }
    }
}

impl GateState {
    /// Finds who is the first in the line, and who is on the ways through.
    fn look(&mut self, gate: &Gate, network: &Network, vehicles: &dyn Vehicles) {
        let mut nearest: Option<(f64, VehicleId, RoadVehicle)> = None;
        for lane in &gate.approach {
            for vehicle in &network.state(lane.track).vehicles {
                // on a fork those who picked another lane don't come this way
                let picked = lane
                    .way
                    .and_then(|way| Some((way, vehicles.way_over(*vehicle, lane.track)?)));
                if picked.is_some_and(|(way, picked)| way != picked) {
                    continue;
                }
                let Some(found) = vehicles.vehicle(*vehicle) else {
                    continue;
                };
                let distance = plan(found.position).distance(plan(gate.line));
                if nearest.is_none_or(|(least, ..)| distance < least) {
                    nearest = Some((distance, *vehicle, found));
                }
            }
        }
        let first = nearest.map(|(_, vehicle, _)| vehicle);
        if first != self.first {
            *self = Self {
                first,
                blocked: self.blocked,
                ..Self::default()
            };
        }
        self.inside = (network.state(gate.link).vehicles.iter())
            .fold(0, |inside, vehicle| inside | ways_of(gate, *vehicle, vehicles));
        match nearest {
            Some((distance, vehicle, found)) => {
                self.distance = distance;
                self.speed = found.velocity.abs();
                self.half_length = 0.5 * found.length;
                self.taken = ways_of(gate, vehicle, vehicles);
                self.active = distance < NEAR.1.max(self.speed * NEAR.0) + self.half_length;
            }
            None => (self.taken, self.active, self.blocked) = (0, false, false),
        }
    }

    fn wait(&mut self, blocked: bool, elapsed: f64) {
        self.blocked = blocked;
        let stands = self.speed < STANDING;
        if blocked {
            self.committed = false;
            if stands {
                self.waited += elapsed;
            }
        } else if self.committed {
            // one who was let in and doesn't go, for whatever reason, isn't waited for forever
            self.idle = if stands { self.idle + elapsed } else { 0.0 };
            if self.idle > PATIENCE {
                (self.committed, self.idle) = (false, 0.0);
            }
        } else if self.distance < self.half_length + COMMIT {
            (self.committed, self.idle) = (true, 0.0);
        }
    }
}
