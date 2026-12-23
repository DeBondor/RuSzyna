// SPDX-License-Identifier: MPL-2.0
//! Simulations of several machines in one session, over a bad line.
#![cfg(feature = "net")]

mod common;

use common::{WALK, content, run, speed, vehicle, wish};
use rsz_core::glam::DVec3;
use rsz_core::{End, Frame, PlayerId, VehicleId};
use rsz_input::{Command, Phase};
use rsz_net::content::Manifest;
use rsz_net::roles::Role;
use rsz_net::virtual_net::{LineQuality, VirtualNet};
use rsz_net::{ClientConfig, ClientStage, HostConfig, HostSession};
use rsz_sim::net::{ClientBridge, HostBridge, Terms, channels};
use rsz_sim::{Action, FRAME, Leaving, Rules, Simulation, walker_of};
use rsz_vehicle_def::fiz::Couplings;
use rsz_walk::WalkInput;

/// The host and the players, each with a simulation of their own.
struct Play {
    net: VirtualNet,
    simulation: Simulation,
    host: HostBridge,
    clients: Vec<ClientBridge>,
}

const START: (DVec3, f64) = (DVec3::new(-4.1, 1.2, 53.0), 0.0);

fn identity(number: u8) -> [u8; 32] {
    [number; 32]
}

impl Play {
    fn new(extra: &[&str]) -> Self {
        let rules = Rules {
            threads: Some(1),
            ..Rules::default().for_session()
        };
        let content = content(WALK);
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
        let terms = Terms::of(&wish(WALK), &rules, simulation.frames());
        let config = HostConfig {
            identity: identity(200),
            session: 77,
            player: Some("Host".into()),
            players: 16,
            role: Role::Moderator,
            scenario: WALK.into(),
            settings: terms.to_bytes(),
            channels: channels(),
            ..HostConfig::default()
        };
        let mut session = HostSession::new(config, 0.0);
        let host = HostBridge::new(&mut simulation, &mut session, terms, START);
        Self {
            net: VirtualNet::new(session, 5),
            simulation,
            host,
            clients: Vec::new(),
        }
    }

    fn join(&mut self, line: LineQuality) -> usize {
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
        assert_eq!(terms.scenery, WALK);
        self.clients.push(ClientBridge::new(content(WALK), terms));
        session.ready(Manifest::default());
        index
    }

    fn step(&mut self) {
        self.net.step(0.01);
        self.host.step(&mut self.simulation, &mut self.net.host);
        for (client, bridge) in self.net.clients.iter_mut().zip(&mut self.clients) {
            bridge.step(&mut client.session);
            assert!(bridge.failure().is_none(), "{:?}", bridge.failure());
        }
    }

    fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds * 100.0) as u64 {
            self.step();
        }
    }

    fn run_until(&mut self, seconds: f64, done: impl Fn(&Self) -> bool) -> bool {
        for _ in 0..(seconds * 100.0) as u64 {
            if done(self) {
                return true;
            }
            self.step();
        }
        done(self)
    }

    fn of(&self, index: usize) -> &Simulation {
        self.clients[index].simulation().expect("it plays")
    }

    fn player(&self, index: usize) -> PlayerId {
        self.net.clients[index].session.player()
    }

    fn act(&mut self, index: usize, action: &Action) -> Result<(), rsz_sim::Refusal> {
        self.clients[index].act(&mut self.net.clients[index].session, action)
    }

    /// Puts the person of a client at the desk of a cab, on their own machine: the host sees them there soon.
    fn put_at_desk(&mut self, index: usize, vehicle: VehicleId, cab: u8) {
        let me = walker_of(self.player(index));
        // the way there is long: the host puts them there, and tells them so
        assert!(self.simulation.seat_person(me, vehicle, cab));
        let own = self.clients[index].simulation_mut().expect("it plays");
        assert!(own.seat_person(me, vehicle, cab));
        self.run(1.0);
    }

    fn take(&mut self, index: usize, vehicle: VehicleId, cab: u8) {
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
    fn places(&self, vehicle: VehicleId) -> Vec<DVec3> {
        let place = |simulation: &Simulation| {
            let vehicle = simulation.vehicles().vehicle(vehicle).expect("it is there");
            vehicle.state.frame.position
        };
        let clients = (0..self.clients.len()).map(|index| place(self.of(index)));
        std::iter::once(place(&self.simulation)).chain(clients).collect()
    }
}

fn is_playing(index: usize) -> impl Fn(&Play) -> bool {
    move |play| {
        play.net.clients[index].session.stage() == ClientStage::Playing
            && play.clients[index].simulation().is_some()
    }
}

/// Gives a train some speed on the machine which moves it.
fn push(simulation: &mut Simulation, vehicle: VehicleId, metres_per_second: f64) {
    simulation.push_train(vehicle, metres_per_second);
}

