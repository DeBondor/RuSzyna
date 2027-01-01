// SPDX-License-Identifier: MPL-2.0
//! Whole sessions over a network which exists only in memory, in virtual time.

mod common;

use common::*;
use rsz_core::{End, EventId, PlayerId, Rng, TrackId, VehicleId};
use rsz_net::client::{ClientEvent, ClientStage, Ended};
use rsz_net::crew::HOST;
use rsz_net::fleet::Coupling;
use rsz_net::host::{HostConfig, HostEvent, Route};
use rsz_net::message::*;
use rsz_net::radio::{RadioKind, RadioSet};
use rsz_net::roles::Role;
use rsz_net::virtual_net::LineQuality;

fn switch(track: u32, position: u8) -> WorldChange {
    WorldChange::Switch {
        track: TrackId(track),
        position,
    }
}

fn ended(play: &Play, index: usize) -> Option<Ended> {
    play.last(index, |event| match event {
        ClientEvent::Ended(why) => Some(why.clone()),
        _ => None,
    })
}

fn answer(play: &Play, index: usize) -> Option<TakeResult> {
    play.last(index, |event| match event {
        ClientEvent::SeatAnswer { result, .. } => Some(*result),
        _ => None,
    })
}

#[test]
fn trains_of_the_host_are_seen_where_they_are() {
    let mut play = Play::new(config(), trains(10, 3), 1);
    let one = play.enter(1, LineQuality::BAD);
    for train in 0..10 {
        play.set_speed(None, train * 3, 10.0 + f64::from(train));
    }
    play.run(10.0);
    let mut worst = 0.0_f64;
    for _ in 0..1000 {
        play.step();
        for train in 0..10 {
            let speed = 10.0 + f64::from(train);
            let shown = play.session(one).replicas().train(VehicleId(train * 3)).unwrap();
            let right = play.host.vehicles[&VehicleId(train * 3)].0 - speed * shown.delay;
            worst = worst.max((shown.travelled - right).abs());
            assert!(shown.delay < 0.55, "{}", shown.delay);
        }
    }
    // the clocks differ by half of the jitter at most, which is 0.03 s of 19 m/s
    assert!(worst < 1.0, "{worst}");
    assert_eq!(play.net.host.dropped_events(), 0);
}

#[test]
fn who_comes_late_has_the_same_world() {
    let mut play = Play::new(
        HostConfig {
            role: Role::Dispatcher,
            ..config()
        },
        trains(2, 1),
        2,
    );
    let mut rng = Rng::named(5, "switches");
    let first = play.enter(1, LineQuality::BAD);
    play.packing = 0.7;
    let mut late = Vec::new();
    for step in 0..3000 {
        // changes all the time, by the host and by a dispatcher, also while the state for somebody is packed and sent
        if rng.unit() < 0.3 {
            let change = switch((rng.unit() * 20.0) as u32, (rng.unit() * 4.0) as u8);
            if rng.unit() < 0.5 {
                assert!(play.net.host.publish(change.clone()));
                if let WorldChange::Switch { track, position } = change {
                    play.host.switches.insert(track.0, position);
                }
            } else if play.session(first).stage() == ClientStage::Playing {
                play.session(first).change(change);
            }
        }
        if step % 500 == 250 {
            late.push(play.join(client(10 + (step / 500) as u8), LineQuality::BAD));
        }
        play.step();
    }
    play.run(5.0);
    assert_eq!(late.len(), 6);
    assert!(play.host.switches.len() == 20);
    for index in late.into_iter().chain([first]) {
        assert_eq!(play.session(index).stage(), ClientStage::Playing);
        assert_eq!(play.games[index].switches, play.host.switches);
    }
}

/// How far a train leaps on somebody's screen beyond what its speed explains, while something is done.
fn worst_leap(play: &mut Play, viewer: usize, train: u32, seconds: f64) -> f64 {
    let mut worst = 0.0_f64;
    let mut last = play.session(viewer).replicas().train(VehicleId(train)).unwrap();
    for _ in 0..(seconds * 100.0) as u32 {
        play.step();
        let shown = play.session(viewer).replicas().train(VehicleId(train)).unwrap();
        let explained = 0.5 * (last.speed + shown.speed) * 0.01;
        worst = worst.max((shown.travelled - last.travelled - explained).abs());
        last = shown;
    }
    worst
}

