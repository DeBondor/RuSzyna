// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TrkFoll.cpp, world/pathmove.h
//! An axle, or whatever else stands for one, going along the tracks.

use rsz_core::glam::DVec3;
use rsz_core::{EventId, TrackId, VehicleId};
use rsz_scenery::TrackKind;
use serde::{Deserialize, Serialize};

use crate::connect::Over;
use crate::effect::Effect;
use crate::fork::{PathMemory, leaving_path};
use crate::network::Network;
use crate::num::clamp;
use crate::segment::Placement;
use crate::switch::Train;

/// How far the start of a way over a crossing can be from the end of the path an axle leaves, metres.
const CROSS_REACH: f64 = 1.0;
/// The most tracks an axle goes over in one move. The original has no such limit, and stops at a loop of tracks of no
/// length.
const MOST_TRACKS: usize = 100_000;

/// What sets off the events of a track for a vehicle going one way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Armed {
    /// Those of the start and of the end which need a driver.
    driven: [bool; 2],
    /// Those which don't.
    any: [bool; 2],
}

impl Armed {
    const ALL: Self = Self {
        driven: [true; 2],
        any: [true; 2],
    };
}

/// An axle on the tracks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Follower {
    track: Option<TrackId>,
    /// The path the axle is on. On a switch it keeps to it whichever way the switch is thrown under it.
    path: u8,
    distance: f64,
    /// Turned to the end of the track, or to its start.
    forwards: bool,
    armed: Armed,
    memory: PathMemory,
    /// The switch it ran onto from its points, until it is asked for.
    facing: Option<TrackId>,
    place: Placement,
}

impl Default for Follower {
    fn default() -> Self {
        Self {
            track: None,
            path: 0,
            distance: 0.0,
            forwards: true,
            armed: Armed::ALL,
            memory: PathMemory::default(),
            facing: None,
            place: Placement::default(),
        }
    }
}

/// What an axle has to know of its vehicle to go along the tracks.
pub struct Run<'a> {
    /// The vehicle.
    pub vehicle: VehicleId,
    /// What the tracks want to know of it.
    pub train: Train,
    /// This is the first axle of the vehicle: it sets off the events, and takes the vehicle from track to track.
    pub primary: bool,
    /// The vehicle runs on rails.
    pub on_rails: bool,
    /// The driver of the train is in this vehicle.
    pub driver: bool,
    /// There is somebody in an active cab.
    pub cab_occupied: bool,
    /// Which way the driver of the train means to go: positive to the front of this vehicle. None: nobody drives it.
    pub intended: Option<f64>,
    /// The ways over crossings the other axles of the vehicle are on, then those of the vehicle before it, then of the one
    /// after it.
    pub others: &'a [(TrackId, u8)],
    /// The way the driver picked over a crossing.
    pub wish: &'a mut dyn FnMut(&Network, TrackId) -> Option<Over>,
}

/// A stretch of a track an axle went along, as distances along its path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Passage {
    /// The track.
    pub track: TrackId,
    /// Its path.
    pub path: u8,
    /// From here.
    pub from: f64,
    /// To here.
    pub to: f64,
}

/// Where a follower stands, to be saved and put back by [`Follower::place`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Position {
    /// The track.
    pub track: TrackId,
    /// The path of a switch, or the way over a crossing.
    pub path: u8,
    /// The distance from the start of the path, metres.
    pub distance: f64,
    /// Turned to the end of the track, or to its start.
    pub forwards: bool,
}

/// The way onto the next track.
struct Entry {
    track: TrackId,
    path: u8,
    distance: f64,
    turns: bool,
    /// A switch entered from behind.
    trails: bool,
    /// A switch entered from its points.
    facing: bool,
}

