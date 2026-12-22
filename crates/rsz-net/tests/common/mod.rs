// SPDX-License-Identifier: MPL-2.0
//! A game as small as it can be, on each machine of a virtual session: trains which are a place and a speed, and switches.
#![allow(dead_code)]

use rsz_core::glam::DVec3;
use rsz_core::{ByEnd, End, PlayerId, TrackId, VehicleId};
use rsz_net::bounded::Line;
use rsz_net::client::{ClientConfig, ClientEvent, ClientSession, ClientStage};
use rsz_net::content::{Manifest, Part, PartKind};
use rsz_net::crew::HOST;
use rsz_net::fleet::{Coupling, Fleet, FleetVehicle};
use rsz_net::host::{HostConfig, HostEvent, HostSession};
use rsz_net::message::*;
use rsz_net::packet::TrainMotion;
use rsz_net::session::Replicas;
use rsz_net::virtual_net::{LineQuality, VirtualNet};
use std::collections::BTreeMap;

pub fn manifest(version: &str) -> Manifest {
    let part = Part {
        kind: PartKind::Scenery,
        name: Line::tidy("line.scn"),
        version: Line::tidy(version),
        hash: *blake3_short(version),
    };
    Manifest {
        parts: rsz_net::bounded::List::first(vec![part]),
    }
}

fn blake3_short(text: &str) -> Box<[u8; 16]> {
    Box::new(rsz_net::content::fingerprint([("line.scn", text.as_bytes())]))
}

pub fn vehicle(id: u32) -> FleetVehicle {
    FleetVehicle {
        id: VehicleId(id),
        name: Line::tidy(&format!("vehicle {id}")),
        length: 20.0,
        cab: true,
        ends: ByEnd([None, None]),
    }
}

/// Trains of so many vehicles each, one behind the other.
pub fn trains(count: u32, length: u32) -> Vec<FleetVehicle> {
    let mut all: Vec<FleetVehicle> = (0..count * length).map(vehicle).collect();
    for id in 0..count * length {
        let on = |other, other_end| {
            Some(Coupling {
                other: VehicleId(other),
                other_end,
                flags: 3,
            })
        };
        let place = id % length;
        if place > 0 {
            all[id as usize].ends[End::Front] = on(id - 1, End::Rear);
        }
        if place + 1 < length {
            all[id as usize].ends[End::Rear] = on(id + 1, End::Front);
        }
    }
    all
}

/// What one machine has of the world.
#[derive(Default)]
pub struct Game {
    /// The place and the speed of every vehicle which is simulated here.
    pub vehicles: BTreeMap<VehicleId, (f64, f64)>,
    pub switches: BTreeMap<u32, u8>,
    /// Trains without a driver at the controls are braked, m/s2.
    pub braking: f64,
}

impl Game {
    fn step(&mut self, step: f64) {
        for (place, speed) in self.vehicles.values_mut() {
            *place += *speed * step;
            *speed = (*speed - self.braking * step).max(0.0);
        }
    }

    pub fn motion(&self, train: VehicleId, time: f64) -> Option<TrainMotion> {
        let (place, speed) = *self.vehicles.get(&train)?;
        Some(TrainMotion {
            train,
            time,
            track: TrackId(1),
            along: 0.0,
            reversed: false,
            run: 0,
            travelled: place,
            position: DVec3::new(place, 0.0, 0.0),
            speed,
            acceleration: if speed > 0.0 { -self.braking } else { 0.0 },
        })
    }

    /// Gives the state of these vehicles away.
    pub fn give(&mut self, members: &[VehicleId]) -> Vec<u8> {
        let mut state = Vec::new();
        for id in members {
            if let Some((place, speed)) = self.vehicles.remove(id) {
                state.extend(id.0.to_le_bytes());
                state.extend(place.to_le_bytes());
                state.extend(speed.to_le_bytes());
            }
        }
        state
    }

    /// Takes vehicles over which were so a moment ago.
    pub fn take(&mut self, state: &[u8], passed: f64) {
        for one in state.chunks_exact(20) {
            let id = VehicleId(u32::from_le_bytes(one[..4].try_into().unwrap()));
            let place = f64::from_le_bytes(one[4..12].try_into().unwrap());
            let speed = f64::from_le_bytes(one[12..].try_into().unwrap());
            self.vehicles.insert(id, (place + speed * passed, speed));
        }
    }

    /// Takes vehicles over as they were seen here.
    fn take_seen(&mut self, members: &[VehicleId], train: Option<VehicleId>, replicas: &Replicas) {
        let seen = train.and_then(|train| replicas.train(train));
        for id in members {
            let state = seen.map_or((0.0, 0.0), |seen| {
                (seen.travelled + seen.speed * seen.delay, seen.speed)
            });
            self.vehicles.entry(*id).or_insert(state);
        }
    }

    fn state_of_world(&self) -> Vec<u8> {
        self.switches
            .iter()
            .flat_map(|(track, position)| {
                let mut one = track.to_le_bytes().to_vec();
                one.push(*position);
                one
            })
            .collect()
    }