#[test]
fn a_train_changes_hands_without_a_leap() {
    let mut play = Play::new(config(), trains(2, 4), 3);
    let (one, two, viewer) = (
        play.enter(1, LineQuality::BAD),
        play.enter(2, LineQuality::BAD),
        play.enter(3, LineQuality::BAD),
    );
    play.set_speed(None, 0, 20.0);
    play.run(5.0);
    // from the host to a player
    assert!(play.session(one).take_train(VehicleId(1)));
    let leap = worst_leap(&mut play, viewer, 0, 5.0);
    assert!(leap < 0.03, "taken: {leap}");
    assert_eq!(answer(&play, one), Some(TakeResult::Granted));
    assert!(play.session(one).is_own(VehicleId(3)));
    assert_eq!(play.net.host.simulator(VehicleId(0)), play.player(one));
    assert!(!play.host.vehicles.contains_key(&VehicleId(0)) && play.games[one].vehicles.len() == 4);
    // nobody else gets it unless it's offered
    play.session(two).take_train(VehicleId(0));
    play.run(1.0);
    assert_eq!(answer(&play, two), Some(TakeResult::Taken));
    let to = play.player(two);
    play.session(one).offer_train(Some(to));
    play.run(1.0);
    assert!(
        play.logs[two]
            .iter()
            .any(|event| matches!(event, ClientEvent::Offered { .. }))
    );
    play.session(two).take_train(VehicleId(0));
    let leap = worst_leap(&mut play, viewer, 0, 5.0);
    assert!(leap < 0.03, "handed over: {leap}");
    assert_eq!(play.net.host.simulator(VehicleId(0)), to);
    assert!(play.games[one].vehicles.is_empty() && play.games[two].vehicles.len() == 4);
    // the first one is still in the cab, and has it back when the other one gets up
    play.leave(two, LeaveMode::ToComputer);
    let leap = worst_leap(&mut play, viewer, 0, 3.0);
    assert!(leap < 0.03, "left to the other: {leap}");
    assert_eq!(play.games[one].vehicles.len(), 4);
    play.leave(one, LeaveMode::Braked);
    let leap = worst_leap(&mut play, viewer, 0, 3.0);
    assert!(leap < 0.03, "left to the host: {leap}");
    assert!(play.games[one].vehicles.is_empty() && play.host.vehicles.len() == 8);
    let left = play.host_log.iter().any(|event| {
        matches!(
            event,
            HostEvent::TrainLeft {
                mode: LeaveMode::Braked,
                state: Some(_),
                ..
            }
        )
    });
    assert!(left);
    // and it's where it would be if nothing had happened: 20 m/s for all the time
    let (place, speed) = play.host.vehicles[&VehicleId(0)];
    assert_eq!(speed, 20.0);
    // by the clock of the world: what is lost on the way is made up for
    let shown = play.session(viewer).replicas().train(VehicleId(0)).unwrap();
    assert!((shown.travelled + 20.0 * shown.delay - place).abs() < 1.5);
}

#[test]
fn a_lost_driver_gets_the_train_back() {
    let mut play = Play::new(config(), trains(2, 2), 4);
    let (one, viewer) = (play.enter(1, LineQuality::BAD), play.enter(2, LineQuality::GOOD));
    play.take(one, 0);
    play.set_speed(Some(one), 0, 15.0);
    play.run(7.0);
    let player = play.player(one);
    play.host.braking = 0.5;
    play.net.clients[one].cut = true;
    let leap = worst_leap(&mut play, viewer, 0, 16.0);
    // nothing was heard for 15 s: it has slowed down on the screen, and then goes on as the host has it
    assert!(leap < 0.1, "{leap}");
    assert_eq!(play.net.host.simulator(VehicleId(0)), HOST);
    let lost = play.host_log.iter().find_map(|event| match event {
        HostEvent::DriverLost { state, .. } => Some(state.clone()),
        _ => None,
    });
    assert!(lost.unwrap().is_some());
    assert_eq!(play.session(one).stage(), ClientStage::Reconnecting);
    // nobody else can take it
    play.session(viewer).take_train(VehicleId(0));
    play.run(20.0);
    assert_eq!(answer(&play, viewer), Some(TakeResult::Taken));
    assert_eq!(play.host.vehicles[&VehicleId(0)].1, 0.0);
    // back within the minute
    play.net.clients[one].cut = false;
    assert!(play.run_until(10.0, |play| play.games[one].vehicles.len() == 2));
    assert_eq!(play.player(one), player);
    assert!(
        play.logs[one]
            .iter()
            .any(|event| matches!(event, ClientEvent::Returned { kept: true, .. }))
    );
    assert!(play.host_log.contains(&HostEvent::PlayerReturned { player }));
    play.run(1.0);
    assert_eq!(play.net.host.simulator(VehicleId(0)), player);
    // and the second time not
    play.net.clients[one].cut = true;
    play.run(80.0);
    assert_eq!(play.net.host.players().len(), 2);
    assert!(play.net.host.seats().is_empty());
    assert!(
        play.host_log
            .iter()
            .any(|event| matches!(event, HostEvent::PlayerLeft { .. }))
    );
    assert!(play.run_until(20.0, |play| ended(play, one) == Some(Ended::Lost)));
    // the train is free again
    play.take(viewer, 0);
}

