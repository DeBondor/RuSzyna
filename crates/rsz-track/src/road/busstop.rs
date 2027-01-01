// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RoadBusService.h, world/RoadBusService.cpp, world/RoadBusStop.cpp
//! The stop of the buses in a bay beside a road: a bus stands in the bay for a set time with its doors open, waits for a gap in the
//! traffic of the lane it is to come back to, and after a while is let in by that traffic.

use rsz_core::{TrackId, VehicleId};
use rsz_scenery::TrackKind;
use serde::{Deserialize, Serialize};

use super::Roads;
use super::bay_lanes::{BusStop, STAND_MARGIN};
use super::traffic::{RoadEffect, Vehicles};
use crate::network::Network;

/// A bus stands in the bay for so long, seconds.
const STAND_TIME: f64 = 60.0;
/// One which stands short of its place, behind others or something else, has so long to move up to it, seconds.
const SETTLE_TIME: f64 = 5.0;
/// So long with the doors open, the rest is for them to close, seconds.
const DOORS_TIME: f64 = 57.0;
/// A bus waits for a gap so long before the traffic of the lane slows down for it, and until that is stopped for it, seconds.
const PATIENCE: f64 = 8.0;
const LONG_PATIENCE: f64 = 25.0;
/// A bus which was let out can stand so long before the traffic is let go again, seconds.
const IDLE_TIME: f64 = 10.0;
/// Until such a bus is let out again, twice as long each next time, seconds.
const FIRST_PAUSE: f64 = 30.0;
const LONGEST_PAUSE: f64 = 600.0;

/// Slower than this is standing still, m/s.
const STILL: f64 = 0.1;
/// So much short of the place the buses stop at a bus is taken to be there, metres.
const PLACE_REACH: f64 = 8.0;
/// A bus surely stops with this, m/s², after so long, seconds.
const BUS_BRAKING: f64 = 1.0;
const BUS_REACTION: f64 = 0.5;
/// Between two buses in the bay, metres.
const BUS_GAP: f64 = 6.0;
/// Of the rear of the last one which can be short of the part of the bay for the buses, metres.
const TAIL_ROOM: f64 = 3.0;
/// What the traffic slows down to, km/h.
const SLOWED: f64 = 20.0;
/// Of the lane looked at, back from the place the bus comes back at, metres, and over how many tracks.
const LANE_REACH: f64 = 160.0;
const MOST_PARTS: usize = 64;
/// How far back from the bay the vehicles which stand on the lane are taken to wait for a bus, metres.
const QUEUE_REACH: f64 = 250.0;
/// The nearest vehicle has to be away so long, seconds, and so far, metres, for the bus to go.
const GAP: (f64, f64) = (6.0, 12.0);
/// The drivers stop with this, m/s², with so much left over, metres.
const BRAKING: f64 = 2.0;
const BRAKING_ROOM: f64 = 3.0;
/// Of those just past the bay the bus wouldn't get in behind, m/s.
const SLOW_TRAFFIC: f64 = 3.0;

/// A vehicle on a lane, as a stop asks for it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LaneUser {
    /// A computer drives it from here: the stop deals only with these.
    pub driven: bool,
    /// The path of its track it is on.
    pub path: u8,
    /// The axle it is counted by along that path, metres.
    pub along: f64,
    /// From that axle to its front end, metres.
    pub overhang: f64,
    /// m/s, without a sign.
    pub speed: f64,
    /// Metres.
    pub length: f64,
}

/// What is to be seen from the bay at a moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sight {
    /// The first one in the bay.
    bus: Option<VehicleId>,
    /// It stands.
    still: bool,
    /// Nobody on the lane is in its way.
    gap: bool,
    /// Those on the lane would stop short of the place it comes back at.
    held: bool,
    /// One is on its way out of the bay.
    leaving: bool,
    /// The first one is at the place the buses stop at.
    placed: bool,
    /// It has to brake now to stop there.
    braking: bool,
}

/// What the traffic of the lane is told.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Lane {
    #[default]
    Free,
    Slowed,
    Stopped,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Phase {
    #[default]
    Arriving,
    Standing,
    Waiting,
    Released,
}