#[test]
fn who_joins_has_the_same_world() {
    let mut play = Play::new(&[]);
    let index = play.join(LineQuality::BAD);
    assert!(play.run_until(20.0, is_playing(index)));
    play.run(3.0);
    let (host, client) = (&play.simulation, play.of(index));
    assert_eq!(host.vehicles().ids(), client.vehicles().ids());
    let engine = vehicle(host, "TEK4-007");
    for (one, other) in play.places(engine).iter().zip(play.places(engine).iter().skip(1)) {
        assert!(one.distance(*other) < 0.05, "{one} and {other}");
    }
    let (here, there) = (host.sky().time(), client.sky().time());
    let seconds = |time: rsz_sim::sim::sky::Time| f64::from(time.minute) * 60.0 + time.second;
    assert!(
        (seconds(here) - seconds(there)).abs() < 0.3,
        "{here:?}, {there:?}"
    );
    assert_eq!(client.folk().players().count(), 2);
}

#[test]
fn a_train_changes_hands_without_a_jump() {
    let mut play = Play::new(&[]);
    let index = play.join(LineQuality::BAD);
    assert!(play.run_until(20.0, is_playing(index)));
    let engine = vehicle(&play.simulation, "TEK4-007");
    push(&mut play.simulation, engine, 10.0);
    play.run(1.0);
    let me = walker_of(play.player(index));
    // the person rides along on both machines
    assert!(play.simulation.seat_person(me, engine, 1));
    let own = play.clients[index].simulation_mut().expect("it plays");
    assert!(own.seat_person(me, engine, 1));
    play.run(1.0);
    assert_eq!(
        play.act(
            index,
            &Action::TakeCab {
                vehicle: engine,
                cab: 1
            }
        ),
        Ok(())
    );
    let mut leap = 0.0_f64;
    let mut before = play.places(engine);
    let mut changes = 0;
    let is_there = |play: &Play| play.net.clients[index].session.is_own(engine);
    let mut was_there = false;
    for second in 0..10 {
        for _ in 0..100 {
            play.step();
            let now = play.places(engine);
            for (one, other) in before.iter().zip(&now) {
                leap = leap.max(one.distance(*other));
            }
            before = now;
            changes += usize::from(is_there(&play) != was_there);
            was_there = is_there(&play);
        }
        if second == 4 {
            assert!(was_there, "the client has the train");
            assert!(speed(play.of(index), engine) > 15.0, "and it still rolls");
            assert_eq!(play.act(index, &Action::LeaveCab(Leaving::ToComputer)), Ok(()));
        }
    }
    assert_eq!((changes, was_there), (2, false));
    // at 10 m/s a frame takes it 0.2 m
    assert!(leap < 0.35, "it jumped by {leap} m");
    assert!(
        play.simulation
            .driver(engine)
            .is_some_and(|driver| !driver.person)
    );
}

#[test]
fn eight_people_and_four_trains_over_a_bad_line() {
    let train = "trainset none te_b_t3_3330 60 0
        node -1 0 OBCY-1 dynamic testowo tek4_mieta tek4 0 nobody 3 0 enddynamic
        node -1 0 OBCY-2 dynamic testowo twe1_rdza twe1 0 nobody 0 20 coal enddynamic
        endtrainset";
    let mut play = Play::new(&[train]);
    for _ in 0..7 {
        play.join(LineQuality::BAD);
    }
    for index in 0..7 {
        assert!(
            play.run_until(40.0, is_playing(index)),
            "player {index} doesn't play"
        );
    }
    let names = ["TEK4-007", "TEK4-012", "OBCY-1"];
    let engines = names.map(|name| vehicle(&play.simulation, name));
    for (index, engine) in engines.into_iter().enumerate() {
        let cab = if index == 1 { 2 } else { 1 };
        play.take(index, engine, cab);
    }
    // the first driver lets others in, a fourth player sits down beside the first driver, and works the horn there
    assert!(play.net.clients[0].session.open_train(true));
    play.run(1.0);
    play.take(3, engines[0], 1);
    let horn = |phase| Action::cab(Command::HornLowActivate, phase);
    let blows = |simulation: &Simulation| {
        let body = simulation.vehicles().fleet().vehicle(engines[0]);
        body.is_some_and(|body| body.state.cab.horns.0 != 0)
    };
    assert_eq!(play.act(3, &horn(Phase::Press)), Ok(()));
    assert!(
        play.run_until(3.0, |play| blows(play.of(0))),
        "the mate can't blow the horn"
    );
    assert_eq!(play.act(3, &horn(Phase::Release)), Ok(()));
    assert!(play.run_until(3.0, |play| !blows(play.of(0))), "nor let it go");

    // the trains are pushed off by their own machines, the others walk
    for (index, metres) in [(0, 6.0), (2, 4.0)] {
        let own = play.clients[index].simulation_mut().expect("it plays");
        push(own, engines[index], metres);
    }
    for index in 4..7 {
        let me = play.player(index);
        let input = WalkInput {
            forward: 1.0,
            ..WalkInput::default()
        };
        play.clients[index]
            .simulation_mut()
            .expect("it plays")
            .walk(me, input);
    }
    play.run(12.0);
    for index in 4..7 {
        let me = play.player(index);
        let stop = WalkInput::default();
        play.clients[index]
            .simulation_mut()
            .expect("it plays")
            .walk(me, stop);
    }
    // all brake, and everybody sees the same in the end
    for index in [0, 2] {
        let own = play.clients[index].simulation_mut().expect("it plays");
        push(own, engines[index], 0.0);
    }
    play.run(6.0);
    for engine in engines {
        let places = play.places(engine);
        let far = places
            .iter()
            .map(|place| place.distance(places[0]))
            .fold(0.0, f64::max);
        assert!(far < 0.5, "{engine:?} is {far} m apart: {places:?}");
    }
    let walkers = (4..7).map(|index| walker_of(play.player(index)));
    for id in walkers {
        let feet = |simulation: &Simulation| simulation.folk().feet(id).expect("they are there");
        let truth = feet(&play.simulation);
        for index in 0..7 {
            let seen = feet(play.of(index));
            assert!(seen.distance(truth) < 0.6, "{id:?}: {seen} and {truth}");
        }
    }
    let crowd = play.simulation.folk().players().count();
    assert_eq!(crowd, 8);
}