/// The public relays let some 45 KiB in a second through for a host, and what is more waits there until the connection breaks.
#[test]
fn whoever_is_behind_a_relay_isnt_flooded() {
    let mut play = Play::new(config(), trains(60, 4), 13);
    let mut rng = Rng::named(13, "ballast");
    // it can't be packed, as large as the state of a line of 60 km
    play.host.ballast = (0..400_000).map(|_| rng.next_u64() as u8).collect();
    for train in 0..60 {
        play.set_speed(None, train * 4, 20.0);
    }
    let straight = play.enter(1, LineQuality::GOOD);
    let mut behind = Vec::new();
    let mut most = 0.0_f64;
    for number in 2..=3 {
        let one = play.join(client(number), LineQuality::GOOD);
        play.net.clients[one].route = Route::Public;
        behind.push(one);
        for second in 0..40 {
            let sent = |play: &Play| -> usize { behind.iter().map(|one| play.net.traffic(*one).0).sum() };
            let before = sent(&play);
            play.run(4.0);
            most = most.max((sent(&play) - before) as f64 / 4.0);
            if play.session(one).stage() == ClientStage::Playing && second > 5 {
                break;
            }
        }
        assert_eq!(play.session(one).stage(), ClientStage::Playing);
    }
    let most = most / 1024.0;
    assert!((20.0..43.0).contains(&most), "{most} KiB/s");
    // those who are reached straight get what they need meanwhile
    assert!(play.session(straight).replicas().train(VehicleId(0)).is_some());
}

/// Whoever comes back says how their radio is set. That is no reason to send them out, however soon it comes.
#[test]
fn who_comes_back_with_a_radio_stays() {
    const ON: RadioSet = RadioSet {
        on: true,
        kind: RadioKind::Cab,
        channel: 3,
    };
    // with a state of the world which is all there already, and with one which has to come again
    for ballast in [0, 300_000] {
        let mut play = Play::new(config(), trains(1, 1), 11);
        play.host.ballast = vec![7; ballast];
        let one = play.enter(1, LineQuality::BAD);
        play.take(one, 0);
        play.session(one).set_radio(ON);
        play.run(1.0);
        for time in 1..=4 {
            play.net.clients[one].cut = true;
            play.run(18.0);
            assert_eq!(play.session(one).stage(), ClientStage::Reconnecting);
            play.net.clients[one].cut = false;
            // each time another state, or it would be the one which is there
            play.host.ballast.extend([time; 9]);
            assert!(
                play.run_until(15.0, |play| play.session(one).stage() == ClientStage::Playing),
                "{ballast}: {time}, {:?}",
                ended(&play, one)
            );
            play.run(2.0);
            assert_eq!(
                play.session(one).stage(),
                ClientStage::Playing,
                "{ballast}: {time}"
            );
        }
        assert_eq!(ended(&play, one), None);
    }
}

/// A game of before says it as soon as it is let in again, before it has the world.
#[test]
fn a_radio_which_comes_too_early_is_taken() {
    let mut play = Play::new(config(), trains(1, 1), 12);
    let one = play.join(client(1), LineQuality::GOOD);
    // let in, and the scenery isn't read yet
    for _ in 0..50 {
        play.net.step(0.01);
    }
    assert_eq!(play.session(one).stage(), ClientStage::Loading);
    let conn = play
        .net
        .host
        .connections()
        .first()
        .map(|(conn, _)| *conn)
        .unwrap();
    let radio = ClientMessage::Radio(RadioSet::default()).encode();
    let now = play.net.now;
    play.net.host.receive(conn, &radio, now);
    assert_eq!(play.net.host.connections().len(), 1);
    // anything about the world is still out of its order
    let take = ClientMessage::TakeTrain(VehicleId(0)).encode();
    play.net.host.receive(conn, &take, now);
    assert_eq!(play.net.host.connections().len(), 0);
}

#[test]
fn a_mate_takes_over_from_a_lost_driver() {
    let mut play = Play::new(config(), trains(1, 2), 5);
    let (one, two) = (play.enter(1, LineQuality::GOOD), play.enter(2, LineQuality::GOOD));
    play.take(one, 0);
    play.session(one).open_train(true);
    play.run(0.5);
    play.session(two).take_train(VehicleId(1));
    play.run(0.5);
    assert_eq!(answer(&play, two), Some(TakeResult::Aboard));
    play.net.clients[one].cut = true;
    play.run(16.0);
    assert_eq!(play.net.host.simulator(VehicleId(0)), HOST);
    play.take(two, 0);
    play.net.clients[one].cut = false;
    play.run(10.0);
    // the first one is back, beside them
    assert_eq!(play.net.host.simulator(VehicleId(0)), play.player(two));
    assert_eq!(play.net.host.seats().len(), 2);
    assert!(play.games[one].vehicles.is_empty() && play.games[two].vehicles.len() == 2);
    // somebody who isn't noticed: the seat of a lost driver falls to the mate with the state from the host
    play.net.clients[two].cut = true;
    play.run(80.0);
    assert!(play.run_until(5.0, |play| play.games[one].vehicles.len() == 2));
}

