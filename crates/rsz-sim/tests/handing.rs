// SPDX-License-Identifier: MPL-2.0
//! Trains which go from one machine of a session to another: with their own state, and with nothing said of any other train.
#![cfg(feature = "net")]

mod common;
#[path = "common/play.rs"]
mod play;

use common::{speed, vehicle};
use play::{Play, is_playing, push};
use rsz_core::glam::DVec3;
use rsz_core::{ByEnd, End, Frame, PlayerId, VehicleId};
use rsz_net::HOST;
use rsz_net::message::{CouplingChange, LeaveMode, WorldChange};
use rsz_net::virtual_net::LineQuality;
use rsz_physics::couplers::state::Coupled;
use rsz_sim::net::parcel::{ASKING, Parcel, ToHost, write};
use rsz_sim::{Action, Leaving, Simulation, walker_of};
use rsz_vehicle_def::fiz::Couplings;

/// A train with its drivers as a machine has it.
fn pack(simulation: &Simulation, id: VehicleId, at: f64) -> Parcel {
    let train = simulation.vehicles().hand_over(id, simulation.network());
    let train = train.expect("it stands on the tracks");
    let ids = train.vehicles.iter().map(|(id, ..)| *id);
    let drivers = ids.filter_map(|id| Some((id, simulation.driver(id)?.clone())));
    Parcel {
        at,
        drivers: drivers.collect(),
        duties: Vec::new(),
        train,
    }
}

fn is_replica(simulation: &Simulation, id: VehicleId) -> bool {
    let known = simulation.vehicles().vehicle(id);
    known.expect("it is there").is_replica()
}

fn joined(simulation: &Simulation, id: VehicleId) -> ByEnd<Option<VehicleId>> {
    let vehicles = simulation.vehicles();
    let other = |end| Some(vehicles.joined(id, end, Couplings::COUPLER)?.vehicle);
    ByEnd([other(End::Front), other(End::Rear)])
}

/// A guest who drives the freight engine, while the host has the train at the platform.
fn guest_with_a_train() -> (Play, usize, VehicleId, VehicleId) {
    let mut play = Play::new(&[]);
    let index = play.join(LineQuality::GOOD);
    assert!(play.run_until(20.0, is_playing(index)));
    let mine = vehicle(&play.simulation, "TEK4-012");
    let theirs = vehicle(&play.simulation, "TEK4-007");
    play.take(index, mine, 1);
    (play, index, mine, theirs)
}

/// What a guest writes into the parcel besides their own train.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Forged {
    Nothing,
    /// The train of the host, after their own.
    Behind,
    /// ... and before it, so that the place told is that of the train of the host.
    Before,
    /// Their train is coupled to that of the host.
    Coupled,
    /// Their driver works the engine of the host.
    Driver,
}