#[test]
fn wagons_go_over_to_whoever_couples_on_to_them() {
    let mut play = Play::new(&[]);
    let index = play.join(LineQuality::BAD);
    assert!(play.run_until(20.0, is_playing(index)));
    let engine = vehicle(&play.simulation, "TEK4-007");
    let coach = vehicle(&play.simulation, "TWP2-011");
    play.take(index, engine, 1);
    assert!(play.of(index).vehicles().same_train(engine, coach));
    let own = play.of(index).vehicles();
    let end = End::BOTH
        .into_iter()
        .find(|end| own.joined(engine, *end, Couplings::COUPLER).is_some())
        .expect("the coaches hang on it");
    // the driver goes out between the vehicles; the host puts him there, for the way is long
    let me = walker_of(play.player(index));
    let place = {
        let known = own.vehicle(engine).expect("it is there");
        known.end(end) + known.state.frame.left * 2.2
    };
    play.simulation.place_person(me, Frame::World, place, 0.0);
    play.clients[index]
        .simulation_mut()
        .expect("it plays")
        .place_person(me, Frame::World, place, 0.0);
    play.run(0.5);
    let part = Action::Uncouple { vehicle: engine, end };
    assert_eq!(play.act(index, &part), Ok(()));
    let is_own = |play: &Play, id| play.net.clients[index].session.is_own(id);
    assert!(play.run_until(5.0, |play| !is_own(play, coach) && is_own(play, engine)));
    play.run(1.0);
    assert!(!play.simulation.vehicles().same_train(engine, coach));
    let couple = Action::Couple { vehicle: engine, end };
    assert_eq!(play.act(index, &couple), Ok(()));
    let together = |play: &Play| {
        is_own(play, coach)
            && play.of(index).vehicles().same_train(engine, coach)
            && play.simulation.vehicles().same_train(engine, coach)
    };
    assert!(play.run_until(10.0, together), "the coaches don't come along");
}

#[test]
fn a_lost_player_leaves_a_train_which_stands() {
    let mut play = Play::new(&[]);
    let index = play.join(LineQuality::BAD);
    assert!(play.run_until(20.0, is_playing(index)));
    let engine = vehicle(&play.simulation, "TEK4-007");
    play.take(index, engine, 1);
    push(
        play.clients[index].simulation_mut().expect("it plays"),
        engine,
        8.0,
    );
    play.run(8.0);
    play.net.clients[index].cut = true;
    play.run(40.0);
    let known = play.simulation.vehicles().vehicle(engine).expect("it is there");
    assert!(!known.is_replica(), "the host has it");
    let now = speed(&play.simulation, engine);
    assert!(now.abs() < 1.0, "it is braked: {now} km/h");
}

#[test]
fn frames_go_by_the_clock_of_the_session() {
    let mut play = Play::new(&[]);
    let before = play.simulation.frames();
    play.run(4.0);
    let done = play.simulation.frames() - before;
    assert!((done as f64 * FRAME - 4.0).abs() < 0.1, "{done}");
}