fn joined(vehicle: u32, end: End, other: u32, other_end: End) -> WorldChange {
    let with = Coupling {
        other: VehicleId(other),
        other_end,
        flags: 1,
    };
    WorldChange::Coupling(CouplingChange::Joined {
        vehicle: VehicleId(vehicle),
        end,
        with,
    })
}

fn parted(vehicle: u32, end: End) -> WorldChange {
    WorldChange::Coupling(CouplingChange::Parted {
        vehicle: VehicleId(vehicle),
        end,
        broken: false,
    })
}

#[test]
fn a_consist_follows_its_couplings() {
    // trains of two vehicles at 0, 200, 400 ... m
    let mut play = Play::new(config(), trains(5, 2), 6);
    let (one, two) = (play.enter(1, LineQuality::BAD), play.enter(2, LineQuality::BAD));
    play.take(one, 0);
    // too far away: 200 m between two trains of 40 m
    assert!(play.session(one).change(joined(1, End::Rear, 2, End::Front)));
    play.run(1.0);
    let told = play.last(one, |event| match event {
        ClientEvent::Changed { by: HOST, change } => Some(change.clone()),
        _ => None,
    });
    assert_eq!(told, Some(parted(1, End::Rear)));
    assert_eq!(play.net.host.fleet().members(VehicleId(0)).len(), 2);
    // there
    play.set_speed(Some(one), 0, 20.0);
    play.run(8.0);
    play.set_speed(Some(one), 0, 0.0);
    play.run(1.0);
    assert!(play.session(one).change(joined(1, End::Rear, 2, End::Front)));
    assert!(play.run_until(3.0, |play| play.games[one].vehicles.len() == 4));
    assert!(!play.host.vehicles.contains_key(&VehicleId(2)));
    // the wagons at the back stay, and are the host's again
    assert!(play.session(one).change(parted(1, End::Rear)));
    assert!(play.run_until(3.0, |play| play.host.vehicles.contains_key(&VehicleId(3))));
    // onto the train of another player: only if they let them, and then the older seat has it
    play.take(two, 4);
    play.set_speed(Some(two), 4, 0.0);
    play.set_speed(Some(one), 0, 20.0);
    play.run(10.0);
    play.set_speed(Some(one), 0, 0.0);
    play.run(1.0);
    play.session(one).change(joined(0, End::Front, 5, End::Rear));
    play.run(1.0);
    assert_eq!(play.net.host.fleet().members(VehicleId(4)).len(), 2);
    play.session(two).open_train(true);
    play.run(1.0);
    play.session(one).change(joined(0, End::Front, 5, End::Rear));
    play.run(2.0);
    assert_eq!(play.net.host.fleet().members(VehicleId(4)).len(), 4);
    assert_eq!(play.net.host.simulator(VehicleId(4)), play.player(one));
    assert!(play.games[one].vehicles.len() == 4 && play.games[two].vehicles.is_empty());
    let lost = play.logs[two]
        .iter()
        .any(|event| matches!(event, ClientEvent::TrainLost { .. }));
    assert!(lost);
    // apart again each has their own
    play.session(one).change(parted(0, End::Front));
    assert!(play.run_until(3.0, |play| play.games[two].vehicles.len() == 2
        && play.games[one].vehicles.len() == 2));
}