#[test]
fn a_guest_gives_over_their_own_train_only() {
    let mut ways = Vec::new();
    for forged in [
        Forged::Nothing,
        Forged::Behind,
        Forged::Before,
        Forged::Coupled,
        Forged::Driver,
    ] {
        let (mut play, index, mine, theirs) = guest_with_a_train();
        push(&mut play.simulation, theirs, 10.0);
        push(play.clients[index].simulation_mut().expect("it"), mine, 8.0);
        play.run(1.0);
        let at = play.net.host.world_time();
        let mut parcel = pack(play.of(index), mine, at);
        let members = parcel.train.vehicles.len();
        let mut other = pack(&play.simulation, theirs, at);
        match forged {
            Forged::Nothing => {}
            Forged::Behind => {
                parcel.train.vehicles.append(&mut other.train.vehicles);
                parcel.drivers.append(&mut other.drivers);
            }
            Forged::Before => {
                other.train.vehicles.append(&mut parcel.train.vehicles);
                parcel.train = other.train;
            }
            Forged::Coupled => {
                let (_, state, _) = &mut parcel.train.vehicles[0];
                let free = End::BOTH
                    .into_iter()
                    .find(|end| state.couplers[*end].coupled.is_none());
                let coupler = &mut state.couplers[free.expect("the end of the train")];
                coupler.coupled = Some(Coupled {
                    vehicle: theirs,
                    end: End::Front,
                });
                coupler.couplings = Couplings::COUPLER;
            }
            Forged::Driver => {
                for (_, driver) in &mut parcel.drivers {
                    (driver.controlling, driver.pantographs) = (theirs, theirs);
                }
            }
        }
        let before = (play.places(mine)[1], speed(play.of(index), mine));
        let coupled = joined(&play.simulation, theirs);
        let session = &mut play.net.clients[index].session;
        assert!(session.leave_train(LeaveMode::ToComputer, write(&parcel)));
        play.run(1.0);
        // the train of the host goes on as if nothing had been
        assert_eq!(play.net.host.simulator(theirs), HOST);
        assert!(!is_replica(&play.simulation, theirs), "{forged:?}");
        let start = play.places(theirs)[0];
        play.run(3.0);
        let way = start.distance(play.places(theirs)[0]);
        assert!(way > 15.0, "{forged:?}: it went {way} m");
        ways.push(way);
        assert_eq!(joined(&play.simulation, theirs), coupled, "{forged:?}");
        // and their own is here, with the speed and at the place it had
        assert!(!is_replica(&play.simulation, mine), "{forged:?}");
        assert!((before.1.abs() - 28.8).abs() < 3.0, "{} km/h", before.1);
        let gone = before.0.distance(play.places(mine)[0]);
        assert!((20.0..45.0).contains(&gone), "{forged:?}: {gone} m in 4 s");
        assert_eq!(play.net.host.fleet().members(mine).len(), members, "{forged:?}");
        for id in play.net.host.fleet().members(mine).to_vec() {
            let driver = play.simulation.driver(id);
            assert!(
                driver.is_none_or(|driver| driver.controlling != theirs),
                "{forged:?}"
            );
        }
    }
    let (least, most) = ways.iter().fold((f64::MAX, 0.0_f64), |(least, most), way| {
        (least.min(*way), most.max(*way))
    });
    assert!(most - least < 0.5, "the host's train went {ways:?} m");
}

/// Puts the person of a guest between two vehicles, at the end of one.
fn stand_at(play: &mut Play, index: usize, id: VehicleId, end: End) {
    let me = walker_of(play.player(index));
    let place = {
        let known = play.of(index).vehicles().vehicle(id).expect("it is there");
        known.end(end) + known.state.frame.left * 2.2
    };
    play.simulation.place_person(me, Frame::World, place, 0.0);
    let own = play.clients[index].simulation_mut().expect("it plays");
    own.place_person(me, Frame::World, place, 0.0);
    play.run(0.5);
}

/// The last state the host has of a train is from before a coach was uncoupled, and the line breaks.
#[test]
fn a_coach_uncoupled_before_the_line_broke_stays_with_the_host() {
    let mut play = Play::new(&[]);
    let index = play.join(LineQuality::GOOD);
    assert!(play.run_until(20.0, is_playing(index)));
    let engine = vehicle(&play.simulation, "TEK4-007");
    let coach = vehicle(&play.simulation, "TWP2-011");
    play.take(index, engine, 1);
    let end = End::BOTH
        .into_iter()
        .find(|end| joined(play.of(index), engine)[*end].is_some())
        .expect("the coaches hang on it");
    stand_at(&mut play, index, engine, end);
    let told = |play: &Play| {
        let mut all = play.net.host.checkpoints();
        all.next().map(|(_, vehicles, state)| (state.at, vehicles.len()))
    };
    // right after a checkpoint: the next one is five seconds away
    let known = told(&play);
    assert!(play.run_until(8.0, |play| told(play) != known));
    assert_eq!(told(&play).expect("one came").1, 3);
    let place = play.places(engine)[0];
    let part = Action::Uncouple { vehicle: engine, end };
    assert_eq!(play.act(index, &part), Ok(()));
    let is_back = |play: &Play| !is_replica(&play.simulation, coach);
    assert!(play.run_until(2.0, is_back), "the coach comes to the host");
    push(&mut play.simulation, coach, -3.0);
    play.net.clients[index].cut = true;
    play.run(9.0);
    assert_eq!(told(&play), None, "the old state was used");
    for id in [engine, coach] {
        assert!(!is_replica(&play.simulation, id));
    }
    assert_eq!(joined(&play.simulation, engine)[end], None);
    assert_eq!(play.net.host.fleet().members(engine), [engine]);
    // the engine stands where it stood, and nothing was done to the coach
    assert!(place.distance(play.places(engine)[0]) < 0.5);
    assert!(speed(&play.simulation, coach) < -5.0, "it rolls on");
}