/// What the bus and the lane beside it are told, a step at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Service {
    phase: Phase,
    lane: Lane,
    bus: Option<VehicleId>,
    /// The bus is to stand, wherever it is.
    holds: bool,
    settled: f64,
    stood: f64,
    waited: f64,
    idle: f64,
    /// The bus waits so long before it is let out again, 0 until it fails to go.
    pause: f64,
}

impl Service {
    fn doors(&self) -> bool {
        self.phase == Phase::Standing && self.stood < DOORS_TIME
    }

    /// The bus was let out time and again and doesn't go: there is nothing to wait for behind it.
    fn stranded(&self) -> bool {
        self.pause > FIRST_PAUSE
    }

    fn step(&mut self, sight: &Sight, dt: f64) {
        if sight.bus != self.bus {
            *self = Self {
                bus: sight.bus,
                ..Self::default()
            };
        }
        if self.bus.is_some() {
            self.advance(sight, dt);
        }
        self.holds = self.bus.is_some()
            && match self.phase {
                Phase::Standing | Phase::Waiting => true,
                Phase::Arriving => sight.braking,
                Phase::Released => false,
            };
        let waits = self.phase == Phase::Waiting;
        self.lane =
            if self.phase == Phase::Released || sight.leaving || (waits && self.waited > LONG_PATIENCE) {
                Lane::Stopped
            } else if waits && self.waited > PATIENCE {
                Lane::Slowed
            } else {
                Lane::Free
            };
    }

    fn advance(&mut self, sight: &Sight, dt: f64) {
        match self.phase {
            Phase::Arriving => {
                self.settled = if sight.still { self.settled + dt } else { 0.0 };
                if sight.still && (sight.placed || self.settled >= SETTLE_TIME) {
                    self.phase = Phase::Standing;
                }
            }
            Phase::Standing => {
                self.stood += dt;
                if self.stood >= STAND_TIME {
                    self.phase = Phase::Waiting;
                }
            }
            Phase::Waiting => {
                self.waited += dt;
                // one bus after another
                let room = sight.gap || (self.waited > PATIENCE && sight.held);
                if self.waited > 0.0 && !sight.leaving && room {
                    (self.phase, self.idle) = (Phase::Released, 0.0);
                }
            }
            Phase::Released => {
                // one which doesn't go, for whatever reason, isn't waited for forever: the traffic has the lane until it is let out
                // again
                self.idle = if sight.still { self.idle + dt } else { 0.0 };
                if self.idle > IDLE_TIME {
                    self.phase = Phase::Waiting;
                    self.pause = (2.0 * self.pause).clamp(FIRST_PAUSE, LONGEST_PAUSE);
                    self.waited = -self.pause;
                }
            }
        }
    }
}

/// What goes on at a bay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StopState {
    service: Service,
    /// The stop is looked after: on a machine which doesn't lead the scenery nobody would ever let a bus go again.
    watched: bool,
    /// There is a bus in the bay the stop deals with, or one on its way out.
    served_now: bool,
    /// The doors were opened, of this bus.
    doors: bool,
    served: Option<VehicleId>,
}

impl StopState {
    /// What a bus at the end of its place in the bay is told: to stand there.
    pub(super) fn holds_bus(&self) -> bool {
        self.watched && self.service.phase != Phase::Released
    }

    /// What the traffic of the lane is told: to stop, or the speed to slow down to, km/h.
    pub(super) fn lane(&self) -> (bool, Option<f64>) {
        match self.service.lane {
            Lane::Free => (false, None),
            Lane::Slowed => (false, Some(SLOWED)),
            Lane::Stopped => (true, None),
        }
    }

    /// The bus in the bay whose doors are open.
    pub fn open_doors(&self) -> Option<VehicleId> {
        self.served.filter(|_| self.doors)
    }
}

/// A vehicle needs so much to stop, at most, metres.
fn stopping_distance(speed: f64) -> f64 {
    speed * speed / (2.0 * BUS_BRAKING) + speed * BUS_REACTION
}