#[test]
fn nobody_does_what_they_may_not() {
    let mut play = Play::new(config(), trains(3, 1), 7);
    let (one, two) = (play.enter(1, LineQuality::GOOD), play.enter(2, LineQuality::GOOD));
    play.take(one, 0);
    let asked = |play: &Play| {
        play.host_log
            .iter()
            .filter(|event| matches!(event, HostEvent::Asked { .. }))
            .count()
    };
    let of_vehicle = |vehicle| WorldChange::Vehicle {
        vehicle: VehicleId(vehicle),
        values: rsz_net::bounded::List::first(vec![(1, 1)]),
    };
    play.session(two).change(switch(1, 1));
    play.session(two).change(WorldChange::Clock(Default::default()));
    play.session(two).change(WorldChange::Removed {
        vehicle: VehicleId(0),
    });
    let event = |activator| WorldChange::Event {
        event: EventId(1),
        activator,
        delay: 0.0,
        choice: 0,
    };
    play.session(two).change(event(Some(VehicleId(0))));
    play.session(two).change(event(None));
    assert!(!play.session(two).change(of_vehicle(0)));
    play.run(1.0);
    assert_eq!(asked(&play), 0);
    // the own train sets off events, and its driver tells what is switched in it
    play.session(one).change(event(Some(VehicleId(0))));
    play.session(one).change(of_vehicle(0));
    play.run(1.0);
    assert_eq!(asked(&play), 1);
    assert!(play.logs[two].contains(&ClientEvent::Changed {
        by: play.player(one),
        change: of_vehicle(0)
    }));
    // a dispatcher may
    let player = play.player(two);
    play.net.host.set_role(player, Role::Dispatcher);
    play.session(two).change(switch(1, 1));
    play.run(1.0);
    assert_eq!(play.games[one].switches[&1], 1);
    // but doesn't drive
    play.session(two).take_train(VehicleId(1));
    play.run(1.0);
    assert_eq!(answer(&play, two), Some(TakeResult::NotAllowed));
    // the cab of another one is out of reach
    let horn = Operation {
        vehicle: VehicleId(0),
        place: ControlPlace::Cab,
        control: 7,
        value: 1.0,
        hold: Hold::Begin,
    };
    play.session(two).operate(horn);
    play.run(1.0);
    assert!(
        !play.logs[one]
            .iter()
            .any(|event| matches!(event, ClientEvent::Operate { .. }))
    );
    play.net.host.set_role(player, Role::Driver);
    play.session(one).open_train(true);
    play.run(0.5);
    play.session(two).take_train(VehicleId(0));
    play.run(0.5);
    play.session(two).operate(horn);
    play.run(0.5);
    assert!(play.logs[one].contains(&ClientEvent::Operate {
        by: player,
        operation: horn
    }));
    // who is gone doesn't hold it any more
    play.net.clients[two].cut = true;
    play.run(16.0);
    let released = Operation {
        hold: Hold::End,
        value: 0.0,
        ..horn
    };
    assert!(play.logs[one].contains(&ClientEvent::Operate {
        by: player,
        operation: released
    }));
}

#[test]
fn a_moderator_keeps_order() {
    let mut play = Play::new(config(), trains(3, 1), 8);
    let (one, two) = (play.enter(1, LineQuality::GOOD), play.enter(2, LineQuality::GOOD));
    let (first, second) = (play.player(one), play.player(two));
    let kick = |player| Moderation::Kick {
        player,
        reason: rsz_net::bounded::Line::tidy("enough"),
    };
    play.session(two).moderate(kick(first));
    play.run(1.0);
    assert_eq!(play.net.host.players().len(), 3);
    play.net.host.set_role(second, Role::Moderator);
    play.run(0.5);
    play.session(two).moderate(kick(HOST));
    play.session(two).moderate(Moderation::Mute {
        player: first,
        muted: true,
    });
    play.run(0.5);
    assert!(
        play.session(two)
            .players()
            .iter()
            .any(|one| one.id == first && one.muted)
    );
    play.session(one).say(ChatScope::Everybody, "hello");
    play.run(0.5);
    assert!(
        !play.logs[two]
            .iter()
            .any(|event| matches!(event, ClientEvent::Chat { .. }))
    );
    play.session(two).moderate(kick(first));
    play.run(1.0);
    assert_eq!(
        ended(&play, one),
        Some(Ended::Refused(Refusal::Kicked {
            reason: rsz_net::bounded::Line::tidy("enough")
        }))
    );
    // whoever was only sent out may come again, whoever is banned may not
    let again = play.enter(1, LineQuality::GOOD);
    let third = play.player(again);
    play.session(two).moderate(Moderation::Ban {
        player: third,
        reason: Default::default(),
    });
    play.run(1.0);
    assert_eq!(ended(&play, again), Some(Ended::Refused(Refusal::Banned)));
    let again = play.join(client(1), LineQuality::GOOD);
    play.run(1.0);
    assert_eq!(ended(&play, again), Some(Ended::Refused(Refusal::Banned)));
    assert_eq!(play.net.host.bans().len(), 1);
    play.net.host.unban(&identity(1));
    play.enter(1, LineQuality::GOOD);
}

