// SPDX-License-Identifier: MPL-2.0
//! Trains of two players which run into each other or are coupled, drivers who fall silent, and people in a pause.

mod common;

use common::*;
use rsz_core::glam::DVec3;
use rsz_core::{End, Frame, VehicleId, WalkerId};
use rsz_net::client::{ClientEvent, ClientStage};
use rsz_net::contact::{Contact, Ends, Struck, Verdict};
use rsz_net::crew::HOST;
use rsz_net::fleet::Coupling;
use rsz_net::host::{HostConfig, HostEvent};
use rsz_net::message::*;
use rsz_net::packet::WalkerMotion;
use rsz_net::session::walker_of;
use rsz_net::virtual_net::LineQuality;

/// 150 ms each way and more, and five of a hundred are lost.
const FAR: LineQuality = LineQuality {
    delay: 0.15,
    jitter: 0.03,
    loss: 0.05,
    doubled: 0.01,
    rate: 1e6,
};

/// Looks whether the train of one machine touches the other one as it's seen there: `back` stands before `front`. All vehicles of a
/// train are at one place in these tests, and 40 m is where they touch.
fn touch(play: &mut Play, own: Option<usize>, back: u32, front: u32, has_back: bool) {
    let (mine, theirs) = if has_back { (back, front) } else { (front, back) };
    let (game, replicas) = match own {
        None => (&play.host, play.net.host.replicas()),
        Some(index) => (&play.games[index], play.net.clients[index].session.replicas()),
    };
    let Some((place, speed)) = game.vehicles.get(&VehicleId(mine)).copied() else {
        return;
    };
    let Some(shown) = replicas.train(VehicleId(theirs)) else {
        return;
    };
    let sign = if has_back { 1.0 } else { -1.0 };
    let (gap, closing) = (
        sign * (shown.travelled - place) - 40.0,
        sign * (speed - shown.speed),
    );
    if gap > 0.0 || closing <= 0.05 {
        return;
    }
    let members = 2.0;
    let mut contact = Contact {
        ends: Ends {
            vehicle: VehicleId(back),
            end: End::Front,
            other: VehicleId(front + 1),
            other_end: End::Rear,
        },
        time: 0.0,
        closing,
        mass: MASS * members,
        other_mass: MASS * members,
        felt: 0.0,
    };
    if !has_back {
        contact.ends = contact.ends.turned();
    }
    contact.felt = contact.plain_impulse();
    let struck = Struck {
        vehicle: contact.ends.vehicle,
        end: contact.ends.end,
        left: contact.felt,
    };
    match own {
        None => {
            contact.time = play.net.host.world_time();
            if play.net.host.report_contact(contact) {
                push(&mut play.host, &struck, play.net.host.fleet());
            }
        }
        Some(index) => {
            let session = &mut play.net.clients[index].session;
            contact.time = session.world_time();
            if session.report_contact(contact) {
                push(&mut play.games[index], &struck, session.fleet());
            }
        }
    }
}

fn verdicts(play: &Play, index: usize) -> Vec<Verdict> {
    play.logs[index]
        .iter()
        .filter_map(|event| match event {
            ClientEvent::Struck { verdict, .. } => Some(*verdict),
            _ => None,
        })
        .collect()
}

fn speeds(play: &Play, holders: [(Option<usize>, u32); 2]) -> [f64; 2] {
    holders.map(|(own, train)| {
        let game = own.map_or(&play.host, |index| &play.games[index]);
        game.vehicles[&VehicleId(train)].1
    })
}