/// The track before one, by its start.
fn track_before(network: &Network, track: TrackId) -> Option<TrackId> {
    network.live[track.index()].links[0][0].map(|link| link.track)
}

/// What a stop looks at.
struct Looker<'a> {
    roads: &'a Roads,
    stop: &'a BusStop,
    network: &'a Network,
    vehicles: &'a dyn Vehicles,
}

impl Looker<'_> {
    fn length(&self, track: TrackId) -> f64 {
        self.network.tracks[track.index()].path(0).length()
    }

    fn on(&self, track: TrackId) -> impl Iterator<Item = (VehicleId, LaneUser)> {
        (self.network.state(track).vehicles.iter()).filter_map(|id| Some((*id, self.vehicles.on_lane(*id)?)))
    }

    /// Whether a vehicle on a fork of a bay heads for the bay.
    fn heads_for_bay(&self, vehicle: VehicleId, track: TrackId) -> bool {
        self.network.tracks[track.index()].bus_fork
            && (self.vehicles.way_over(vehicle, track)).is_some_and(|over| over.path == 1)
    }

    /// The part of the lane the traffic comes by: of the same road or of the one before it, not a way through a junction.
    fn part_before(&self, track: TrackId) -> Option<TrackId> {
        track_before(self.network, track).filter(|before| {
            let owner = &self.network.tracks[before.index()];
            self.roads.owners.contains_key(before) && (owner.kind != TrackKind::Cross || owner.bus_fork)
        })
    }

    /// Whether the traffic of the lane leaves a gap for the bus, and whether it would stop short of it.
    fn lane(&self, bus_length: f64) -> (bool, bool) {
        let (mut gap, mut held) = (true, true);
        let (mut reach, mut track) = (0.0, Some(self.stop.beside));
        for _ in 0..MOST_PARTS {
            let Some(part) = track.filter(|_| reach < LANE_REACH) else {
                break;
            };
            let length = self.length(part);
            for (_, user) in self.on(part).filter(|(id, _)| !self.heads_for_bay(*id, part)) {
                let front = reach + length - user.along - user.overhang;
                if front < GAP.1 + GAP.0 * user.speed {
                    gap = false;
                }
                let line = front - self.stop.line;
                let stops_in = user.speed * user.speed / (2.0 * BRAKING) + BRAKING_ROOM;
                if line < -0.5 || (user.speed > STILL && line < stops_in) {
                    held = false;
                }
            }
            reach += length;
            track = self.part_before(part);
        }
        // those which stand just past the bay leave no room for it either
        let in_way = |(_, user): (VehicleId, LaneUser)| {
            user.speed < SLOW_TRAFFIC && user.along + user.overhang - user.length < bus_length + BRAKING_ROOM
        };
        if self.on(self.stop.after).any(in_way) {
            (gap, held) = (false, false);
        }
        (gap, held)
    }

    /// The bus still counted as on the fork whose front is in the part of the bay for the buses already, and where it is from the start
    /// of that part: less than 0.
    fn bus_on_fork(&self) -> Option<(VehicleId, LaneUser, f64)> {
        let fork = &self.network.tracks[self.stop.fork.index()];
        self.on(self.stop.fork)
            .filter(|(id, user)| user.driven && self.heads_for_bay(*id, self.stop.fork))
            .find_map(|(id, user)| {
                let (along, length, _) = fork.on_fork(user.path, user.along);
                let left = length - along;
                (left < user.overhang).then_some((id, user, -left))
            })
    }

    fn sight(&self) -> Sight {
        let standing = &self.network.state(self.stop.stand).vehicles;
        // those without a driver of their own go along with the one who has it
        let first = (self.on(self.stop.stand))
            .filter(|(_, user)| user.driven)
            .max_by(|(_, a), (_, b)| a.along.total_cmp(&b.along))
            .map(|(id, user)| (id, user, user.along))
            // in a short bay a bus stops with only its front in the part for the buses, and it is counted as on the fork still
            .or_else(|| standing.is_empty().then(|| self.bus_on_fork()).flatten());
        let mut sight = Sight {
            leaving: !self.network.state(self.stop.out).vehicles.is_empty(),
            ..Sight::default()
        };
        if let Some((id, user, along)) = first {
            let left = self.length(self.stop.stand) - STAND_MARGIN - along - user.overhang;
            sight.bus = Some(id);
            sight.still = user.speed < STILL;
            sight.placed = left < PLACE_REACH;
            sight.braking = left < stopping_distance(user.speed);
            (sight.gap, sight.held) = self.lane(user.length);
        }
        sight
    }

    /// The first bus on its way to the bay, on the lane before it or on the pieces of road before that, and how far it has to the fork.
    fn next_bus(&self) -> Option<(VehicleId, LaneUser, f64)> {
        let (mut reach, mut track) = (0.0, Some(self.stop.before));
        for _ in 0..MOST_PARTS {
            let part = track.filter(|_| reach < LANE_REACH)?;
            let next = (self.on(part))
                .filter(|(id, user)| user.driven && self.heads_for_bay(*id, self.stop.fork))
                .max_by(|(_, a), (_, b)| a.along.total_cmp(&b.along));
            let length = self.length(part);
            if let Some((id, user)) = next {
                return Some((
                    id,
                    user,
                    reach + length - STAND_MARGIN - user.along - user.overhang,
                ));
            }
            reach += length;
            track = self.part_before(part);
        }
        None
    }

    /// The first bus on its way to the bay which has to wait before it now, while there is no room.
    fn held_back(&self) -> Option<VehicleId> {
        let taken = |track: TrackId| -> f64 {
            self.on(track)
                .filter(|(id, _)| track != self.stop.fork || self.heads_for_bay(*id, track))
                .map(|(_, user)| user.length + BUS_GAP)
                .sum()
        };
        let taken = taken(self.stop.stand) + taken(self.stop.fork);
        if taken <= 0.0 {
            return None;
        }
        // one alone goes in however long it is
        let (next, user, left) = self.next_bus()?;
        let room = self.length(self.stop.stand) - STAND_MARGIN - taken + TAIL_ROOM;
        (room < self.vehicles.train_length(next) && left < stopping_distance(user.speed)).then_some(next)
    }
}