#[test]
fn who_isnt_let_in_hears_why() {
    let with_password = HostConfig {
        password: Some("semafor".into()),
        players: 3,
        ..config()
    };
    let mut play = Play::new(with_password, trains(1, 1), 9);
    let asks = |number: u8, password: Option<&str>| rsz_net::client::ClientConfig {
        password: password.map(str::to_owned),
        ..client(number)
    };
    let none = play.join(asks(1, None), LineQuality::GOOD);
    let wrong = play.join(asks(2, Some("stacja")), LineQuality::GOOD);
    let right = play.join(asks(3, Some(" semafor ")), LineQuality::GOOD);
    play.run(2.0);
    assert_eq!(ended(&play, none), Some(Ended::Refused(Refusal::PasswordNeeded)));
    assert_eq!(ended(&play, wrong), Some(Ended::Refused(Refusal::PasswordWrong)));
    assert_eq!(play.session(right).stage(), ClientStage::Playing);
    // trying them all doesn't help
    for _ in 0..5 {
        play.join(asks(2, Some("tarcza")), LineQuality::GOOD);
        play.run(1.0);
    }
    let last = play.join(asks(2, Some("semafor")), LineQuality::GOOD);
    play.run(1.0);
    assert_eq!(ended(&play, last), Some(Ended::Refused(Refusal::TooManyTries)));
    play.net.host.set_password(None);
    play.enter(4, LineQuality::GOOD);
    let full = play.join(client(5), LineQuality::GOOD);
    play.run(1.0);
    assert_eq!(ended(&play, full), Some(Ended::Refused(Refusal::Full)));
    // the host ends it for all
    play.net.host.close_session();
    play.run(1.0);
    assert_eq!(ended(&play, right), Some(Ended::Refused(Refusal::Closing)));
}