/// Two trains go at each other, or one at the other; each belongs to a player or to the host. Returns the verdicts and the speeds after
/// it, and how far they went into each other in truth.
fn meet(collisions: bool, with_host: bool, speed: (f64, f64)) -> (Vec<Verdict>, [f64; 2], f64) {
    // trains of two vehicles at 0 and at 200 m
    let own = HostConfig {
        collisions,
        ..config()
    };
    let mut play = Play::new(own, trains(2, 2), 11);
    let one = play.enter(1, FAR);
    let two = play.enter(2, FAR);
    let viewer = play.enter(3, FAR);
    play.take(one, 0);
    if !with_host {
        play.take(two, 2);
    }
    let front = (!with_host).then_some(two);
    play.set_speed(Some(one), 0, speed.0);
    play.set_speed(front, 2, speed.1);
    let mut deepest = 0.0_f64;
    for _ in 0..3000 {
        play.step();
        touch(&mut play, Some(one), 0, 2, true);
        touch(&mut play, front, 0, 2, false);
        let other = front.map_or(&play.host, |index| &play.games[index]);
        let gap = other.vehicles[&VehicleId(2)].0 - play.games[one].vehicles[&VehicleId(0)].0 - 40.0;
        deepest = deepest.max(-gap);
    }
    // whoever only looks on hears of it too
    let seen = verdicts(&play, viewer);
    assert_eq!(
        seen,
        verdicts(&play, one)
            .into_iter()
            .filter(|one| one.number > 0)
            .collect::<Vec<_>>()
    );
    let after = speeds(&play, [(Some(one), 0), (front, 2)]);
    // and sees them where they are
    for (train, speed) in [(0, after[0]), (2, after[1])] {
        let shown = play.session(viewer).replicas().train(VehicleId(train)).unwrap();
        assert!((shown.speed - speed).abs() < 0.3, "{} {speed}", shown.speed);
    }
    (seen, after, deepest)
}

#[test]
fn two_drivers_hit_each_other_once_and_equally() {
    for (with_host, speed) in [(false, (12.0, 0.0)), (false, (8.0, -7.0)), (true, (10.0, 0.0))] {
        let (verdicts, after, deepest) = meet(true, with_host, speed);
        println!("{speed:?}: {after:?}, {deepest:.2} m deep, {verdicts:?}");
        assert_eq!(verdicts.len(), 1, "{verdicts:?}");
        // the momentum is what it was, to the last bit or so, whoever felt what and when
        assert!(
            (after[0] + after[1] - speed.0 - speed.1).abs() < 1e-9,
            "{after:?}"
        );
        // and they go apart by a fifth of what they came together with
        let closing = verdicts[0].closing;
        assert!((closing - (speed.0 - speed.1)).abs() < 0.5, "{closing}");
        assert!((after[1] - after[0] - 0.2 * closing).abs() < 0.6, "{after:?}");
        // while the news is on its way
        assert!(deepest < 0.45 * (speed.0 - speed.1), "{deepest}");
    }
}

#[test]
fn without_collisions_they_go_through_each_other() {
    let (verdicts, after, deepest) = meet(false, false, (12.0, 0.0));
    assert!(verdicts.is_empty() && after == [12.0, 0.0] && deepest > 100.0);
}