/// Uncouples the coaches of the guest's engine while their game hangs: the host waits for their state, and goes on without it.
fn coaches_given_up_late() -> (Play, usize, VehicleId, [VehicleId; 2], Parcel) {
    let mut play = Play::new(&[]);
    let index = play.join(LineQuality::GOOD);
    assert!(play.run_until(20.0, is_playing(index)));
    let engine = vehicle(&play.simulation, "TEK4-007");
    let coaches = ["TWP2-011", "TWP2-012"].map(|name| vehicle(&play.simulation, name));
    play.take(index, engine, 1);
    let end = End::BOTH
        .into_iter()
        .find(|end| joined(play.of(index), engine)[*end].is_some())
        .expect("the coaches hang on it");
    let parcel = pack(play.of(index), engine, play.net.host.world_time());
    let part = WorldChange::Coupling(CouplingChange::Parted {
        vehicle: engine,
        end,
        broken: false,
    });
    assert!(play.net.clients[index].session.change(part));
    (play, index, engine, coaches, parcel)
}

/// Goes on without the game of the guests.
fn run_the_host(play: &mut Play, seconds: f64) {
    for _ in 0..(seconds * 100.0) as u64 {
        play.net.step(0.01);
        play.host.step(&mut play.simulation, &mut play.net.host);
    }
}

#[test]
fn a_state_which_comes_too_late_changes_nothing() {
    let (mut play, index, _, coaches, _) = coaches_given_up_late();
    run_the_host(&mut play, 1.0);
    assert!(coaches.iter().all(|id| is_replica(&play.simulation, *id)));
    run_the_host(&mut play, 3.0);
    assert!(coaches.iter().all(|id| !is_replica(&play.simulation, *id)));
    push(&mut play.simulation, coaches[0], -4.0);
    let start = play.places(coaches[0])[0];
    // their game goes on, and sends how the coaches stood
    play.run(2.0);
    let way = start.distance(play.places(coaches[0])[0]);
    assert!((6.0..10.0).contains(&way), "{way} m");
    assert!(!play.net.clients[index].session.is_own(coaches[0]));
}

#[test]
fn a_state_of_half_a_train_leaves_nothing_behind() {
    let (mut play, index, _, coaches, mut parcel) = coaches_given_up_late();
    run_the_host(&mut play, 0.5);
    parcel.train.vehicles.retain(|(id, ..)| *id != coaches[1]);
    let session = &mut play.net.clients[index].session;
    assert!(session.hand_over(&coaches[..1], write(&parcel)));
    run_the_host(&mut play, 4.0);
    // both of them move here, and still hang together
    push(&mut play.simulation, coaches[0], -4.0);
    let start = coaches.map(|id| play.places(id)[0]);
    run_the_host(&mut play, 2.0);
    for (id, start) in coaches.into_iter().zip(start) {
        assert!(!is_replica(&play.simulation, id));
        let way = start.distance(play.places(id)[0]);
        assert!((6.0..10.0).contains(&way), "{way} m");
    }
    assert!(play.simulation.vehicles().same_train(coaches[0], coaches[1]));
}

/// Two engines coupled together.
const PAIR: &str = "trainset none te_b_t3_3330 40 0
        node -1 0 OBCY-1 dynamic testowo tek4_mieta tek4 0 nobody 3 0 enddynamic
        node -1 0 OBCY-2 dynamic testowo tek4_mieta tek4 0 nobody 0 0 enddynamic
        endtrainset";