impl StopState {
    pub(super) fn update(
        &mut self,
        (roads, stop): (&Roads, &BusStop),
        network: &Network,
        vehicles: &dyn Vehicles,
        dt: f64,
        effects: &mut Vec<RoadEffect>,
    ) {
        let looker = Looker {
            roads,
            stop,
            network,
            vehicles,
        };
        let sight = looker.sight();
        self.service.step(&sight, dt);
        self.watched = true;
        self.served_now = sight.bus.is_some() || sight.leaving;
        // a driver who is a little past the place of the order no longer goes by it
        effects.extend(
            (sight.bus.filter(|_| self.service.holds)).map(|vehicle| RoadEffect::HoldBus { vehicle }),
        );
        effects.extend(looker.held_back().map(|vehicle| RoadEffect::HoldBus { vehicle }));
        let open = self.service.doors();
        if let Some(vehicle) = sight.bus
            && open != (self.doors && self.served == Some(vehicle))
        {
            effects.push(RoadEffect::BusDoors {
                vehicle,
                right: stop.on_right(),
                open,
            });
            (self.doors, self.served) = (open, Some(vehicle));
        }
    }

    /// Whether a vehicle may stand for the sake of a bus in the bay: the bus itself, and those which wait behind it on the lane, on the
    /// pieces of road before this one too. Not for the sake of one which doesn't go.
    pub(super) fn holds(&self, stop: &BusStop, network: &Network, vehicle: VehicleId) -> bool {
        // where nobody deals with what is in the bay, or it doesn't go though it is let out, the wait has no end
        if !self.served_now || self.service.stranded() {
            return false;
        }
        let on = |track: TrackId| network.state(track).vehicles.contains(&vehicle);
        if on(stop.stand) {
            return true;
        }
        let (mut reach, mut lane) = (0.0, Some(stop.beside));
        for _ in 0..MOST_PARTS {
            let Some(track) = lane.filter(|_| reach < QUEUE_REACH) else {
                break;
            };
            if on(track) {
                return true;
            }
            reach += network.tracks[track.index()].path(0).length();
            lane = track_before(network, track);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `test_road_busbay.cpp` about the service.

    use super::*;

    const BUS: Option<VehicleId> = Some(VehicleId(1));

    fn run(service: &mut Service, sight: &Sight, seconds: f64) {
        for _ in 0..(seconds * 10.0 + 0.5) as u32 {
            service.step(sight, 0.1);
        }
    }

    fn released(service: &Service) -> bool {
        service.phase == Phase::Released
    }

    #[test]
    fn a_bus_stands_for_its_time_with_the_doors_open_then_waits_for_a_gap() {
        let mut service = Service::default();
        let mut sight = Sight::default();
        run(&mut service, &sight, 5.0);
        assert!(!service.doors());
        sight.bus = BUS;
        run(&mut service, &sight, 5.0);
        // on its way to its place it is told to stop once it has to brake for it
        assert!(!service.doors() && !service.holds);
        sight.braking = true;
        run(&mut service, &sight, 0.1);
        assert!(service.holds);
        (sight.still, sight.placed, sight.gap) = (true, true, true);
        run(&mut service, &sight, 56.0);
        assert!(service.doors() && !released(&service));
        run(&mut service, &sight, 2.0);
        assert!(!service.doors() && !released(&service));
        run(&mut service, &sight, 1.8);
        assert!(!released(&service));
        run(&mut service, &sight, 0.6);
        assert!(released(&service) && service.lane == Lane::Stopped);
        // on its way out nobody comes by, and the next one waits for its own time
        sight = Sight {
            bus: Some(VehicleId(2)),
            still: true,
            gap: true,
            held: true,
            leaving: true,
            placed: true,
            braking: false,
        };
        run(&mut service, &sight, 30.0);
        assert!(!released(&service) && service.lane == Lane::Stopped);
        sight.leaving = false;
        run(&mut service, &sight, 1.0);
        assert_eq!(service.lane, Lane::Free);
    }

    #[test]
    fn the_traffic_slows_down_for_a_bus_which_waits_for_long_and_lets_it_in() {
        let mut service = Service::default();
        let mut sight = Sight {
            bus: BUS,
            still: true,
            placed: true,
            ..Sight::default()
        };
        run(&mut service, &sight, 65.0);
        assert_eq!(service.lane, Lane::Free);
        run(&mut service, &sight, 5.0);
        assert!(service.lane == Lane::Slowed && !released(&service));
        run(&mut service, &sight, 20.0);
        assert!(service.lane == Lane::Stopped && !released(&service));
        sight.held = true;
        run(&mut service, &sight, 0.2);
        assert!(released(&service));
        // it doesn't go: the traffic isn't kept for it forever
        run(&mut service, &sight, 11.0);
        assert!(!released(&service) && service.lane == Lane::Free && !service.stranded());
        // a gap there all the time doesn't close the lane again at once, and each next time it is longer until it does
        sight.gap = true;
        let mut stopped = 0;
        for _ in 0..6000 {
            service.step(&sight, 0.1);
            stopped += u32::from(service.lane == Lane::Stopped);
        }
        assert!(service.stranded() && stopped > 0 && stopped < 6000 / 8);
    }

    #[test]
    fn a_bus_which_has_to_stand_short_of_its_place_moves_up_to_it_unless_it_cannot() {
        let mut service = Service::default();
        let mut sight = Sight {
            bus: BUS,
            still: true,
            ..Sight::default()
        };
        run(&mut service, &sight, 3.0);
        assert!(!service.holds && !service.doors());
        // it moves up, and the time to do so starts anew
        sight.still = false;
        run(&mut service, &sight, 1.0);
        sight.still = true;
        run(&mut service, &sight, 4.0);
        assert!(!service.doors());
        // something keeps it there: it is served where it is
        run(&mut service, &sight, 2.0);
        assert!(service.holds && service.doors());
        // it leaves the bay for good, and nobody is held
        run(&mut service, &Sight::default(), 0.1);
        assert!(!service.holds && !service.doors());
    }
}