impl Follower {
    /// Puts an axle on a track, at the start of it. The events of the track are set off as for one which has just come onto
    /// it. `distance` is gone afterwards with [`Follower::advance`].
    pub fn put(
        &mut self,
        network: &mut Network,
        track: TrackId,
        forwards: bool,
        run: &mut Run<'_>,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let Some(owner) = network.track(track) else {
            return false;
        };
        let (kind, ways) = (owner.kind, owner.paths.len());
        self.forwards = forwards;
        self.facing = None;
        self.path = match kind {
            TrackKind::Cross => {
                let over = pick(network, run, track, ways);
                if over.forwards {
                    self.forwards = !self.forwards;
                }
                over.path
            }
            TrackKind::Switch => network.state(track).set & 1,
            _ => 0,
        };
        self.move_to(network, track, run.vehicle, effects);
        if kind == TrackKind::Switch {
            self.memory.record(track, self.path);
        }
        self.armed = Armed::ALL;
        self.distance = 0.0;
        self.settle(network);
        true
    }

    /// Puts an axle where a saved simulation had it, without setting anything off. False: there is no such place.
    pub fn place(
        &mut self,
        network: &mut Network,
        at: Position,
        vehicle: VehicleId,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let Some(owner) = network.track(at.track) else {
            return false;
        };
        let known = usize::from(at.path) < owner.paths.len();
        let length = owner.path(at.path).length();
        if self.track != Some(at.track) {
            self.move_to(network, at.track, vehicle, effects);
        }
        self.path = if known { at.path } else { 0 };
        self.facing = None;
        self.forwards = at.forwards;
        self.distance = if at.distance.is_finite() {
            clamp(at.distance, 0.0, length)
        } else {
            0.0
        };
        self.settle(network);
        true
    }

    /// Takes the axle off the tracks for good. The sections go on counting it: a vehicle taken out of the simulation goes
    /// through [`Follower::remove`].
    pub fn detach(&mut self) {
        self.track = None;
        self.path = 0;
        self.memory.clear();
        self.facing = None;
    }

    /// Takes the axle off the tracks, and out of the sections of its track.
    pub fn remove(&mut self, network: &mut Network, vehicle: VehicleId, effects: &mut Vec<Effect>) {
        if let Some(track) = self.track {
            network.count_axle(track.index(), -1, vehicle, effects);
        }
        self.detach();
    }

    /// Onto the new track first, and only then off the old one, so that a section both are in isn't free for a moment.
    fn move_to(
        &mut self,
        network: &mut Network,
        track: TrackId,
        vehicle: VehicleId,
        effects: &mut Vec<Effect>,
    ) {
        network.count_axle(track.index(), 1, vehicle, effects);
        if let Some(old) = self.track.replace(track) {
            network.count_axle(old.index(), -1, vehicle, effects);
        }
    }

    /// The track the axle is on.
    pub fn track(&self) -> Option<TrackId> {
        self.track
    }

    /// The path of that track.
    pub fn path(&self) -> u8 {
        self.path
    }

    /// The distance from the start of the path, metres.
    pub fn distance(&self) -> f64 {
        self.distance
    }

    /// Whether the axle is turned to the end of the track.
    pub fn forwards(&self) -> bool {
        self.forwards
    }

    /// 1 when turned to the end of the track, -1 to its start.
    pub fn direction(&self) -> f64 {
        if self.forwards { 1.0 } else { -1.0 }
    }

    /// Where the axle is, turned as the axle is.
    pub fn placement(&self) -> &Placement {
        &self.place
    }

    /// Where the axle stands, to be saved.
    pub fn position(&self) -> Option<Position> {
        Some(Position {
            track: self.track?,
            path: self.path,
            distance: self.distance,
            forwards: self.forwards,
        })
    }

    /// The paths of the switches the axle ran over last.
    pub fn memory(&self) -> &PathMemory {
        &self.memory
    }

    /// The switch the axle ran onto from its points since this was asked last. The vehicle looks whether its axles go
    /// different ways: [`crate::fork::forked`].
    pub fn take_facing(&mut self) -> Option<TrackId> {
        self.facing.take()
    }

    /// The length of the path the axle is on, metres.
    pub fn length(&self, network: &Network) -> f64 {
        (self.track.and_then(|track| network.track(track)))
            .map_or(0.0, |track| track.path(self.path).length())
    }

    /// Whether a move keeps the axle on its path, over a track with no events: it can be made with
    /// [`Follower::move_on_path`], by any thread.
    pub fn stays_on_path(&self, network: &Network, distance: f64) -> bool {
        let Some(track) = self.track.and_then(|track| network.track(track)) else {
            return false;
        };
        self.facing.is_none()
            && track.events.is_empty()
            && on_path(self.goes_to(distance), track.path(self.path).length())
    }

    /// Whether a move takes the axle off its path, or there is a switch to be asked for with [`Follower::take_facing`].
    pub fn leaves_path(&self, network: &Network, distance: f64) -> bool {
        self.track.is_some()
            && (self.facing.is_some() || !on_path(self.goes_to(distance), self.length(network)))
    }

    /// Moves an axle which stays on its path.
    pub fn move_on_path(&mut self, network: &Network, distance: f64) {
        self.distance = self.goes_to(distance);
        self.settle(network);
    }

    fn goes_to(&self, distance: f64) -> f64 {
        self.distance + distance * self.direction()
    }

    /// Works out again where the axle is, after its track has moved.
    pub fn settle(&mut self, network: &Network) {
        if let Some(track) = self.track {
            let place = network.placement(track, self.path, self.distance);
            self.place = if self.forwards { place } else { place.reversed() };
        }
    }

    /// Goes along the tracks by a distance, metres: positive the way the axle is turned. Events are set off, switches run
    /// through are thrown over. False: the vehicle is to be taken out of the simulation, as it came into a portal.
    pub fn advance(
        &mut self,
        network: &mut Network,
        distance: f64,
        run: &mut Run<'_>,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let moving = run.train.speed_kmh > 0.01;
        let mut left = distance * self.direction();
        if !left.is_finite() {
            return self.track.is_some();
        }
        for _ in 0..MOST_TRACKS {
            let Some(track) = self.track else { return false };
            self.set_off(network, track, left, moving, run, effects);
            let to = self.distance + left;
            let length = self.length(network);
            if on_path(to, length) {
                if run.primary {
                    let events = &network.tracks[track.index()].events;
                    if run.cab_occupied {
                        queue(&events.standing_driven, run.vehicle, effects);
                    }
                    queue(&events.standing_any, run.vehicle, effects);
                }
                self.distance = to;
                self.settle(network);
                return true;
            }
            let end = u8::from(to >= 0.0);
            // only the first axle takes the vehicle along
            let carries = run.primary && network.depart(track.index(), run.vehicle);
            let entry = self.enter_next(network, track, end, run, effects);
            let Some(entry) = entry else { return false };
            let over = if end == 0 { to } else { to - length };
            left = if entry.turns { -over } else { over };
            if carries {
                if !network.arrive(entry.track.index(), run.vehicle, &run.train, effects) {
                    return false;
                }
                self.armed = Armed::ALL;
            }
        }
        self.settle(network);
        true
    }

    /// Sets off the events of the track the axle is on.
    fn set_off(
        &mut self,
        network: &Network,
        track: TrackId,
        left: f64,
        moving: bool,
        run: &Run<'_>,
        effects: &mut Vec<Effect>,
    ) {
        let events = &network.tracks[track.index()].events;
        if events.is_empty() {
            return;
        }
        if !moving {
            if run.driver {
                queue(&events.driven[0], run.vehicle, effects);
            }
            queue(&events.any[0], run.vehicle, effects);
            return;
        }
        if !run.primary {
            return;
        }
        let forwards = left > 0.0;
        // a driver's train sets off only the events of the end it means to go to; others can't be asked
        let wanted = match run.intended {
            None => left,
            Some(intended) => self.direction() * intended,
        };
        if left == 0.0 || wanted == 0.0 || (wanted > 0.0) != forwards {
            return;
        }
        let end = usize::from(forwards);
        // put out in any case: who takes the controls later doesn't set them off
        if std::mem::take(&mut self.armed.driven[end]) && run.driver {
            queue(&events.driven[1 + end], run.vehicle, effects);
        }
        if std::mem::take(&mut self.armed.any[end]) {
            queue(&events.any[1 + end], run.vehicle, effects);
        }
    }

    /// Goes over an end of the path onto the next track.
    fn enter_next(
        &mut self,
        network: &mut Network,
        track: TrackId,
        end: u8,
        run: &mut Run<'_>,
        effects: &mut Vec<Effect>,
    ) -> Option<Entry> {
        let entry = match self.next(network, track, end, run) {
            Some(entry) => {
                if entry.trails {
                    let speed = run.on_rails.then_some(run.train.speed_kmh);
                    network.trail(entry.track.index(), entry.path, run.vehicle, speed, effects);
                }
                self.move_to(network, entry.track, run.vehicle, effects);
                entry
            }
            None => {
                // nowhere to go. The original doesn't count the axle there, nor out of the sections it leaves: a section a
                // vehicle ran off from stays taken
                let link = network.run_off(track, self.path, end)?;
                self.track = Some(link.track);
                Entry {
                    track: link.track,
                    path: 0,
                    distance: 0.0,
                    turns: end == 0,
                    trails: false,
                    facing: false,
                }
            }
        };
        self.enter(network, &entry);
        Some(entry)
    }

    fn enter(&mut self, network: &Network, entry: &Entry) {
        self.track = Some(entry.track);
        self.path = entry.path;
        self.distance = entry.distance;
        if entry.turns {
            self.forwards = !self.forwards;
        }
        if network
            .track(entry.track)
            .is_some_and(|track| track.kind == TrackKind::Switch)
        {
            self.memory.record(entry.track, entry.path);
            if entry.facing {
                self.facing = Some(entry.track);
            }
        }
    }

    /// Where an axle comes past an end of its path.
    fn next(&self, network: &Network, track: TrackId, end: u8, run: &mut Run<'_>) -> Option<Entry> {
        let path = match network.track(track)?.kind {
            TrackKind::Switch => {
                let set = network.state(track).set & 1;
                // on a switch thrown under it, it leaves by the path it came onto
                leaving_path(Some(self.path), set).unwrap_or(set)
            }
            _ => self.path,
        };
        // of a crossing left by the way the axle came onto it, the original looks for the neighbour at the other end of the
        // way when the axle has turned back on it, and the car jumps over the crossing. Here it goes back where it came from
        let (link, turns) = network.onward(track, path, end)?;
        let owner = network.track(link.track)?;
        let (path, turns, trails, facing) = match owner.kind {
            TrackKind::Cross => {
                let wish = pick(network, run, link.track, owner.paths.len());
                let over = self.way_from(network, track, link.track, wish, end, run);
                (over.path, over.forwards != (end != 0), false, false)
            }
            // from behind it goes its own way, and from the points the way the switch is set to
            TrackKind::Switch if link.end == 0 => (network.state(link.track).set & 1, turns, false, true),
            TrackKind::Switch => (link.path & 1, turns, true, false),
            _ => (0, turns, false, false),
        };
        let at_end = (end == 0) != turns;
        Some(Entry {
            track: link.track,
            path,
            distance: if at_end { owner.path(path).length() } else { 0.0 },
            turns,
            trails,
            facing,
        })
    }

    /// The way over a crossing for an axle which comes onto it by an end of its path: that of another axle which is on the
    /// crossing already, or the one the driver picked, or, if neither starts where the axle comes on, the one which leads the
    /// most straight on.
    fn way_from(
        &self,
        network: &Network,
        track: TrackId,
        crossing: TrackId,
        wish: Over,
        end: u8,
        run: &Run<'_>,
    ) -> Over {
        let (Some(own), Some(crossing_track)) = (network.track(track), network.track(crossing)) else {
            return wish;
        };
        let segment = own.path(self.path);
        let joint = segment.end(usize::from(end));
        let start = |over: Over| {
            let way = crossing_track.paths.get(usize::from(over.path))?;
            let point = way.end(over.entry_end());
            let along = way.point(if over.forwards { 0.05 } else { 0.95 }) - point;
            Some((point, along))
        };
        let starts_here =
            |over: Over| start(over).is_some_and(|(point, _)| point.distance(joint) < CROSS_REACH);
        let both = |path: u8| [true, false].map(|forwards| Over { path, forwards });
        for (_, path) in run.others.iter().filter(|(other, _)| *other == crossing) {
            // a vehicle going back over the crossing comes onto the way at its other end
            if let Some(over) = both(*path).into_iter().find(|over| starts_here(*over)) {
                return over;
            }
        }
        if starts_here(wish) {
            return wish;
        }
        let incoming = joint - segment.point(if end == 0 { 0.05 } else { 0.95 });
        let ways: Vec<_> = (0..crossing_track.paths.len() as u8)
            .flat_map(both)
            .filter_map(|over| start(over).map(|(point, along)| (over, point.distance(joint), along)))
            .collect();
        let nearest = ways.iter().fold(CROSS_REACH, |nearest, way| nearest.min(way.1));
        if nearest >= CROSS_REACH {
            // the crossing isn't joined with the path, though it says so
            return wish;
        }
        let mut result = wish;
        let mut straightest = -2.0;
        for (over, distance, along) in ways {
            if distance > nearest + 0.05 {
                continue;
            }
            let straight = if incoming.length_squared() > 0.0 && along.length_squared() > 0.0 {
                incoming.normalize().dot(along.normalize())
            } else {
                -1.0
            };
            if straight > straightest {
                straightest = straight;
                result = over;
            }
        }
        result
    }

    /// Goes along the tracks as an axle would, but changes nothing on them: for looking ahead. Where the tracks end it stops,
    /// and returns what was left to go, metres. The stretches it went along are added to `passages`.
    pub fn probe(
        &mut self,
        network: &Network,
        distance: f64,
        run: &mut Run<'_>,
        passages: &mut Vec<Passage>,
    ) -> f64 {
        let mut left = distance * self.direction();
        if !left.is_finite() {
            return 0.0;
        }
        for _ in 0..MOST_TRACKS {
            let Some(track) = self.track else {
                return left.abs();
            };
            let to = self.distance + left;
            let length = self.length(network);
            let there = clamp(to, 0.0, length);
            passages.push(Passage {
                track,
                path: self.path,
                from: self.distance,
                to: there,
            });
            if on_path(to, length) {
                self.distance = to;
                break;
            }
            let end = u8::from(to >= 0.0);
            let over = if end == 0 { to } else { to - length };
            let Some(entry) = self.next(network, track, end, run) else {
                self.distance = there;
                self.settle(network);
                return over.abs();
            };
            self.enter(network, &entry);
            left = if entry.turns { -over } else { over };
        }
        self.settle(network);
        0.0
    }

    /// The phase of the joints of the rails at a point `offset` metres ahead of the axle; see [`Network::rail_phase`].
    pub fn rail_phase(&self, network: &Network, offset: f64) -> Option<f64> {
        network.rail_phase(self.track?, self.goes_to(offset))
    }

    /// The same by all the joints there are; see [`Network::joint_phase`].
    pub fn joint_phase(&self, network: &Network, offset: f64) -> Option<f64> {
        network.joint_phase(self.track?, self.goes_to(offset))
    }

    /// The joint of a switch nearest to a point `offset` metres ahead of the axle; see [`Network::joint_of_switch`].
    pub fn joint_of_switch(&self, network: &Network, offset: f64) -> Option<crate::rail_joints::SwitchJoint> {
        network.joint_of_switch(self.track?, self.path, self.goes_to(offset))
    }

    /// The curvature the buckle of the track adds under the axle, averaged over `base` metres; see
    /// [`Network::buckle_curvature`].
    pub fn buckle_curvature(&self, network: &Network, base: f64) -> f64 {
        self.track
            .map_or(0.0, |track| network.buckle_curvature(track, self.distance, base))
    }

    /// How the unevenness bends the track under the axle; see [`Network::uneven_bend`].
    pub fn uneven_bend(&self, network: &Network) -> DVec3 {
        self.track.map_or(DVec3::ZERO, |track| {
            network.uneven_bend(track, self.path, self.distance)
        })
    }

    /// The level direction of the path under the axle, with its buckle and its unevenness, `reach` metres behind and ahead of
    /// it, the way the axle is turned. Zero without a track.
    pub fn path_direction(&self, network: &Network, reach: f64) -> DVec3 {
        let Some(track) = self.track else {
            return DVec3::ZERO;
        };
        let length = self.length(network);
        let at = |distance: f64| {
            network
                .placement(track, self.path, clamp(distance, 0.0, length))
                .position
        };
        let mut direction = (at(self.distance + reach) - at(self.distance - reach)) * self.direction();
        direction.y = 0.0;
        let size = direction.length();
        if size > 1e-6 {
            direction / size
        } else {
            DVec3::ZERO
        }
    }
}

/// The way the driver picked over a crossing, or the first one if there is no such.
fn pick(network: &Network, run: &mut Run<'_>, crossing: TrackId, ways: usize) -> Over {
    (run.wish)(network, crossing)
        .filter(|over| usize::from(over.path) < ways)
        .unwrap_or(Over {
            path: 0,
            forwards: true,
        })
}

/// Whether a place is on a path of this length.
fn on_path(distance: f64, length: f64) -> bool {
    distance >= 0.0 && distance <= length
}

fn queue(events: &[EventId], vehicle: VehicleId, effects: &mut Vec<Effect>) {
    effects.extend(events.iter().map(|event| Effect::Event {
        event: *event,
        vehicle: Some(vehicle),
        behind: None,
    }));
}