/// An engine is parted from the train of a guest whose game hangs, and another guest drives away with it before its state has come: the
/// host doesn't move it as well when it has waited long enough.
#[test]
fn a_train_which_only_passes_through_the_host_moves_on_one_machine() {
    let mut play = Play::new(&[PAIR]);
    let (one, two) = (play.join(LineQuality::GOOD), play.join(LineQuality::GOOD));
    for index in [one, two] {
        assert!(play.run_until(20.0, is_playing(index)));
    }
    let [first, second] = ["OBCY-1", "OBCY-2"].map(|name| vehicle(&play.simulation, name));
    play.take(one, first, 1);
    play.put_at_desk(two, second, 1);
    let ends = play.net.host.fleet().get(first).expect("it").ends;
    let end = End::BOTH.into_iter().find(|end| ends[*end].is_some());
    let part = WorldChange::Coupling(CouplingChange::Parted {
        vehicle: first,
        end: end.expect("they are coupled"),
        broken: false,
    });
    assert!(play.net.clients[one].session.change(part));
    let run = |play: &mut Play, seconds: f64| {
        for _ in 0..(seconds * 100.0) as u64 {
            play.net.step(0.01);
            play.host.step(&mut play.simulation, &mut play.net.host);
            play.clients[two].step(&mut play.net.clients[two].session);
        }
    };
    run(&mut play, 0.5);
    assert_eq!(play.net.host.simulator(second), HOST);
    assert!(
        is_replica(&play.simulation, second),
        "the host waits for its state"
    );
    let sit = Action::TakeCab {
        vehicle: second,
        cab: 1,
    };
    assert_eq!(play.act(two, &sit), Ok(()));
    run(&mut play, 1.0);
    assert!(play.net.clients[two].session.is_own(second));
    run(&mut play, 4.0);
    assert_eq!(play.net.host.simulator(second), play.player(two));
    assert!(
        is_replica(&play.simulation, second),
        "it moves at the second guest's"
    );
    assert!(!is_replica(play.of(two), second));
}

/// Two engines on one track, so near that they can be coupled.
const NEIGHBOURS: [&str; 2] = [
    "trainset none te_b_t3_3330 40 0
        node -1 0 OBCY-1 dynamic testowo tek4_mieta tek4 0 nobody 0 0 enddynamic
        endtrainset",
    "trainset none te_b_t3_3330 57 0
        node -1 0 OBCY-2 dynamic testowo tek4_mieta tek4 0 nobody 0 0 enddynamic
        endtrainset",
];

/// Whoever couples on to the train of a driver with an older seat gives theirs away. The coupling is there on every machine then.
#[test]
fn a_train_coupled_on_to_an_older_driver_goes_to_them() {
    for is_host_older in [true, false] {
        let mut play = Play::new(&NEIGHBOURS);
        let [first, second] = ["OBCY-1", "OBCY-2"].map(|name| vehicle(&play.simulation, name));
        let old = play.join(LineQuality::GOOD);
        // the state of the train takes a while: until it is there nobody may take them for parted
        let young = play.join(LineQuality::BAD);
        for index in [old, young] {
            assert!(play.run_until(20.0, is_playing(index)));
        }
        if is_host_older {
            let host = walker_of(PlayerId(0));
            assert!(play.simulation.seat_person(host, first, 1));
            play.run(0.5);
            let sit = Action::TakeCab {
                vehicle: first,
                cab: 1,
            };
            let done = play.host.act(&mut play.simulation, &mut play.net.host, &sit);
            assert_eq!(done, Ok(()));
        } else {
            play.take(old, first, 1);
        }
        play.take(young, second, 1);
        // the ends which look at each other
        let places = [first, second].map(|id| play.places(id)[0]);
        let towards = |id: VehicleId, other: DVec3| {
            let known = play.simulation.vehicles().vehicle(id).expect("it");
            let ends = End::BOTH.into_iter();
            ends.min_by(|one, two| {
                let away = |end: &End| known.end(*end).distance(other);
                away(one).total_cmp(&away(two))
            })
            .expect("two ends")
        };
        let ends = (towards(first, places[1]), towards(second, places[0]));
        stand_at(&mut play, young, second, ends.1);
        let couple = Action::Couple {
            vehicle: second,
            end: ends.1,
        };
        assert_eq!(play.act(young, &couple), Ok(()), "host older: {is_host_older}");
        // once they are joined they stay so, also while the state of the train is on its way
        let are_joined = |play: &Play| play.net.host.fleet().are_together(first, second);
        assert!(play.run_until(3.0, are_joined), "host older: {is_host_older}");
        for _ in 0..600 {
            play.step();
            assert!(are_joined(&play), "host older: {is_host_older}");
        }
        let driver = if is_host_older { HOST } else { play.player(old) };
        assert_eq!(
            play.net.host.simulator(second),
            driver,
            "host older: {is_host_older}"
        );
        assert_eq!(play.net.host.fleet().members(first).len(), 2);
        let machines = [
            ("the host", &play.simulation),
            ("the older", play.of(old)),
            ("the younger", play.of(young)),
        ];
        for (name, simulation) in machines {
            assert_eq!(
                joined(simulation, first)[ends.0],
                Some(second),
                "at {name}, host older: {is_host_older}"
            );
        }
        let own = if is_host_older {
            &play.simulation
        } else {
            play.of(old)
        };
        assert!(!is_replica(own, first) && !is_replica(own, second));
        assert_eq!(is_replica(&play.simulation, second), !is_host_older);
    }
}