    fn set_world(&mut self, state: &[u8]) {
        self.vehicles.clear();
        self.switches = state
            .chunks_exact(5)
            .map(|one| (u32::from_le_bytes(one[..4].try_into().unwrap()), one[4]))
            .collect();
    }

    fn change(&mut self, change: &WorldChange) {
        if let WorldChange::Switch { track, position } = change {
            self.switches.insert(track.0, *position);
        }
    }
}

/// The virtual session with a game on each machine.
pub struct Play {
    pub net: VirtualNet,
    pub host: Game,
    pub games: Vec<Game>,
    pub host_log: Vec<HostEvent>,
    pub logs: Vec<Vec<ClientEvent>>,
    /// The state of the world is packed for this long, s.
    pub packing: f64,
    packed: Option<(f64, Vec<u8>)>,
    /// How often a client had to begin without the state of a train.
    pub empty_states: usize,
    /// Trains aren't given away.
    pub refuses: bool,
}

pub fn identity(number: u8) -> [u8; 32] {
    [number; 32]
}

pub fn client(number: u8) -> ClientConfig {
    ClientConfig {
        name: format!("P{number}"),
        identity: identity(number),
        host: identity(200),
        ..ClientConfig::default()
    }
}

pub fn config() -> HostConfig {
    HostConfig {
        identity: identity(200),
        session: 77,
        player: Some("Host".into()),
        scenario: "scenery/line.scn".into(),
        content: manifest("1"),
        players: 16,
        ..HostConfig::default()
    }
}

impl Play {
    pub fn new(config: HostConfig, fleet: Vec<FleetVehicle>, seed: u64) -> Self {
        let mut session = HostSession::new(config, 0.0);
        let mut host = Game::default();
        session.set_fleet(fleet);
        let all: Vec<VehicleId> = session.fleet().iter().map(|one| one.id).collect();
        for id in all {
            // the trains stand 100 m apart
            let train = session.fleet().train_of(id).unwrap();
            host.vehicles.insert(id, (f64::from(train.0) * 100.0, 0.0));
        }
        Self {
            net: VirtualNet::new(session, seed),
            host,
            games: Vec::new(),
            host_log: Vec::new(),
            logs: Vec::new(),
            packing: 0.0,
            packed: None,
            empty_states: 0,
            refuses: false,
        }
    }

    pub fn join(&mut self, config: ClientConfig, line: LineQuality) -> usize {
        self.games.push(Game::default());
        self.logs.push(Vec::new());
        self.net.join(config, line)
    }

    /// Joins and waits until they play.
    pub fn enter(&mut self, number: u8, line: LineQuality) -> usize {
        let index = self.join(client(number), line);
        assert!(self.run_until(20.0, |play| play.session(index).stage() == ClientStage::Playing));
        index
    }

    pub fn session(&mut self, index: usize) -> &mut ClientSession {
        &mut self.net.clients[index].session
    }

    pub fn player(&self, index: usize) -> PlayerId {
        self.net.clients[index].session.player()
    }

    pub fn set_speed(&mut self, simulator: Option<usize>, train: u32, speed: f64) {
        let (game, fleet) = match simulator {
            None => (&mut self.host, self.net.host.fleet()),
            Some(index) => (&mut self.games[index], self.net.clients[index].session.fleet()),
        };
        for id in fleet.members(VehicleId(train)) {
            game.vehicles.get_mut(id).unwrap().1 = speed;
        }
    }