#[test]
fn the_host_is_asked_and_the_files_are_compared() {
    let mut play = Play::new(
        HostConfig {
            ask: true,
            ..config()
        },
        trains(1, 1),
        10,
    );
    let (one, two, slow) = (
        play.join(client(1), LineQuality::GOOD),
        play.join(client(2), LineQuality::GOOD),
        play.join(client(3), LineQuality::GOOD),
    );
    play.run(30.0);
    let requests: Vec<_> = play
        .host_log
        .iter()
        .filter_map(|event| match event {
            HostEvent::JoinRequested(request) => Some(request.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        requests.iter().map(|one| &*one.name).collect::<Vec<_>>(),
        ["P1", "P2", "P3"]
    );
    assert_eq!(play.session(one).stage(), ClientStage::Asking);
    assert!(play.net.host.answer_join(requests[0].request, true));
    assert!(play.net.host.answer_join(requests[1].request, false));
    play.run(1.0);
    assert_eq!(play.session(one).stage(), ClientStage::Playing);
    assert_eq!(ended(&play, two), Some(Ended::Refused(Refusal::Declined)));
    play.run(35.0);
    assert_eq!(ended(&play, slow), Some(Ended::Refused(Refusal::Declined)));
    assert!(!play.net.host.answer_join(requests[2].request, true));
    // another version of the scenery
    play.net.host.set_ask(false);
    let index = play.net.join(client(4), LineQuality::GOOD);
    for _ in 0..100 {
        play.net.step(0.01);
        let session = &mut play.net.clients[index].session;
        while let Some(event) = session.next_event() {
            match event {
                ClientEvent::Welcome(welcome) => {
                    assert_eq!(&*welcome.scenario, "scenery/line.scn");
                    session.ready(manifest("2"));
                }
                ClientEvent::Ended(why) => {
                    let Ended::Refused(Refusal::Content(differences)) = &why else {
                        panic!("{why:?}")
                    };
                    assert_eq!(differences.count, 1);
                    let text = why.sentence("1", rsz_net::text::Language::English).unwrap();
                    assert!(text.render(rsz_net::text::Language::English).contains("line.scn"));
                    return;
                }
                _ => {}
            }
        }
    }
    panic!("nothing was said about the files");
}

#[test]
fn a_server_has_no_player_and_keeps_its_line_free() {
    let server = HostConfig {
        player: None,
        state_rate: 100e3,
        ..config()
    };
    let mut play = Play::new(server, trains(4, 2), 12);
    play.set_speed(None, 0, 10.0);
    let one = play.enter(1, LineQuality::GOOD);
    assert_eq!(play.net.host.players().len(), 1);
    play.net.host.say(ChatScope::Everybody, "restart at ten");
    play.run(0.5);
    let told = play.last(one, |event| match event {
        ClientEvent::Chat { from, text, .. } => Some((*from, text.to_string())),
        _ => None,
    });
    assert_eq!(told, Some((HOST, "restart at ten".into())));
    // 1 MB for the next one takes its ten seconds, and nobody else notices it
    let mut rng = Rng::named(1, "ballast");
    play.host.ballast = (0..1_000_000).map(|_| rng.next_u64() as u8).collect();
    let two = play.join(client(2), LineQuality::GOOD);
    play.run(5.0);
    let part = play.session(two).progress().unwrap().share();
    assert!((0.4..0.6).contains(&part), "{part}");
    assert!(play.net.traffic(one).0 < 60_000);
    assert!(play.run_until(7.0, |play| play.session(two).stage() == ClientStage::Playing));
    assert_eq!(play.games[two].ballast, play.host.ballast);
}

/// The first game hangs, but its line lives: it must not come back by itself and push out the one begun after it, which would push it out
/// in turn.
#[test]
fn of_two_games_of_one_player_the_later_one_stays() {
    for plays in [false, true] {
        let mut play = Play::new(config(), trains(1, 1), 12);
        let first = if plays {
            play.enter(1, LineQuality::GOOD)
        } else {
            // let in, and the scenery is never said to be ready
            play.join(client(1), LineQuality::GOOD)
        };
        play.run(1.0);
        let later = play.enter(1, LineQuality::GOOD);
        let player = play.player(later);
        play.run(10.0);
        assert_eq!(play.session(first).stage(), ClientStage::Ended, "plays: {plays}");
        assert_eq!(play.session(later).stage(), ClientStage::Playing);
        assert_eq!(play.player(later), player, "never sent out meanwhile");
        assert_eq!(play.net.host.players().len(), 2);
    }
}

#[test]
fn a_game_which_never_heard_that_it_was_replaced_does_not_push_the_later_one_out() {
    for plays in [false, true] {
        let mut play = Play::new(config(), trains(1, 1), 13);
        let first = if plays {
            play.enter(1, LineQuality::GOOD)
        } else {
            play.join(client(1), LineQuality::GOOD)
        };
        play.run(1.0);
        // nothing reaches it, the word that it is replaced neither
        play.net.clients[first].cut = true;
        let later = play.enter(1, LineQuality::GOOD);
        let player = play.player(later);
        // it has noticed the silence and tries to come back
        assert!(play.run_until(20.0, |play| play.session(first).stage()
            == ClientStage::Reconnecting));
        play.net.clients[first].cut = false;
        for _ in 0..30 {
            play.run(1.0);
            assert_eq!(
                play.session(later).stage(),
                ClientStage::Playing,
                "plays: {plays}"
            );
        }
        assert_eq!(play.session(first).stage(), ClientStage::Ended);
        assert_eq!(play.player(later), player);
        // the later one comes back by itself when its own line breaks
        play.net.clients[later].cut = true;
        assert!(play.run_until(20.0, |play| play.session(later).stage()
            == ClientStage::Reconnecting));
        play.net.clients[later].cut = false;
        assert!(play.run_until(20.0, |play| play.session(later).stage() == ClientStage::Playing));
        assert_eq!(play.player(later), player);
    }
}

#[test]
fn a_game_begun_anew_takes_the_old_place() {
    let mut play = Play::new(config(), trains(2, 1), 11);
    let one = play.enter(1, LineQuality::GOOD);
    play.take(one, 0);
    let player = play.player(one);
    // the game has crashed, the line hangs, and the same player is there again
    play.net.clients[one].cut = true;
    let again = play.enter(1, LineQuality::GOOD);
    assert!(play.run_until(3.0, |play| play.games[again].vehicles.len() == 1));
    assert_eq!(play.player(again), player);
    assert_eq!(play.net.host.players().len(), 2);
}

/// What happened in it, so that nobody takes a mess without any mess for a proof.
#[derive(Debug, Default)]
struct MessCount {
    moved: usize,
    coupled: usize,
    lost: usize,
    ended: usize,
    without_state: usize,
}

/// Four players on bad lines do whatever comes to their minds, and lose their connections. In the end all machines agree.
fn mess(seed: u64) -> MessCount {
    let mut play = Play::new(
        HostConfig {
            role: Role::Moderator,
            kept_for: 20.0,
            ..config()
        },
        trains(6, 2),
        seed,
    );
    let mut rng = Rng::named(seed, "mess");
    // near together, so that everything can be coupled to everything
    for (place, _) in play.host.vehicles.values_mut() {
        *place *= 0.05;
    }
    let clients: Vec<usize> = (1..=4)
        .map(|number| play.enter(number, LineQuality::BAD))
        .collect();
    let ends = [End::Front, End::Rear];
    for _ in 0..12_000 {
        play.step();
        if rng.unit() > 0.04 {
            continue;
        }
        let index = clients[(rng.unit() * 4.0) as usize];
        let any = |rng: &mut Rng| (rng.unit() * 12.0) as u32;
        let (a, b) = (any(&mut rng), any(&mut rng));
        let (end, other_end) = (
            ends[(rng.unit() * 2.0) as usize],
            ends[(rng.unit() * 2.0) as usize],
        );
        match (rng.unit() * 9.0) as u32 {
            0 | 1 => {
                play.session(index).take_train(VehicleId(a));
            }
            2 => play.leave(index, LeaveMode::ToComputer),
            3 | 4 => {
                play.session(index).change(joined(a, end, b, other_end));
            }
            5 => {
                play.session(index).change(parted(a, end));
            }
            6 => {
                play.session(index).open_train(rng.unit() < 0.7);
            }
            7 => {
                let to = PlayerId((rng.unit() * 5.0) as u16);
                play.session(index).offer_train(Some(to));
            }
            _ if rng.unit() < 0.2 => play.net.clients[index].cut ^= true,
            _ => {
                play.net.host.publish(if rng.unit() < 0.5 {
                    parted(a, end)
                } else {
                    joined(a, end, b, other_end)
                });
            }
        }
    }
    for client in &mut play.net.clients {
        client.cut = false;
    }
    play.run(60.0);
    let host = &play.net.host;
    assert_eq!(host.dropped_events(), 0);
    let mut count = MessCount {
        without_state: play.empty_states,
        ..MessCount::default()
    };
    for event in &play.host_log {
        match event {
            HostEvent::TrainMoved { .. } => count.moved += 1,
            HostEvent::Changed {
                change: WorldChange::Coupling(_),
                ..
            } => count.coupled += 1,
            HostEvent::PlayerLost { .. } => count.lost += 1,
            _ => {}
        }
    }
    let consists: Vec<_> = host.fleet().iter().cloned().collect();
    let mut simulated: Vec<VehicleId> = play.host.vehicles.keys().copied().collect();
    for index in &clients {
        let session = &play.net.clients[*index].session;
        if session.stage() == ClientStage::Ended {
            // the place wasn't kept for so long
            count.ended += 1;
            continue;
        }
        assert_eq!(session.stage(), ClientStage::Playing, "seed {seed}");
        assert_eq!(
            session.fleet().iter().cloned().collect::<Vec<_>>(),
            consists,
            "seed {seed}"
        );
        assert_eq!(session.seats(), host.seats(), "seed {seed}");
        for vehicle in play.games[*index].vehicles.keys() {
            assert!(session.is_own(*vehicle), "seed {seed}: {vehicle:?} of {index}");
            simulated.push(*vehicle);
        }
    }
    simulated.sort();
    assert_eq!(
        simulated,
        (0..12).map(VehicleId).collect::<Vec<_>>(),
        "seed {seed}"
    );
    count
}

fn messes(seeds: std::ops::Range<u64>) {
    let count = seeds.map(mess).fold(MessCount::default(), |all, one| MessCount {
        moved: all.moved + one.moved,
        coupled: all.coupled + one.coupled,
        lost: all.lost + one.lost,
        ended: all.ended + one.ended,
        without_state: all.without_state + one.without_state,
    });
    println!("{count:?}");
    assert!(
        count.moved > 50 && count.coupled > 10 && count.lost > 5,
        "{count:?}"
    );
}

#[test]
fn whatever_players_do_the_machines_agree_1() {
    messes(0..6);
}

#[test]
fn whatever_players_do_the_machines_agree_2() {
    messes(6..12);
}

#[test]
#[ignore = "takes a minute"]
fn whatever_players_do_the_machines_agree_long() {
    messes(100..300);
}

/// The same game joins twice: the first of the two is let in and still loads. Coming anew it has to ask again, by its name.
#[test]
fn who_comes_back_before_the_world_was_there_is_asked_about_again() {
    let mut play = Play::new(
        HostConfig {
            ask: true,
            ..config()
        },
        trains(1, 1),
        10,
    );
    let first = play.net.join(client(1), LineQuality::GOOD);
    let asked = |play: &mut Play| {
        for _ in 0..200 {
            play.net.step(0.01);
            while let Some(event) = play.net.host.next_event() {
                if let HostEvent::JoinRequested(request) = event {
                    return Some(request);
                }
            }
        }
        None
    };
    let request = asked(&mut play).expect("the host is asked");
    assert!(play.net.host.answer_join(request.request, true));
    for _ in 0..50 {
        play.net.step(0.01);
    }
    // let in, and the scenery is never said to be ready
    assert_eq!(play.net.clients[first].session.stage(), ClientStage::Loading);
    let second = play.net.join(client(1), LineQuality::GOOD);
    let again = asked(&mut play).expect("the host is asked once more");
    assert_eq!((&*again.name, again.identity), ("P1", request.identity));
    assert_eq!(play.net.clients[second].session.stage(), ClientStage::Asking);
    let others = |play: &Play| {
        play.net
            .host
            .players()
            .iter()
            .filter(|player| player.id != HOST)
            .count()
    };
    assert_eq!(others(&play), 0, "nobody is in before the answer");
    assert!(play.net.host.answer_join(again.request, true));
    let players = play.net.host.players();
    let back = players
        .iter()
        .find(|player| player.id != HOST)
        .expect("they are in");
    assert_eq!(&*back.name, "P1");
    assert_eq!(play.net.host.identity(back.id), Some(request.identity));
    assert_eq!(play.net.host.identity(HOST), None);
}