/// A guest takes the command of a cell for all: only as the driver of a train which stands before the sign.
#[test]
fn a_command_of_a_cell_is_taken_only_by_who_stands_before_it() {
    let mut play = Play::new(&[]);
    let (driver, mate) = (play.join(LineQuality::GOOD), play.join(LineQuality::GOOD));
    for index in [driver, mate] {
        assert!(play.run_until(20.0, is_playing(index)));
    }
    let engine = vehicle(&play.simulation, "TEK4-007");
    let program = play.simulation.events().program();
    let signal = |name: &str| {
        let cell = program.cell(&format!("{name}_sem")).expect("the cell");
        let event = program.event(&format!("{name}_info")).expect("the event");
        (cell, event)
    };
    let (near, far) = (signal("te_a_c1"), signal("te_b_b2"));
    let waits = |play: &Play, event| play.simulation.events().sign(event).expect("a sign").to_take;
    let command = |play: &mut Play| {
        for (cell, event) in [near, far] {
            let order = WorldChange::MemCell {
                cell,
                text: rsz_net::bounded::Text::new("Change_direction").expect("it is short"),
                values: [1.0, 0.0],
            };
            assert!(play.net.clients[driver].session.change(order));
            play.run(0.3);
            assert!(waits(play, event), "a command to be taken");
        }
    };
    let take = |play: &mut Play, who: usize| {
        for (cell, _) in [near, far] {
            let told = write(&ToHost::Took(cell));
            assert!(play.net.clients[who].session.tell(ASKING, told));
        }
        play.run(0.3);
        (waits(play, near.1), waits(play, far.1))
    };
    command(&mut play);
    // who only walks about, and who drives but isn't there
    assert_eq!(take(&mut play, mate), (true, true));
    play.take(driver, engine, 1);
    command(&mut play);
    assert!(play.net.clients[driver].session.open_train(true));
    play.run(0.5);
    play.put_at_desk(mate, engine, 1);
    let sit = Action::TakeCab {
        vehicle: engine,
        cab: 1,
    };
    assert_eq!(play.act(mate, &sit), Ok(()));
    play.run(1.0);
    assert!(play.net.host.seats().len() == 2);
    assert_eq!(take(&mut play, mate), (true, true), "beside the driver");
    assert_eq!(take(&mut play, driver), (false, true));
    assert_eq!(play.act(driver, &Action::LeaveCab(Leaving::Braked)), Ok(()));
}

/// Somebody comes in while a switch is thrown all the time: they have it as everybody has, whatever moment their world is of.
#[test]
fn who_joins_misses_no_change_while_the_world_is_packed() {
    let mut play = Play::new(&[]);
    let track = play.simulation.network().tracks().iter();
    let (track, _) = (0_usize..)
        .map(rsz_core::TrackId::from)
        .zip(track)
        .find(|(_, track)| matches!(track.kind, rsz_scenery::TrackKind::Switch))
        .expect("a switch");
    let throw = |play: &mut Play, path: u8| {
        let order = Action::Switch { track, path };
        let done = play.host.order(&mut play.simulation, &mut play.net.host, &order);
        assert_eq!(done, Ok(()));
    };
    let mut path = play.simulation.network().state(track).set;
    for round in 0..4 {
        let index = play.join(LineQuality::GOOD);
        for step in 0..3000 {
            if step % 3 == 0 {
                path = u8::from(path == 0);
                throw(&mut play, path);
            }
            play.step();
            if is_playing(index)(&play) && step > 100 + round {
                break;
            }
        }
        assert!(is_playing(index)(&play));
        play.run(0.5);
        for index in 0..=index {
            assert_eq!(play.of(index).network().state(track).set, path, "guest {index}");
        }
    }
}