    pub fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds * 100.0).round() as u64 {
            self.step();
        }
    }

    /// Runs until it's so. False if it isn't within the time.
    pub fn run_until(&mut self, seconds: f64, done: impl Fn(&mut Self) -> bool) -> bool {
        for _ in 0..(seconds * 100.0) as u64 {
            if done(self) {
                return true;
            }
            self.step();
        }
        done(self)
    }

    pub fn step(&mut self) {
        const STEP: f64 = 0.01;
        self.net.step(STEP);
        self.host.step(STEP);
        self.host_events();
        report(
            &self.host,
            self.net.host.fleet().clone(),
            self.net.host.world_time(),
            |motion| self.net.host.report_train(motion),
        );
        for index in 0..self.games.len() {
            self.games[index].step(STEP);
            self.client_events(index);
            let session = &mut self.net.clients[index].session;
            let (fleet, time) = (session.fleet().clone(), session.world_time());
            report(&self.games[index], fleet, time, |motion| {
                session.report_train(motion)
            });
            if session.wants_checkpoint() {
                let own = session.own_vehicles();
                let game = &mut self.games[index];
                let state = game.give(&own);
                game.take(&state, 0.0);
                session.checkpoint(state);
            }
        }
    }

    fn host_events(&mut self) {
        let host = &mut self.net.host;
        while let Some(event) = host.next_event() {
            match &event {
                HostEvent::WorldWanted => {
                    if host.begin_world() {
                        self.packed = Some((host.time() + self.packing, self.host.state_of_world()));
                    }
                }
                HostEvent::TrainWanted { vehicle, .. } if self.refuses => host.refuse_train(*vehicle),
                HostEvent::TrainWanted { vehicle, .. } => {
                    let members = host.fleet().members(*vehicle).to_vec();
                    give_from_host(host, &mut self.host, &members)
                }
                HostEvent::TrainMoved { vehicles, to, .. } => {
                    if *to == HOST {
                        let train = host.fleet().train_of(vehicles[0]);
                        self.host.take_seen(vehicles, train, host.replicas());
                    } else if vehicles
                        .iter()
                        .any(|vehicle| self.host.vehicles.contains_key(vehicle))
                    {
                        give_from_host(host, &mut self.host, vehicles);
                    }
                }
                HostEvent::TrainLeft {
                    state: Some(state), ..
                }
                | HostEvent::TrainState { state, .. } => {
                    self.host.take(&state.state, host.world_time() - state.at);
                }
                HostEvent::Changed { change, .. } => self.host.change(change),
                HostEvent::Asked { change, .. } => {
                    if host.publish(change.clone()) {
                        self.host.change(change);
                    }
                }
                _ => {}
            }
            self.host_log.push(event);
        }
        if let Some((_, state)) = self.packed.take_if(|(ready, _)| *ready <= host.time()) {
            host.finish_world(state);
        }
        keep_own(&mut self.host, host.fleet(), |vehicle| {
            host.simulator(vehicle) == HOST
        });
    }

    fn client_events(&mut self, index: usize) {
        let session = &mut self.net.clients[index].session;
        let game = &mut self.games[index];
        while let Some(event) = session.next_event() {
            match &event {
                ClientEvent::Welcome(_) => session.ready(manifest("1")),
                ClientEvent::World(state) => game.set_world(state),
                ClientEvent::ConnectionLost => game.vehicles.clear(),
                ClientEvent::TrainGranted {
                    vehicles,
                    at,
                    state,
                    motion,
                } => {
                    self.empty_states += usize::from(state.is_empty());
                    game.take(state, session.world_time() - at);
                    let place = motion.map_or((0.0, 0.0), |motion| (motion.travelled, motion.speed));
                    for vehicle in vehicles {
                        game.vehicles.entry(*vehicle).or_insert(place);
                    }
                }
                ClientEvent::HandOver { .. } => {
                    let vehicles = session.own_vehicles();
                    session.hand_over(&vehicles, game.give(&vehicles));
                }
                ClientEvent::TrainLost { vehicles, .. } => {
                    session.hand_over(vehicles, game.give(vehicles));
                }
                ClientEvent::Changed { change, .. } => game.change(change),
                _ => {}
            }
            self.logs[index].push(event);
        }
        keep_own(game, session.fleet(), |vehicle| session.is_own(vehicle));
    }

    /// A player leaves their train with its state.
    pub fn leave(&mut self, index: usize, mode: LeaveMode) {
        let session = &mut self.net.clients[index].session;
        let own = session.own_vehicles();
        session.leave_train(mode, self.games[index].give(&own));
    }

    /// Takes a train and waits for it.
    pub fn take(&mut self, index: usize, vehicle: u32) {
        let vehicle = VehicleId(vehicle);
        assert!(self.session(index).take_train(vehicle));
        assert!(
            self.run_until(5.0, |play| play.games[index].vehicles.contains_key(&vehicle)),
            "{:?}",
            self.logs[index]
        );
    }

    /// The last one of the events of a client of which something is wanted.
    pub fn last<T>(&self, index: usize, wanted: impl Fn(&ClientEvent) -> Option<T>) -> Option<T> {
        self.logs[index].iter().rev().find_map(wanted)
    }

    pub fn place_seen_by(&self, index: usize, train: u32) -> Option<f64> {
        Some(
            self.net.clients[index]
                .session
                .replicas()
                .train(VehicleId(train))?
                .travelled,
        )
    }
}

fn give_from_host(host: &mut HostSession, game: &mut Game, vehicles: &[VehicleId]) {
    let motion = host
        .fleet()
        .train_of(vehicles[0])
        .and_then(|train| game.motion(train, host.world_time()));
    let state = game.give(vehicles);
    host.grant_train(vehicles, motion, state.clone());
    // what has stayed; the rest is dropped by keep_own()
    game.take(&state, 0.0);
}

/// Drops what has gone over to somebody else.
fn keep_own(game: &mut Game, fleet: &Fleet, is_own: impl Fn(VehicleId) -> bool) {
    game.vehicles
        .retain(|vehicle, _| fleet.get(*vehicle).is_some() && is_own(*vehicle));
}

fn report(game: &Game, fleet: Fleet, time: f64, mut tell: impl FnMut(TrainMotion) -> bool) {
    for id in game.vehicles.keys() {
        if fleet.train_of(*id) == Some(*id)
            && let Some(motion) = game.motion(*id, time)
        {
            tell(motion);
        }
    }
}