#[test]
fn a_hit_out_of_the_blue_is_none() {
    let mut play = Play::new(config(), trains(4, 2), 12);
    let (one, two) = (play.enter(1, LineQuality::GOOD), play.enter(2, LineQuality::GOOD));
    play.take(one, 0);
    play.take(two, 6);
    play.run(1.0);
    let hit = |vehicle: u32, other: u32| Contact {
        ends: Ends {
            vehicle: VehicleId(vehicle),
            end: End::Front,
            other: VehicleId(other),
            other_end: End::Rear,
        },
        time: 1.0,
        closing: 300.0,
        mass: 1e7,
        other_mass: 1e7,
        felt: 5e5,
    };
    // 600 m away
    let far = hit(0, 7);
    assert!(play.session(one).report_contact(far));
    assert!(!play.session(one).report_contact(far));
    play.run(1.0);
    let struck = play.last(one, |event| match event {
        ClientEvent::Struck { verdict, own } => Some((*verdict, *own)),
        _ => None,
    });
    // what was felt is taken back
    let (verdict, own) = struck.unwrap();
    assert_eq!((verdict.impulse, verdict.number), (0.0, 0));
    assert_eq!(own.unwrap().left, -5e5);
    assert!(verdicts(&play, two).is_empty());
    // near enough, but nobody goes at 300 m/s here; and the game of the host has the last word
    play.host
        .vehicles
        .values_mut()
        .for_each(|vehicle| vehicle.0 = 60.0);
    play.set_speed(Some(one), 0, 0.0);
    play.run(1.0);
    assert!(play.session(one).report_contact(hit(0, 3)));
    for _ in 0..100 {
        play.net.step(0.01);
        while let Some(event) = play.net.host.next_event() {
            if let HostEvent::Contact { number, contact, .. } = &event {
                assert!(contact.closing <= 5.0);
                assert!(play.net.host.decide_contact(*number, 1234.0));
                assert!(!play.net.host.decide_contact(*number, 99.0));
            }
            play.host_log.push(event);
        }
    }
    let own = play.host_log.iter().find_map(|event| match event {
        HostEvent::Struck { own, .. } => *own,
        _ => None,
    });
    assert_eq!(
        own,
        Some(Struck {
            vehicle: VehicleId(3),
            end: End::Rear,
            left: 1234.0
        })
    );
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

#[test]
fn a_driver_is_asked_before_somebody_couples_on() {
    let mut play = Play::new(config(), trains(2, 2), 13);
    let (one, two, viewer) = (play.enter(1, FAR), play.enter(2, FAR), play.enter(3, FAR));
    play.host
        .vehicles
        .values_mut()
        .for_each(|vehicle| vehicle.0 *= 0.2);
    play.run(1.0);
    play.take(one, 0);
    play.take(two, 2);
    let couple = joined(0, End::Front, 3, End::Rear);
    play.session(one).change(couple.clone());
    play.run(1.5);
    // it isn't so, and the other one hears of the wish
    assert_eq!(play.net.host.fleet().members(VehicleId(0)).len(), 2);
    let by = play.player(one);
    let asked = ClientEvent::CouplingAsked {
        by,
        vehicle: VehicleId(0),
        other: VehicleId(3),
    };
    assert!(play.logs[two].contains(&asked));
    assert!(
        play.last(one, |event| match event {
            ClientEvent::Changed {
                by: HOST,
                change: WorldChange::Coupling(CouplingChange::Parted { .. }),
            } => Some(()),
            _ => None,
        })
        .is_some()
    );
    play.session(two).allow_coupling(Some(by));
    play.run(1.0);
    play.session(one).change(couple);
    // until the state is over the other half of the train is at nobody's, and goes on as it did
    let mut without = 0.0;
    for _ in 0..300 {
        play.step();
        if play.games[one].vehicles.len() < 4 {
            without += 0.01;
        }
        assert!(play.session(viewer).replicas().train(VehicleId(0)).is_some());
    }
    assert!(play.games[one].vehicles.len() == 4 && play.games[two].vehicles.is_empty());
    println!("coupled: the state of the other half came after {without:.2} s");
    assert!(without < 1.2, "{without}");
    for index in [one, two, viewer] {
        assert_eq!(play.session(index).fleet().members(VehicleId(0)).len(), 4);
        assert_eq!(play.session(index).simulator(VehicleId(3)), by);
    }
    // apart again it was for once
    play.session(one)
        .change(WorldChange::Coupling(CouplingChange::Parted {
            vehicle: VehicleId(0),
            end: End::Front,
            broken: false,
        }));
    play.run(2.0);
    assert_eq!(play.games[two].vehicles.len(), 2);
    play.session(one).change(joined(0, End::Front, 3, End::Rear));
    play.run(2.0);
    assert_eq!(play.net.host.fleet().members(VehicleId(0)).len(), 2);
}

fn falters(play: &Play) -> usize {
    play.host_log
        .iter()
        .filter(|event| matches!(event, HostEvent::PlayerFalters { .. }))
        .count()
}

#[test]
fn a_bad_line_is_no_reason_to_take_a_train() {
    // whatever the line loses
    for seed in 14..22 {
        drive_on_an_awful_line(seed);
    }
}

fn drive_on_an_awful_line(seed: u64) {
    // a quarter of an hour of a line on which every fifth packet is lost, with gaps of five seconds
    let awful = LineQuality {
        loss: 0.2,
        jitter: 0.2,
        ..FAR
    };
    let mut play = Play::new(config(), trains(2, 1), seed);
    let one = play.enter(1, awful);
    play.take(one, 0);
    play.set_speed(Some(one), 0, 20.0);
    for minute in 0..15 {
        play.run(55.0);
        play.net.clients[one].cut = true;
        play.run(5.0);
        // the others see that something is wrong
        let presence = play.net.host.players().last().unwrap().presence;
        assert_eq!(presence, Presence::Faltering, "{minute}");
        play.net.clients[one].cut = false;
        play.run(1.0);
        assert_eq!(
            play.net.host.players().last().unwrap().presence,
            Presence::Playing
        );
    }
    // standing at a platform it's the same
    play.set_speed(Some(one), 0, 0.0);
    play.run(300.0);
    play.net.host.set_clock(1.0, true, None);
    play.run(60.0);
    play.net.host.set_clock(1.0, false, None);
    play.run(60.0);
    assert_eq!(falters(&play), 0, "line {seed}");
    assert_eq!(play.net.host.simulator(VehicleId(0)), play.player(one));
}

#[test]
fn a_silent_driver_is_noticed_and_drives_on() {
    let mut play = Play::new(config(), trains(2, 2), 15);
    let (one, viewer) = (play.enter(1, FAR), play.enter(2, FAR));
    play.take(one, 0);
    play.host.braking = 0.5;
    play.set_speed(Some(one), 0, 20.0);
    play.run(20.0);
    let player = play.player(one);
    play.net.clients[one].cut = true;
    let start = play.net.now;
    assert!(play.run_until(15.0, |play| play.net.host.simulator(VehicleId(0)) == HOST));
    let noticed = play.net.now - start;
    println!("a silent driver was noticed after {noticed:.1} s");
    assert!((5.5..6.7).contains(&noticed), "{noticed}");
    play.run(4.0);
    assert!(play.host.vehicles[&VehicleId(0)].1 < 19.0);
    // the line is back before it's given up: the driver never stopped driving
    let truth = play.games[one].vehicles[&VehicleId(0)].0;
    play.net.clients[one].cut = false;
    assert!(play.run_until(3.0, |play| play.net.host.simulator(VehicleId(0)) == player));
    play.run(3.0);
    let (place, speed) = play.games[one].vehicles[&VehicleId(0)];
    let passed = play.net.now - start - noticed - 4.0;
    assert!((place - truth - 20.0 * passed).abs() < 3.0, "{place} {truth}");
    assert_eq!(speed, 20.0);
    println!("the train was back {:.2} s after the line", passed - 3.0);
    assert!(!play.logs[one].contains(&ClientEvent::ConnectionLost));
    assert!(!play.host.vehicles.contains_key(&VehicleId(0)));
    let shown = play.session(viewer).replicas().train(VehicleId(0)).unwrap();
    assert!((shown.travelled + 20.0 * shown.delay - place).abs() < 3.0);
    assert_eq!(play.net.host.players()[1].presence, Presence::Playing);
    // a train which has just leapt is watched, but it isn't refused
    play.run(15.0);
    assert_eq!(falters(&play), 1);
}

#[test]
fn a_game_which_hangs_loses_the_train_for_a_while() {
    let mut play = Play::new(config(), trains(2, 1), 16);
    let one = play.enter(1, LineQuality::GOOD);
    play.take(one, 0);
    play.set_speed(Some(one), 0, 10.0);
    play.run(5.0);
    play.hanging = vec![one];
    play.run(7.0);
    assert_eq!(falters(&play), 0);
    play.run(3.0);
    // the line lives, but nobody drives
    assert_eq!(play.net.host.simulator(VehicleId(0)), HOST);
    assert_eq!(play.session(one).stage(), ClientStage::Playing);
    play.run(20.0);
    assert_eq!(play.net.host.simulator(VehicleId(0)), HOST);
    play.hanging.clear();
    play.run(1.0);
    assert_eq!(play.net.host.simulator(VehicleId(0)), play.player(one));
    assert_eq!(play.games[one].vehicles[&VehicleId(0)].1, 10.0);
    assert_eq!(falters(&play), 1);
}

#[test]
fn people_walk_while_the_world_stands() {
    let mut play = Play::new(config(), trains(1, 1), 17);
    let (one, two) = (play.enter(1, FAR), play.enter(2, FAR));
    let person = walker_of(play.player(one));
    let mut worst = 0.0_f64;
    play.net.host.set_clock(1.0, true, None);
    for step in 0..2000 {
        if step == 1000 {
            play.net.host.set_clock(30.0, false, None);
        }
        // 2 m/s
        let x = f64::from(step) * 0.02;
        let walker = WalkerMotion {
            walker: WalkerId(0),
            time: 0.0,
            frame: Frame::World,
            position: DVec3::new(x, 0.0, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            posture: 0,
            action: 0,
        };
        assert!(play.session(one).report_walker(walker));
        play.step();
        if step > 100 {
            let shown = play.session(two).replicas().walker(person).unwrap();
            // some tenths of a second ago
            worst = worst.max((x - shown.position.x - 1.0).abs());
            assert!(play.net.host.replicas().walker(person).is_some());
        }
    }
    assert!(worst < 1.0, "{worst}");
}
