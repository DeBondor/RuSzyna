// SPDX-License-Identifier: MPL-2.0
//! A session of simulations on a virtual line, for the tests which play one. Beside `common`, for only they need the network.
#![allow(dead_code)] // each test takes its part

use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_core::{PlayerId, VehicleId};
use rsz_net::content::Manifest;
use rsz_net::roles::Role;
use rsz_net::virtual_net::{LineQuality, VirtualNet};
use rsz_net::{ClientConfig, ClientStage, HostConfig, HostSession};
use rsz_sim::load::{Content, Wish};
use rsz_sim::net::{ClientBridge, HostBridge, Terms, channels};
use rsz_sim::{Action, Rules, Simulation, walker_of};

use crate::common::{WALK, content, run, wish};

/// The host and the players, each with a simulation of their own.
pub struct Play {
    pub net: VirtualNet,
    pub simulation: Simulation,
    pub host: HostBridge,
    pub clients: Vec<ClientBridge>,
    content: Arc<Content>,
    scenery: String,
}

pub const START: (DVec3, f64) = (DVec3::new(-4.1, 1.2, 53.0), 0.0);

fn identity(number: u8) -> [u8; 32] {
    [number; 32]
}

impl Play {
    pub fn new(extra: &[&str]) -> Self {
        Self::on(WALK, extra)
    }

    /// The same in another scenario.
    pub fn on(scenery: &str, extra: &[&str]) -> Self {
        Self::with(content(scenery), &wish(scenery), extra)
    }

    /// The same in a scenery read already, by its wish.
    pub fn with(content: Arc<Content>, wish: &Wish, extra: &[&str]) -> Self {
        let rules = Rules {
            threads: Some(1),
            ..Rules::default().for_session()
        };
        let mut simulation = Simulation::new(&content, rules.clone());
        // it has run for a while before others come
        run(&mut simulation, 2.0);
        for text in extra {
            let order = Action::Spawn((*text).to_owned());
            simulation.enter_alone("Host", START.0, START.1);
            simulation.act(PlayerId(0), &order).expect("there is room");
        }
        simulation.enter_alone("Host", START.0, START.1);
        simulation.step();
        let terms = Terms::of(wish, &rules, simulation.frames());
        let config = HostConfig {
            identity: identity(200),
            session: 77,
            player: Some("Host".into()),
            players: 16,
            role: Role::Moderator,
            scenario: wish.scenery.clone(),
            settings: terms.to_bytes(),
            channels: channels(),
            ..HostConfig::default()
        };
        let mut session = HostSession::new(config, 0.0);
        let mut host = HostBridge::new(&mut simulation, &mut session, terms, START);
        host.pack_at_once();
        Self {
            net: VirtualNet::new(session, 5),
            simulation,
            host,
            clients: Vec::new(),
            content,
            scenery: wish.scenery.clone(),
        }
    }

    pub fn join(&mut self, line: LineQuality) -> usize {
        let number = self.clients.len() as u8 + 1;
        let config = ClientConfig {
            name: format!("P{number}"),
            identity: identity(number),
            host: identity(200),
            channels: channels(),
            ..ClientConfig::default()
        };
        let index = self.net.join(config, line);
        // what is played is told with the welcome
        for _ in 0..3000 {
            self.net.step(0.01);
            self.host.step(&mut self.simulation, &mut self.net.host);
            if self.net.clients[index].session.stage() == ClientStage::Loading {
                break;
            }
        }
        let session = &mut self.net.clients[index].session;
        let welcome = session.welcome().expect("let in");
        let terms = Terms::from_bytes(&welcome.settings).expect("the terms are told");
        assert_eq!(terms.scenery, self.scenery);
        self.clients
            .push(ClientBridge::new(Arc::clone(&self.content), terms));
        session.ready(Manifest::default());
        index
    }

    pub fn step(&mut self) {
        self.net.step(0.01);
        self.host.step(&mut self.simulation, &mut self.net.host);
        for (client, bridge) in self.net.clients.iter_mut().zip(&mut self.clients) {
            bridge.step(&mut client.session);
            assert!(bridge.failure().is_none(), "{:?}", bridge.failure());
        }
    }

    pub fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds * 100.0) as u64 {
            self.step();
        }
    }

    pub fn run_until(&mut self, seconds: f64, done: impl Fn(&Self) -> bool) -> bool {
        for _ in 0..(seconds * 100.0) as u64 {
            if done(self) {
                return true;
            }
            self.step();
        }
        done(self)
    }

    pub fn of(&self, index: usize) -> &Simulation {
        self.clients[index].simulation().expect("it plays")
    }

    pub fn player(&self, index: usize) -> PlayerId {
        self.net.clients[index].session.player()
    }

    pub fn act(&mut self, index: usize, action: &Action) -> Result<(), rsz_sim::Refusal> {
        self.clients[index].act(&mut self.net.clients[index].session, action)
    }

    /// Puts the person of a client at the desk of a cab, on their own machine: the host sees them there soon.
    pub fn put_at_desk(&mut self, index: usize, vehicle: VehicleId, cab: u8) {
        let me = walker_of(self.player(index));
        // the way there is long: the host puts them there, and tells them so
        assert!(self.simulation.seat_person(me, vehicle, cab));
        let own = self.clients[index].simulation_mut().expect("it plays");
        assert!(own.seat_person(me, vehicle, cab));
        self.run(1.0);
    }

    pub fn take(&mut self, index: usize, vehicle: VehicleId, cab: u8) {
        self.put_at_desk(index, vehicle, cab);
        assert_eq!(self.act(index, &Action::TakeCab { vehicle, cab }), Ok(()));
        let has = |play: &Self| play.of(index).desks().of_player(play.player(index)) == Some(vehicle);
        assert!(
            self.run_until(10.0, has),
            "the train doesn't come: {:?}",
            self.clients[index].take_events()
        );
    }

    /// Where a vehicle is on each machine.
    pub fn places(&self, vehicle: VehicleId) -> Vec<DVec3> {
        let place = |simulation: &Simulation| {
            let vehicle = simulation.vehicles().vehicle(vehicle).expect("it is there");
            vehicle.state.frame.position
        };
        let clients = (0..self.clients.len()).map(|index| place(self.of(index)));
        std::iter::once(place(&self.simulation)).chain(clients).collect()
    }
}

/// They play, and have heard where the host has put them.
pub fn is_playing(index: usize) -> impl Fn(&Play) -> bool {
    move |play| {
        let session = &play.net.clients[index].session;
        let Some(own) = play.clients[index].simulation() else {
            return false;
        };
        let feet = |simulation: &Simulation| simulation.folk().feet(walker_of(session.player()));
        session.stage() == ClientStage::Playing
            && feet(own)
                .zip(feet(&play.simulation))
                .is_some_and(|(here, there)| here.distance(there) < 1.0)
    }
}

/// Gives a train some speed on the machine which moves it.
pub fn push(simulation: &mut Simulation, vehicle: VehicleId, metres_per_second: f64) {
    simulation.push_train(vehicle, metres_per_second);
}
