// SPDX-License-Identifier: MPL-2.0
//! Simulations of several machines in one session, over a bad line.
#![cfg(feature = "net")]

mod common;

use common::{WALK, content, run, speed, vehicle, wish};
use rsz_ai::Told;
use rsz_cab::Lighting;
use rsz_core::glam::DVec3;
use rsz_core::{End, Frame, InstanceId, PlayerId, VehicleId};
use rsz_input::{Command, Phase};
use rsz_net::content::Manifest;
use rsz_net::roles::Role;
use rsz_net::virtual_net::{LineQuality, VirtualNet};
use rsz_net::{ClientConfig, ClientStage, HostConfig, HostSession};
use rsz_physics::types::Side;
use rsz_sim::movement::Movement;
use rsz_sim::net::{ClientBridge, HostBridge, Terms, channels};
use rsz_sim::{Action, Conducting, FRAME, Happening, Leaving, Refusal, Rules, Saved, Simulation, walker_of};
use rsz_vehicle_def::cab::{CabPlace, Control};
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
fn everybody_has_the_same_snow_on_the_tracks() {
    let mut play = Play::new(&[]);
    let deep = Action::Weather(Box::new(rsz_weather::Command::Snow {
        depth: 0.4,
        drift: 0.0,
        fresh: 1.0,
        tracks: 1.0,
    }));
    play.simulation.act(PlayerId(0), &deep).expect("the host may");
    let engine = vehicle(&play.simulation, "TEK4-007");
    push(&mut play.simulation, engine, 15.0);
    play.run(4.0);
    let before = play.simulation.network().swept();
    assert!(
        !before.is_empty(),
        "nobody is held back by it here, and still it is cleared"
    );
    // who joins later has what was cleared before
    let index = play.join(LineQuality::BAD);
    assert!(play.run_until(20.0, is_playing(index)));
    push(&mut play.simulation, engine, 15.0);
    play.run(12.0);
    let of = |simulation: &Simulation| {
        let snow = simulation.sky().world().snow();
        let snow = rsz_track::Snowfall {
            brought: snow.brought,
            depth: snow.depth.into(),
            drift: snow.drift.into(),
        };
        let network = simulation.network();
        let lying = |(id, track): (usize, &rsz_track::Track)| {
            let length = track.path(0).length();
            [0.1, 0.5, 0.9].map(|share| network.snow_at(id.into(), length * share, 1.0, &snow))
        };
        network.tracks().iter().enumerate().map(lying).collect::<Vec<_>>()
    };
    let (host, client) = (of(&play.simulation), of(play.of(index)));
    assert!(play.simulation.network().swept().len() > before.len());
    let differing = |(one, other): (&[f64; 3], &[f64; 3])| {
        one.iter()
            .zip(other)
            .filter(|(one, other)| (*one - *other).abs() > 0.01)
            .count()
    };
    let differ: usize = host.iter().zip(&client).map(differing).sum();
    // the train is shown to a guest a moment later
    assert!(differ <= 2, "{differ} places of {}", host.len() * 3);
    let cleared = |tracks: &[[f64; 3]]| tracks.iter().flatten().filter(|snow| **snow < 0.01).count();
    assert!(cleared(&client) > 3 && cleared(&client) < client.len() * 3 / 2);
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

/// The train takes a while over a slow line, and whoever presses the key again meanwhile is its driver all the same.
#[test]
fn who_asks_for_a_train_twice_drives_it() {
    for pause in 1..12 {
        let mut play = Play::new(&[]);
        let index = play.join(LineQuality::BAD);
        assert!(play.run_until(20.0, is_playing(index)));
        let engine = vehicle(&play.simulation, "TEK4-007");
        play.put_at_desk(index, engine, 1);
        let take = Action::TakeCab {
            vehicle: engine,
            cab: 1,
        };
        assert_eq!(play.act(index, &take), Ok(()));
        // every so many frames until it is there
        let me = play.player(index);
        for frame in 1..400 {
            if play.net.clients[index].session.is_own(engine) {
                break;
            }
            if frame % pause == 0 {
                let _it_may_be_too_soon = play.act(index, &take);
            }
            play.step();
        }
        play.run(2.0);
        let own = play.of(index);
        assert_eq!(own.desks().of_player(me), Some(engine), "every {pause} frames");
        assert!(
            own.driver(engine).is_some_and(|driver| driver.person),
            "every {pause} frames"
        );
        assert_eq!(play.act(index, &Action::LeaveCab(Leaving::ToComputer)), Ok(()));
        play.run(2.0);
        let driver = play.simulation.driver(engine);
        assert!(
            driver.is_some_and(|driver| !driver.person),
            "every {pause} frames"
        );
    }
}

/// Whoever sits beside the driver at night sees the cab as lit as the driver does, and so does everybody else.
#[test]
fn the_lights_of_a_cab_are_the_same_for_all() {
    let mut play = Play::new(&[]);
    let driver = play.join(LineQuality::BAD);
    assert!(play.run_until(20.0, is_playing(driver)));
    let engine = vehicle(&play.simulation, "TEK4-007");
    play.take(driver, engine, 1);
    let switch = |play: &mut Play, who: usize| {
        for light in [Command::InteriorLightToggle, Command::InstrumentLightToggle] {
            for phase in [Phase::Press, Phase::Release] {
                assert_eq!(play.act(who, &Action::cab(light, phase)), Ok(()));
                play.run(0.5);
            }
        }
    };
    let works = play
        .of(driver)
        .desks()
        .get(engine)
        .expect("their desk")
        .cab
        .panel();
    for control in [Control::CabLightSwitch, Control::InstrumentLightSwitch] {
        assert!(works.has(control), "our engine has the switch {control:?}");
    }
    switch(&mut play, driver);
    let lit = play.of(driver).lighting(engine);
    assert!(
        lit.level(CabPlace::Front, true) > 0.9 && lit.instruments,
        "{lit:?}"
    );
    assert_eq!(play.simulation.lighting(engine), lit, "at the host");

    // somebody who comes later, and sits down beside them
    let mate = play.join(LineQuality::GOOD);
    assert!(play.run_until(20.0, is_playing(mate)));
    play.run(3.0);
    assert_eq!(play.of(mate).lighting(engine), lit, "from the platform");
    assert!(play.net.clients[driver].session.open_train(true));
    play.run(0.5);
    play.put_at_desk(mate, engine, 1);
    let take = Action::TakeCab {
        vehicle: engine,
        cab: 1,
    };
    assert_eq!(play.act(mate, &take), Ok(()));
    play.run(2.0);
    let beside = |play: &Play| {
        let desk = play.of(mate).desks().get(engine).expect("they sit beside");
        desk.cab.lighting()
    };
    assert_eq!(beside(&play), lit, "beside the driver");
    let switch_of = |play: &Play, control| {
        let desk = play.of(mate).desks().get(engine).expect("they sit beside");
        let panel = desk.cab.panel();
        panel.gauge(control).expect("the switch").target()
    };
    let turned = switch_of(&play, Control::InstrumentLightSwitch);
    assert!(turned > 0.5, "the switch at the mate's desk stands at {turned}");

    // the mate puts it out for both
    switch(&mut play, mate);
    let out = Lighting::default();
    assert_eq!(play.of(driver).lighting(engine), out);
    assert_eq!((beside(&play), play.simulation.lighting(engine)), (out, out));

    // and with the last one out of the cab it's dark
    switch(&mut play, driver);
    assert_eq!(play.simulation.lighting(engine), lit);
    // the one stays when the other goes, and keeps the light
    assert_eq!(play.act(driver, &Action::LeaveCab(Leaving::Braked)), Ok(()));
    play.run(3.0);
    assert_eq!(beside(&play), lit, "the mate drives now");
    for (whose, simulation) in [("host", &play.simulation), ("driver", play.of(driver))] {
        assert_eq!(simulation.lighting(engine), lit, "at the {whose} of before");
    }
    assert_eq!(play.act(mate, &Action::LeaveCab(Leaving::Braked)), Ok(()));
    play.run(1.0);
    assert_eq!(
        (play.of(mate).lighting(engine), play.simulation.lighting(engine)),
        (out, out)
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

/// Two engines on one track, a few lengths between them.
const TWO_ENGINES: [&str; 2] = [
    "trainset none te_b_t3_3330 40 0
        node -1 0 OBCY-1 dynamic testowo tek4_mieta tek4 0 nobody 3 0 enddynamic
        endtrainset",
    "trainset none te_b_t3_3330 80 0
        node -1 0 OBCY-2 dynamic testowo tek4_mieta tek4 0 nobody 3 0 enddynamic
        endtrainset",
];

/// The way from one vehicle to the other, along the axis of the first: 1 or -1.
fn way(simulation: &Simulation, from: VehicleId, to: VehicleId) -> f64 {
    let place = |id| {
        let vehicle = simulation.vehicles().vehicle(id).expect("it is there");
        (vehicle.state.frame.position, vehicle.state.frame.front)
    };
    let ((here, front), (there, _)) = (place(from), place(to));
    (there - here).dot(front).signum()
}

fn mass(simulation: &Simulation, id: VehicleId) -> f64 {
    let body = simulation.vehicles().fleet().vehicle(id).expect("it is there");
    body.state.body.mass.total
}

#[test]
fn two_trains_of_two_machines_hit_each_other_once_and_alike() {
    let mut play = Play::new(&TWO_ENGINES);
    for _ in 0..2 {
        play.join(LineQuality::BAD);
    }
    for index in 0..2 {
        assert!(play.run_until(40.0, is_playing(index)));
    }
    let engines = ["OBCY-1", "OBCY-2"].map(|name| vehicle(&play.simulation, name));
    for (index, engine) in engines.into_iter().enumerate() {
        play.take(index, engine, 1);
    }
    let ways = [(0, 1), (1, 0)].map(|(one, other)| way(&play.simulation, engines[one], engines[other]));
    let own_speed = |play: &Play, index: usize| {
        let body = play.of(index).vehicles().fleet().vehicle(engines[index]);
        body.expect("it is there").state.body.velocity * ways[index]
    };
    let speeds = [9.0, 6.0];
    for index in 0..2 {
        let own = play.clients[index].simulation_mut().expect("it plays");
        push(own, engines[index], speeds[index] * ways[index]);
    }
    let masses = engines.map(|engine| mass(&play.simulation, engine));
    // the momentum of both along the way of the first
    let momentum = |play: &Play| masses[0] * own_speed(play, 0) - masses[1] * own_speed(play, 1);
    let speeds_now = |play: &Play| [own_speed(play, 0), own_speed(play, 1)];
    let mut before = (speeds_now(&play), momentum(&play));
    let mut met = false;
    for _ in 0..1500 {
        play.step();
        let now = speeds_now(&play);
        // brakes take 0.05 m/s in a step at most
        met = now.iter().zip(before.0).any(|(now, before)| before - now > 0.3);
        if met {
            break;
        }
        before = (now, momentum(&play));
    }
    assert!(met, "they never met: {:?}", before.0);
    // there and back again takes the word of it 0.4 s on this line
    play.run(0.6);
    let after = speeds_now(&play);
    // each was thrown back or slowed, and what one lost the other one lost as well
    let lost = [before.0[0] - after[0], before.0[1] - after[1]];
    println!("{:?} m/s before, {after:?} after", before.0);
    assert!(lost[0] > 1.0 && lost[1] > 1.0, "they lost {lost:?} m/s");
    let exchanged = masses[0] * lost[0];
    let left = (momentum(&play) - before.1).abs();
    // both engines brake by about 1 m/s2 all the while, before they turn round and after it
    let brakes = 0.6 * (masses[0] + masses[1]);
    assert!(
        left < brakes,
        "{left:.0} N s came of nothing, {exchanged:.0} went over"
    );
    assert!(after[0] + after[1] < 0.2, "they still go into each other");
    // no faster apart than they came together
    assert!(
        lost[0] + lost[1] < 2.1 * (before.0[0] + before.0[1]),
        "they lost {lost:?} m/s"
    );
    // and everybody sees them apart
    play.run(3.0);
    for index in 0..3 {
        let simulation = if index < 2 {
            play.of(index)
        } else {
            &play.simulation
        };
        let places = engines.map(|id| {
            simulation
                .vehicles()
                .vehicle(id)
                .expect("it")
                .state
                .frame
                .position
        });
        let length = simulation
            .vehicles()
            .vehicle(engines[0])
            .expect("it")
            .stock
            .definition
            .length();
        let gap = places[0].distance(places[1]) - length;
        assert!(gap > -0.3, "on machine {index} they are {gap} m into each other");
    }
}

#[test]
fn who_is_hurt_comes_to_where_they_came_in() {
    let mut play = Play::new(&[]);
    let index = play.join(LineQuality::BAD);
    assert!(play.run_until(20.0, is_playing(index)));
    let me = walker_of(play.player(index));
    let own = play.clients[index].simulation_mut().expect("it plays");
    own.walk(
        PlayerId(me.0 as u16),
        WalkInput {
            forward: 1.0,
            ..WalkInput::default()
        },
    );
    play.run(6.0);
    let feet = |simulation: &Simulation| simulation.folk().feet(me).expect("they are there");
    let there = feet(play.of(index));
    assert!(there.distance(START.0) > 4.0, "they walked away: {there}");
    let own = play.clients[index].simulation_mut().expect("it plays");
    own.walk(PlayerId(me.0 as u16), WalkInput::default());
    let session = &mut play.net.clients[index].session;
    play.clients[index].hurt(session);
    // a second word at once doesn't count
    play.clients[index].hurt(&mut play.net.clients[index].session);
    play.run(2.0);
    assert!(play.clients[index].take_placed().is_some(), "they are told");
    for simulation in [&play.simulation, play.of(index)] {
        let feet = feet(simulation);
        assert!(feet.distance(START.0) < 3.0, "{feet} is far from {}", START.0);
    }
}

#[test]
fn a_session_is_saved_with_the_trains_of_all_and_goes_on_alone() {
    let mut play = Play::new(&[]);
    let index = play.join(LineQuality::BAD);
    assert!(play.run_until(20.0, is_playing(index)));
    let engine = vehicle(&play.simulation, "TEK4-007");
    play.take(index, engine, 1);
    push(
        play.clients[index].simulation_mut().expect("it plays"),
        engine,
        6.0,
    );
    // a checkpoint comes every five seconds
    play.run(12.0);
    let place = play.places(engine)[1];
    let elsewhere = HostBridge::elsewhere(&play.net.host);
    let saved = play.simulation.save().expect("it can be saved");
    let bytes = saved.to_bytes().expect("as bytes");
    let saved = rsz_sim::Saved::from_bytes(&bytes).expect("and back");
    let mut alone = Simulation::restore(&content(WALK), &saved).expect("it goes on");
    rsz_sim::net::settle(&mut alone, PlayerId(0), &elsewhere, Leaving::ToComputer);
    assert_eq!(alone.folk().players().count(), 1);
    let here = alone.vehicles().vehicle(engine).expect("it is there");
    assert!(!here.is_replica());
    let away = here.state.frame.position.distance(place);
    assert!(away < 6.0, "it goes on {away} m from where it was");
    assert!(alone.driver(engine).is_some_and(|driver| !driver.person));
    let there = speed(play.of(index), engine);
    assert!(
        (speed(&alone, engine) - there).abs() < 5.0,
        "it went {there} km/h"
    );
    // nobody waits for a machine which moves them
    assert!(alone.vehicles().vehicles().all(|vehicle| !vehicle.is_replica()));
    run(&mut alone, 2.0);
}

#[test]
fn the_host_takes_a_train_which_is_offered_and_sits_beside_another_driver() {
    let mut play = Play::new(&[]);
    let index = play.join(LineQuality::BAD);
    assert!(play.run_until(20.0, is_playing(index)));
    let engine = vehicle(&play.simulation, "TEK4-007");
    play.take(index, engine, 1);
    let host = walker_of(PlayerId(0));
    assert!(play.simulation.seat_person(host, engine, 1));
    play.run(0.5);
    let sit = Action::TakeCab {
        vehicle: engine,
        cab: 1,
    };
    // beside the driver, who lets others in: the horn goes by the machine of the driver
    assert!(play.net.clients[index].session.open_train(true));
    play.run(1.0);
    assert_eq!(
        play.host.act(&mut play.simulation, &mut play.net.host, &sit),
        Ok(())
    );
    let at_desk = |play: &Play| play.simulation.desks().of_player(PlayerId(0)) == Some(engine);
    assert!(play.run_until(3.0, at_desk), "the host has no place");
    let horn = |phase| Action::cab(Command::HornLowActivate, phase);
    let blows = |simulation: &Simulation| {
        let body = simulation.vehicles().fleet().vehicle(engine);
        body.is_some_and(|body| body.state.cab.horns.0 != 0)
    };
    for (phase, on) in [(Phase::Press, true), (Phase::Release, false)] {
        assert_eq!(
            play.host
                .act(&mut play.simulation, &mut play.net.host, &horn(phase)),
            Ok(())
        );
        assert!(
            play.run_until(3.0, |play| blows(play.of(index)) == on),
            "{phase:?}"
        );
    }
    let leave = Action::LeaveCab(Leaving::Braked);
    assert_eq!(
        play.host.act(&mut play.simulation, &mut play.net.host, &leave),
        Ok(())
    );
    play.run(1.0);
    assert!(!at_desk(&play) && play.net.clients[index].session.is_own(engine));

    // now all of it
    assert!(play.net.clients[index].session.offer_train(Some(PlayerId(0))));
    play.run(1.0);
    assert_eq!(
        play.host.act(&mut play.simulation, &mut play.net.host, &sit),
        Ok(())
    );
    let has = |play: &Play| {
        let here = play.simulation.vehicles().vehicle(engine);
        at_desk(play) && here.is_some_and(|vehicle| !vehicle.is_replica())
    };
    assert!(play.run_until(5.0, has), "the host hasn't got the train");
    assert!(!play.net.clients[index].session.is_own(engine));
}

#[test]
fn everybody_sees_the_timetable_of_a_train_whoever_drives_it() {
    let mut play = Play::new(&[]);
    let (index, other) = (play.join(LineQuality::BAD), play.join(LineQuality::BAD));
    assert!(play.run_until(20.0, |play| is_playing(index)(play) && is_playing(other)(play)));
    let engine = vehicle(&play.simulation, "TEK4-007");
    // the train, the next stop and how many there are
    let seen = |simulation: &Simulation| {
        let run = &simulation.driver(engine)?.service.run;
        Some((run.name().to_owned(), run.index, run.count()))
    };
    let everywhere = |play: &Play| [seen(&play.simulation), seen(play.of(index)), seen(play.of(other))];
    let by_host = |play: &mut Play, action: Action| {
        assert_eq!(
            play.host.act(&mut play.simulation, &mut play.net.host, &action),
            Ok(())
        );
        play.run(2.0);
    };
    let sit = Action::TakeCab {
        vehicle: engine,
        cab: 1,
    };
    let get_up = Action::LeaveCab(Leaving::Braked);
    assert!(play.simulation.seat_person(walker_of(PlayerId(0)), engine, 1));
    by_host(&mut play, sit.clone());
    let begun = seen(&play.simulation).expect("the host drives");
    assert!(begun.2 > begun.1, "{begun:?}");
    assert_eq!(everywhere(&play), [(); 3].map(|()| Some(begun.clone())));

    // the train is at its next stop
    play.simulation.next_stop(engine);
    play.run(2.0);
    let on = Some((begun.0.clone(), begun.1 + 1, begun.2));
    assert_eq!(everywhere(&play), [(); 3].map(|()| on.clone()));

    // nobody drives, and then a guest
    by_host(&mut play, get_up.clone());
    assert_eq!(everywhere(&play), [None, None, None]);
    play.take(index, engine, 1);
    play.run(2.0);
    assert!(play.net.clients[index].session.is_own(engine));
    assert_eq!(everywhere(&play), [(); 3].map(|()| on.clone()));

    // who gets up, and the host has the train again
    assert_eq!(play.act(index, &get_up), Ok(()));
    play.run(3.0);
    assert_eq!(everywhere(&play), [None, None, None]);
    by_host(&mut play, sit);
    assert_eq!(everywhere(&play), [(); 3].map(|()| on.clone()));
}

#[test]
fn a_guest_serves_a_train_another_guest_drives_as_its_conductor() {
    let mut play = Play::new(&[]);
    let (driver, guard) = (play.join(LineQuality::BAD), play.join(LineQuality::BAD));
    assert!(play.run_until(20.0, |play| is_playing(driver)(play) && is_playing(guard)(play)));
    let engine = vehicle(&play.simulation, "TEK4-007");
    let coaches = ["TWP2-011", "TWP2-012"].map(|name| vehicle(&play.simulation, name));
    play.take(driver, engine, 1);
    let me = play.player(guard);
    // the guard stands in the second coach, on both machines
    let place = |simulation: &mut Simulation| {
        simulation.place_person(
            walker_of(me),
            Frame::Vehicle(coaches[1]),
            DVec3::new(0.0, 1.3, 0.0),
            0.0,
        );
    };
    place(&mut play.simulation);
    place(play.clients[guard].simulation_mut().expect("it plays"));
    play.run(1.0);

    let conduct = |play: &mut Play, index: usize, what| {
        play.clients[index].take_happenings();
        let action = Action::Conduct {
            vehicle: engine,
            what,
        };
        let at_once = play.act(index, &action);
        play.run(1.5);
        let refused = play.clients[index]
            .take_happenings()
            .into_iter()
            .find_map(|own| match own {
                Happening::Refused { why, .. } => Some(why),
                _ => None,
            });
        at_once.err().or(refused)
    };
    // a passenger has no say over the doors
    play.net.host.set_role(me, Role::Passenger);
    play.run(1.0);
    assert_eq!(
        conduct(&mut play, guard, Conducting::Serve(true)),
        Some(Refusal::NotAllowed)
    );
    play.net.host.set_role(me, Role::Conductor);
    play.run(1.0);
    assert_eq!(
        conduct(&mut play, guard, Conducting::Signal),
        Some(Refusal::NotConductor)
    );
    assert_eq!(conduct(&mut play, guard, Conducting::Serve(true)), None);
    let serves = |play: &Play| {
        [&play.simulation, play.of(driver), play.of(guard)]
            .map(|simulation| simulation.conductor_of(engine).map(|own| own.player))
    };
    assert_eq!(serves(&play), [Some(me); 3]);

    let open = |play: &Play, side: Side| {
        let sides = [&play.simulation, play.of(driver), play.of(guard)]
            .map(|simulation| coaches.map(|id| simulation.vehicles().doors(id, side).openness > 0.9));
        sides.as_flattened().to_vec()
    };
    assert_eq!(conduct(&mut play, guard, Conducting::OpenDoors(Side::Left)), None);
    play.run(4.0);
    assert_eq!(open(&play, Side::Left), [true; 6]);
    assert_eq!(open(&play, Side::Right), [false; 6]);
    assert_eq!(conduct(&mut play, guard, Conducting::CloseDoors), None);
    // the signal in the doors comes first
    let warns = |play: &Play| {
        let body = play
            .of(driver)
            .vehicles()
            .fleet()
            .vehicle(coaches[0])
            .expect("there");
        body.state.cab.departure_signal
    };
    assert!(warns(&play) && open(&play, Side::Left)[0]);
    play.run(7.0);
    assert!(!warns(&play));
    assert_eq!(open(&play, Side::Left), [false; 6]);

    // it is 10:05 and the train leaves at 10:15; the host sets the clock on
    assert_eq!(
        conduct(&mut play, guard, Conducting::Signal),
        Some(Refusal::TooEarly)
    );
    let clock = rsz_weather::Command::Clock {
        date: play.simulation.sky().world().clock().date(),
        seconds: 10.0 * 3600.0 + 16.0 * 60.0,
    };
    let clock = Action::Weather(Box::new(clock));
    assert_eq!(
        play.host.act(&mut play.simulation, &mut play.net.host, &clock),
        Ok(())
    );
    play.run(1.0);

    // the driver and the host hear the signal, and so does who gave it
    play.host.take_happenings();
    play.clients[driver].take_happenings();
    let given = Action::Conduct {
        vehicle: engine,
        what: Conducting::Signal,
    };
    play.clients[guard].take_happenings();
    assert_eq!(play.act(guard, &given), Ok(()));
    play.run(1.5);
    let heard = |happenings: Vec<Happening>| {
        let is_it = |own: &&Happening| {
            matches!(own, Happening::Driver(telling)
                if matches!(telling.what, Told::DepartureCall { person: Some(person), .. } if person == me))
        };
        happenings.iter().filter(is_it).count()
    };
    assert_eq!(heard(play.host.take_happenings()), 1);
    assert_eq!(heard(play.clients[driver].take_happenings()), 1);
    assert_eq!(heard(play.clients[guard].take_happenings()), 1);

    // who is gone serves no more
    play.net.host.set_role(play.player(driver), Role::Moderator);
    play.run(1.0);
    assert_eq!(
        conduct(&mut play, driver, Conducting::Serve(true)),
        Some(Refusal::DrivesIt)
    );
    let away = DVec3::new(-4.1, 1.2, 1500.0);
    play.simulation
        .place_person(walker_of(me), Frame::World, away, 0.0);
    let own = play.clients[guard].simulation_mut().expect("it plays");
    own.place_person(walker_of(me), Frame::World, away, 0.0);
    play.run(3.0);
    assert_eq!(serves(&play), [None; 3]);
}

#[test]
fn a_driver_who_was_lost_has_the_desk_again() {
    let mut play = Play::new(&[]);
    let index = play.join(LineQuality::BAD);
    assert!(play.run_until(20.0, is_playing(index)));
    let engine = vehicle(&play.simulation, "TEK4-007");
    play.take(index, engine, 1);
    play.net.clients[index].cut = true;
    play.run(20.0);
    assert!(
        !play
            .simulation
            .vehicles()
            .vehicle(engine)
            .expect("it")
            .is_replica()
    );
    play.net.clients[index].cut = false;
    let has = |play: &Play| {
        play.net.clients[index].session.is_own(engine)
            && play.of(index).desks().of_player(play.player(index)) == Some(engine)
    };
    assert!(play.run_until(30.0, has), "the desk isn't theirs");
}

#[test]
fn who_gets_up_from_the_seat_of_a_driver_is_believed() {
    let mut play = Play::new(&[]);
    let index = play.join(LineQuality::BAD);
    assert!(play.run_until(20.0, is_playing(index)));
    let engine = vehicle(&play.simulation, "TEK4-007");
    play.take(index, engine, 1);
    play.clients[index].take_placed();
    let me = play.player(index);
    let own = play.clients[index].simulation_mut().expect("it plays");
    own.walk(
        me,
        WalkInput {
            action: Some(rsz_walk::WalkAction::Stand),
            ..WalkInput::default()
        },
    );
    play.run(3.0);
    let stands = |simulation: &Simulation| {
        let walker = simulation.folk().walker(walker_of(me)).expect("they are there");
        (walker.frame, walker.position, walker.state().posture)
    };
    let (here, there) = (stands(play.of(index)), stands(&play.simulation));
    println!("{here:?} and {there:?}");
    assert_eq!(play.clients[index].take_placed(), None, "the host put them back");
    assert_eq!(here.2, rsz_walk::Posture::Ground);
    assert!(here.1.distance(there.1) < 0.05);
}

#[test]
fn a_radio_stop_of_the_host_is_heard_on_every_channel() {
    let mut play = Play::new(&[]);
    let index = play.join(LineQuality::GOOD);
    assert!(play.run_until(20.0, is_playing(index)));
    let engine = vehicle(&play.simulation, "TEK4-007");
    play.take(index, engine, 1);
    for channel in [1, 7, 10] {
        play.net.clients[index]
            .session
            .set_radio(rsz_net::radio::RadioSet {
                on: true,
                kind: rsz_net::radio::RadioKind::Cab,
                channel,
            });
        play.run(1.0);
        play.clients[index].take_happenings();
        let place = play.places(engine)[0];
        let stop = Action::RadioStop(place);
        assert_eq!(
            play.host.act(&mut play.simulation, &mut play.net.host, &stop),
            Ok(())
        );
        let mut heard = 0;
        for _ in 0..100 {
            play.net.step(0.01);
            play.host.step(&mut play.simulation, &mut play.net.host);
            // what comes over the line, before the simulation takes it
            let session = &mut play.net.clients[index].session;
            while let Some(event) = session.next_event() {
                heard += usize::from(matches!(event, rsz_net::ClientEvent::RadioSignal { .. }));
            }
        }
        assert_eq!(heard, 1, "on channel {channel}");
    }
}

/// A game which walks its player itself shows them to the simulation. Somebody who gets up goes through their desk for a moment, and the
/// host has to be told that this is no walking.
#[test]
fn a_person_walked_by_the_game_is_told_of_as_they_are() {
    let mut play = Play::new(&[]);
    let index = play.join(LineQuality::GOOD);
    assert!(play.run_until(20.0, is_playing(index)));
    // their feet have come down to the platform
    play.run(2.0);
    play.clients[index].take_placed();
    let me = play.player(index);
    let state = rsz_walk::WalkState {
        posture: rsz_walk::Posture::Moving,
        ..play
            .of(index)
            .folk()
            .state(walker_of(me))
            .expect("they are there")
    };
    let own = play.clients[index].simulation_mut().expect("it plays");
    own.show_person(me, &state);
    assert_eq!(own.folk().state(walker_of(me)), Some(state));
    assert_ne!(
        own.folk().walker(walker_of(me)).expect("there").state().posture,
        state.posture
    );
    // who stands still is told of again after two seconds
    play.run(2.5);
    assert_eq!(play.clients[index].take_placed(), None, "the host put them back");
    let told = play
        .net
        .host
        .board()
        .walker(walker_of(me))
        .expect("the host was told");
    assert_eq!(told.posture & 7, 2);
}

#[test]
fn a_map_works_a_switch_for_all_and_only_for_who_may() {
    let mut play = Play::new(&[]);
    let index = play.join(LineQuality::GOOD);
    assert!(play.run_until(20.0, is_playing(index)));
    let network = play.simulation.network();
    let number = network
        .tracks()
        .iter()
        .position(|track| track.kind == rsz_scenery::TrackKind::Switch);
    let track = rsz_core::TrackId(number.expect("a switch") as u32);
    let set = |simulation: &Simulation| simulation.network().state(track).set & 1;
    let before = set(&play.simulation);
    let turn = Action::Switch {
        track,
        path: 1 - before,
    };
    let order = |play: &mut Play| {
        let session = &mut play.net.clients[index].session;
        play.clients[index].order(session, &turn)
    };
    let player = play.player(index);
    play.net.host.set_role(player, Role::Driver);
    play.run(1.0);
    // a driver has no say over the switches of the scenery, wherever they stand
    assert_eq!(order(&mut play), Err(rsz_sim::Refusal::NotAllowed));
    play.run(1.0);
    assert_eq!((set(&play.simulation), set(play.of(index))), (before, before));
    play.net.host.set_role(player, Role::Dispatcher);
    play.run(1.0);
    assert_eq!(order(&mut play), Ok(()));
    let is_turned = |play: &Play| set(&play.simulation) == 1 - before && set(play.of(index)) == 1 - before;
    assert!(
        play.run_until(5.0, is_turned),
        "the switch isn't the same for all"
    );
}

/// An engine before the level crossing, and a car on the rails there.
const AT_THE_CROSSING: [&str; 2] = [
    "trainset none te_t1_1500 15 0
        node -1 0 OBCY-1 dynamic testowo tek4_mieta tek4 0 nobody 3 0 enddynamic
        endtrainset",
    "trainset none te_droga_przejazd_09 2.1 0
        node -1 0 AUTO dynamic testowo none auto 0 nobody 0 0 enddynamic
        endtrainset",
];

#[test]
fn a_car_of_the_host_hit_by_a_train_of_a_player_lies_alike_for_all() {
    let mut play = Play::new(&AT_THE_CROSSING);
    for _ in 0..2 {
        play.join(LineQuality::BAD);
    }
    for index in 0..2 {
        assert!(play.run_until(40.0, is_playing(index)));
    }
    let [engine, car] = ["OBCY-1", "AUTO"].map(|name| vehicle(&play.simulation, name));
    play.take(0, engine, 1);
    let to_car = (play.places(car)[0] - play.places(engine)[0]).normalize();
    let front = |play: &Play| {
        let vehicle = play.of(0).vehicles().vehicle(engine).expect("it");
        vehicle.state.frame.level_front().dot(to_car).signum()
    };
    let way = front(&play);
    let own = play.clients[0].simulation_mut().expect("it plays");
    push(own, engine, 15.0 * way);
    let speed = |play: &Play| speed(play.of(0), engine) / 3.6 * way;
    let is_wreck = |simulation: &Simulation| {
        let body = simulation.vehicles().fleet().vehicle(car);
        body.is_some_and(|body| body.state.off_track.active)
    };
    // the most it lost in a step is the hit; its brakes take 0.05 m/s at most
    let (mut hits, mut before) = (Vec::new(), speed(&play));
    for _ in 0..1200 {
        play.step();
        let now = speed(&play);
        if before - now > 0.06 {
            hits.push(before - now);
        }
        before = now;
    }
    assert!(
        is_wreck(&play.simulation),
        "it was hit: {hits:?}, {before} m/s now"
    );
    // once by the car, however long the word of the wreck was under way
    let lost: f64 = hits.iter().sum();
    assert!((0.06..0.6).contains(&lost), "{hits:?}");
    play.run(10.0);
    let seen: Vec<_> = [&play.simulation, play.of(0), play.of(1)]
        .into_iter()
        .map(|simulation| {
            assert!(is_wreck(simulation));
            let vehicle = simulation.vehicles().vehicle(car).expect("it");
            vehicle.state.frame.pose()
        })
        .collect();
    let up = seen[0].rotation * DVec3::Y;
    assert!(up.y.abs() < 0.35, "on its side: {up}");
    for other in &seen[1..] {
        let apart = seen[0].position.distance(other.position);
        assert!(apart < 0.03, "{apart} m apart");
        assert!(seen[0].rotation.angle_between(other.rotation) < 0.03);
    }
}

#[test]
fn only_a_moderator_tends_a_train_whoever_moves_it() {
    let mut play = Play::new(&[]);
    let (driver, other) = (play.join(LineQuality::GOOD), play.join(LineQuality::GOOD));
    for index in [driver, other] {
        assert!(play.run_until(20.0, is_playing(index)));
    }
    let engine = vehicle(&play.simulation, "TEK4-007");
    let chain = |simulation: &Simulation| {
        let body = simulation.vehicles().fleet().vehicle(engine);
        body.is_some_and(|body| body.state.air.brakes.alarm_chain)
    };
    let break_pipe = Action::Tend {
        vehicle: engine,
        what: rsz_sim::Tending::BreakPipe,
    };
    play.take(driver, engine, 1);
    // everybody may look, also at what isn't told of a train to all
    play.clients[other]
        .simulation_mut()
        .expect("it plays")
        .look_at(Some(engine));
    play.simulation.look_at(Some(engine));
    play.run(3.0);
    let here = play.clients[driver]
        .simulation_mut()
        .and_then(|own| own.inspect(engine))
        .expect("it moves here");
    let there = play.clients[other]
        .simulation_mut()
        .and_then(|own| own.inspect(engine));
    let of_host = play.simulation.inspect(engine);
    for seen in [there, of_host] {
        let seen = seen.expect("it was told");
        // told half a second ago at most
        assert!((seen.air.auxiliary - here.air.auxiliary).abs() < 0.05);
        assert!(here.air.auxiliary > 1.0);
        assert_eq!(seen.motion.mass, here.motion.mass);
    }

    // a driver may not, and the host doesn't take the word of their machine for it
    let player = play.player(other);
    play.net.host.set_role(player, Role::Driver);
    play.run(1.0);
    assert_eq!(play.act(other, &break_pipe), Err(rsz_sim::Refusal::NotAllowed));
    let lie = rsz_sim::net::parcel::write(&rsz_sim::net::parcel::ToHost::Act(break_pipe.clone()));
    let asking = rsz_sim::net::parcel::ASKING;
    play.net.clients[other].session.tell(asking, lie);
    play.run(2.0);
    assert!(!chain(play.of(driver)) && !chain(&play.simulation));

    // a moderator may, and it is done where the train moves and seen by all
    play.net.host.set_role(player, Role::Moderator);
    play.run(1.0);
    assert_eq!(play.act(other, &break_pipe), Ok(()));
    let is_broken = |play: &Play| chain(play.of(driver)) && chain(play.of(other)) && chain(&play.simulation);
    assert!(play.run_until(5.0, is_broken), "it isn't the same for all");
    assert_eq!(play.act(other, &Action::Repair(engine)), Ok(()));
    let is_mended =
        |play: &Play| !chain(play.of(driver)) && !chain(play.of(other)) && !chain(&play.simulation);
    assert!(play.run_until(5.0, is_mended));
}

#[test]
fn all_follow_the_rules_of_the_host() {
    let mut play = Play::new(&[]);
    let index = play.join(LineQuality::BAD);
    assert!(play.run_until(20.0, is_playing(index)));
    assert!(play.of(index).rules().physics.crash_damage);
    let easy = Rules::of(rsz_sim::Difficulty::Easy);
    play.host
        .set_rules(&mut play.simulation, &mut play.net.host, easy);
    let same = |index: usize| {
        move |play: &Play| {
            let rules = play.of(index).rules();
            !rules.physics.crash_damage
                && *rules
                    == Rules {
                        threads: rules.threads,
                        ..play.simulation.rules().clone()
                    }
        }
    };
    assert!(play.run_until(5.0, same(index)));
    assert!(!play.of(index).vehicles().settings().live_wires);
    // and so does who comes later
    let later = play.join(LineQuality::GOOD);
    assert!(play.run_until(20.0, is_playing(later)));
    assert!(same(later)(&play));
    assert!(!play.of(later).vehicles().settings().live_wires);
}

/// The crane of Testowo, as a machine has it.
fn crane(simulation: &Simulation) -> Movement {
    let models = &simulation.content().places.models;
    let is_it = |name: &rsz_scenery::Name| name.eq_ignore_ascii_case("te_zuraw");
    let number = models
        .iter()
        .position(|model| model.name.as_ref().is_some_and(is_it));
    let model = InstanceId::from(number.expect("the crane stands there"));
    let state = simulation.objects().get(model);
    state.map(|state| state.movement.clone()).unwrap_or_default()
}

#[test]
fn clips_and_channels_are_the_same_for_all_and_for_who_comes_later() {
    let mut play = Play::new(&[]);
    let first = play.join(LineQuality::BAD);
    assert!(play.run_until(20.0, is_playing(first)));
    let event = |name: &str| {
        let event = play.simulation.content().program.event(name);
        Action::Event(event.expect("an event of the crane"))
    };
    let (lift, turn) = (event("te_zuraw_podnies"), event("te_zuraw_obrot7"));
    // who only rides may not set it to work
    let player = play.player(first);
    play.net.host.set_role(player, Role::Passenger);
    play.run(1.0);
    assert!(play.act(first, &lift).is_err());
    play.run(1.0);
    assert!(crane(&play.simulation).is_empty());
    play.simulation.act(PlayerId(0), &lift).expect("the host may");
    play.simulation.act(PlayerId(0), &turn).expect("the host may");
    play.run(3.0);
    let here = crane(&play.simulation);
    assert_eq!((here.clips.len(), here.channels.len()), (1, 1));
    assert_eq!(crane(play.of(first)), here, "with the times of the host");
    let second = play.join(LineQuality::GOOD);
    assert!(play.run_until(20.0, is_playing(second)));
    assert_eq!(crane(play.of(second)), here);
    let apart = (play.of(second).time() - play.simulation.time()).abs();
    assert!(apart < 0.5, "the clocks are {apart} s apart");
    // and a drive which is saved has it too
    let saved = play.simulation.save().expect("it can be saved");
    let saved = Saved::from_bytes(&saved.to_bytes().expect("bytes")).expect("read again");
    let again = Simulation::restore(&content(WALK), &saved).expect("it goes on");
    assert_eq!(crane(&again), here);
    assert_eq!(again.time(), play.simulation.time());
}

#[test]
fn who_begins_in_a_cab_stays_on_the_seat_whatever_they_said_before() {
    for line in [LineQuality::GOOD, LineQuality::BAD] {
        let mut play = Play::new(&[]);
        let index = play.join(line);
        assert!(play.run_until(20.0, is_playing(index)));
        play.run(1.0);
        // somebody who walks tells of it all the time, also while the word that they sit is on its way to them
        let me = play.player(index);
        let own = play.clients[index].simulation_mut().expect("it plays");
        own.walk(
            me,
            WalkInput {
                forward: 0.3,
                ..WalkInput::default()
            },
        );
        play.run(0.5);
        let engine = vehicle(&play.simulation, "TEK4-007");
        play.clients[index].begin_in(&mut play.net.clients[index].session, "TEK4-007");
        assert!(play.run_until(5.0, |play| play.clients[index].began() == Some(true)));
        let own = play.clients[index].simulation_mut().expect("it plays");
        own.walk(me, WalkInput::default());
        let id = walker_of(me);
        let sits = |simulation: &Simulation| {
            let walker = simulation.folk().walker(id).expect("they are there");
            walker.seat().is_some_and(|seat| seat.vehicle == engine)
        };
        for _ in 0..500 {
            play.step();
            assert!(sits(&play.simulation), "the host has them elsewhere");
            assert!(sits(play.of(index)), "they were put somewhere else");
        }
        assert_eq!(play.clients[index].take_placed(), None);
    }
}

#[test]
fn who_is_put_back_onto_a_seat_sits_there() {
    let mut play = Play::new(&[]);
    let engine = vehicle(&play.simulation, "TEK4-007");
    let index = play.join(LineQuality::GOOD);
    assert!(play.run_until(20.0, is_playing(index)));
    play.clients[index].begin_in(&mut play.net.clients[index].session, "TEK4-007");
    assert!(play.run_until(5.0, |play| play.clients[index].began() == Some(true)));
    play.run(1.0);
    // their own machine has them far away all at once, which nobody believes
    let id = walker_of(play.player(index));
    let own = play.clients[index].simulation_mut().expect("it plays");
    own.place_person(id, Frame::World, DVec3::new(300.0, 2.0, 300.0), 0.0);
    assert!(play.run_until(5.0, |play| {
        let walker = play.of(index).folk().walker(id).expect("they are there");
        walker.seat().is_some_and(|seat| seat.vehicle == engine)
    }));
    play.clients[index].take_placed();
    play.run(3.0);
    assert_eq!(play.clients[index].take_placed(), None, "again and again");
}
