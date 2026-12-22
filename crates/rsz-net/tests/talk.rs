// SPDX-License-Identifier: MPL-2.0
//! Chat, radio and voices, people who walk and ride, and controls which are worked from outside.

mod common;

use common::*;
use rsz_core::glam::DVec3;
use rsz_core::{Frame, PlayerId, VehicleId, WalkerId};
use rsz_net::bounded::Bytes;
use rsz_net::client::ClientEvent;
use rsz_net::crew::HOST;
use rsz_net::host::HostEvent;
use rsz_net::message::*;
use rsz_net::packet::{Voice, VoiceWay, WalkerMotion};
use rsz_net::radio::{Playback, RadioKind, RadioSet, VoiceBuffer};
use rsz_net::roles::Role;
use rsz_net::session::walker_of;
use rsz_net::virtual_net::LineQuality;

fn walker(time: f64, frame: Frame, x: f64) -> WalkerMotion {
    WalkerMotion {
        walker: WalkerId(0),
        time,
        frame,
        position: DVec3::new(x, 0.0, 0.0),
        yaw: 0.0,
        pitch: 0.0,
        posture: 0,
        action: 0,
    }
}

fn stand(play: &mut Play, index: usize, frame: Frame, x: f64) {
    let time = play.session(index).world_time();
    assert!(play.session(index).report_walker(walker(time, frame, x)));
}

fn voice(way: VoiceWay, number: u16, last: bool) -> Voice {
    Voice {
        from: PlayerId(0),
        way,
        distance: 0,
        talk: 1,
        number,
        last,
        data: Bytes::new(vec![number as u8; 60]).unwrap(),
    }
}

fn lines(play: &Play, index: usize) -> Vec<String> {
    play.logs[index]
        .iter()
        .filter_map(|event| match event {
            ClientEvent::Chat { text, .. } => Some(text.to_string()),
            _ => None,
        })
        .collect()
}

const ON: RadioSet = RadioSet {
    on: true,
    kind: RadioKind::Cab,
    channel: 3,
};

#[test]
fn everybody_hears_what_they_should() {
    // trains at 0, 100 and 200 m; the last one is far away then
    let mut play = Play::new(config(), trains(3, 1), 1);
    let (one, two, three) = (
        play.enter(1, LineQuality::GOOD),
        play.enter(2, LineQuality::GOOD),
        play.enter(3, LineQuality::GOOD),
    );
    for (index, train) in [(one, 0), (two, 1), (three, 2)] {
        play.take(index, train);
        play.session(index).set_radio(ON);
    }
    play.set_speed(Some(three), 2, 150.0);
    play.run(100.0);
    play.set_speed(Some(three), 2, 0.0);
    play.run(2.0);
    play.session(one).say(ChatScope::Everybody, "to all");
    play.session(one).say(ChatScope::Radio, "by radio");
    play.session(one).say(ChatScope::Crew, "to the crew");
    play.session(one)
        .say(ChatScope::Near, "\u{202e} to those near \n");
    play.run(1.0);
    assert_eq!(
        lines(&play, one),
        ["to all", "by radio", "to the crew", "to those near"]
    );
    assert_eq!(lines(&play, two), ["to all", "by radio"]);
    assert_eq!(lines(&play, three), ["to all"]);
    // radio-stop: 15 km is too far
    assert!(play.session(one).send_radio_signal(RadioSignal::Stop));
    play.run(1.0);
    let stop = |play: &Play, index: usize| {
        play.last(index, |event| match event {
            ClientEvent::RadioSignal {
                channel,
                distance,
                signal: RadioSignal::Stop,
                ..
            } => Some((*channel, *distance)),
            _ => None,
        })
    };
    assert_eq!(stop(&play, two), Some((3, 100)));
    assert_eq!(stop(&play, three), None);
    let told = play.host_log.iter().any(|event| {
        matches!(event, HostEvent::RadioSignal { signal: RadioSignal::Stop, place: Some(place), .. }
            if place.x.abs() < 0.1)
    });
    assert!(told);
    // on another channel nothing is heard
    play.session(two).set_radio(RadioSet { channel: 4, ..ON });
    play.run(0.5);
    play.session(one)
        .speak(voice(VoiceWay::Radio { channel: 3 }, 0, true));
    play.run(0.5);
    assert!(play.session(two).next_voice().is_none());
    // a set at a station is only for those who work there
    play.session(two).set_radio(RadioSet {
        on: true,
        kind: RadioKind::Station,
        channel: 3,
    });
    play.run(0.5);
    play.session(one)
        .speak(voice(VoiceWay::Radio { channel: 3 }, 1, true));
    play.run(0.5);
    assert!(play.session(two).next_voice().is_none());
    let dispatcher = play.player(three);
    play.net.host.set_role(dispatcher, Role::Dispatcher);
    play.run(0.1);
    play.session(three).set_radio(RadioSet {
        on: true,
        kind: RadioKind::Station,
        channel: 3,
    });
    play.run(0.5);
    // a mast reaches 25 km, both ways
    play.session(one)
        .speak(voice(VoiceWay::Radio { channel: 3 }, 2, true));
    play.run(0.5);
    let heard = play.session(three).next_voice().unwrap();
    assert_eq!(heard.from, play.player(one));
    assert!((14_000..16_000).contains(&heard.distance), "{}", heard.distance);
}

#[test]
fn a_voice_comes_in_order_over_a_bad_line() {
    let mut play = Play::new(config(), trains(2, 1), 2);
    let (one, two) = (play.enter(1, LineQuality::BAD), play.enter(2, LineQuality::BAD));
    for (index, train) in [(one, 0), (two, 1)] {
        play.take(index, train);
        play.session(index).set_radio(ON);
    }
    play.run(1.0);
    let mut buffer = VoiceBuffer::new(0.02, 0.15);
    let (mut numbers, mut missing, mut ended) = (Vec::new(), 0, false);
    let from = play.player(one);
    for step in 0..800_u16 {
        if step % 2 == 0 && step < 600 {
            play.session(one)
                .speak(voice(VoiceWay::Radio { channel: 3 }, step / 2, step == 598));
        }
        play.step();
        let now = play.net.now;
        while let Some(voice) = play.session(two).next_voice() {
            assert_eq!(voice.distance, 100);
            buffer.add(voice, now);
        }
        loop {
            match buffer.next(from, now) {
                Playback::Wait => break,
                Playback::Frame(voice) => numbers.push(voice.number),
                Playback::Missing => missing += 1,
                Playback::End => {
                    ended = true;
                    break;
                }
            }
        }
    }
    assert!(numbers.is_sorted_by(|a, b| a < b));
    // each frame has two bad ways before it
    assert!(
        numbers.len() > 220 && missing < 80,
        "{} played, {missing} missing",
        numbers.len()
    );
    assert!(ended || numbers.last() == Some(&299));
}

#[test]
fn people_ride_along() {
    let mut play = Play::new(config(), trains(2, 2), 3);
    let (one, two) = (play.enter(1, LineQuality::BAD), play.enter(2, LineQuality::BAD));
    play.set_speed(None, 0, 10.0);
    for step in 0..300 {
        stand(
            &mut play,
            one,
            Frame::Vehicle(VehicleId(1)),
            f64::from(step) * 0.01,
        );
        play.step();
    }
    play.run(1.0);
    let person = walker_of(play.player(one));
    let shown = play.session(two).replicas().walker(person).unwrap();
    // in the vehicle, wherever that is by now
    assert_eq!(shown.frame, Frame::Vehicle(VehicleId(1)));
    assert!((shown.position.x - 2.99).abs() < 0.02, "{}", shown.position.x);
    assert!(play.net.host.replicas().walker(person).is_some());
    // whoever is aboard may use what is there for everybody, and nothing else
    let door = Operation {
        vehicle: VehicleId(1),
        place: ControlPlace::Saloon,
        control: 3,
        value: 1.0,
        hold: Hold::Once,
    };
    assert!(play.session(one).operate(door));
    assert!(play.session(one).operate(Operation {
        place: ControlPlace::Door,
        ..door
    }));
    assert!(play.session(two).operate(door));
    play.run(1.0);
    let worked: Vec<_> = play
        .host_log
        .iter()
        .filter_map(|event| match event {
            HostEvent::Operate { by, operation } => Some((*by, *operation)),
            _ => None,
        })
        .collect();
    assert_eq!(worked, [(play.player(one), door)]);
    let conductor = play.player(one);
    play.net.host.set_role(conductor, Role::Conductor);
    play.run(0.2);
    play.session(one).operate(Operation {
        place: ControlPlace::Door,
        ..door
    });
    play.run(1.0);
    assert!(play.host_log.iter().any(|event| {
        matches!(event, HostEvent::Operate { operation, .. } if operation.place == ControlPlace::Door)
    }));
    // whoever is gone isn't shown any more
    play.session(one).leave();
    play.run(1.0);
    assert!(play.session(two).replicas().walker(person).is_none());
    // the host has people of its own
    let time = play.net.host.world_time();
    let passenger = WalkerMotion {
        walker: WalkerId(70_000),
        ..walker(time, Frame::World, 5.0)
    };
    assert!(play.net.host.report_walker(passenger));
    assert!(!play.net.host.report_walker(WalkerMotion {
        walker: WalkerId(2),
        ..passenger
    }));
    play.run(1.0);
    assert!(play.session(two).replicas().walker(WalkerId(70_000)).is_some());
}

#[test]
fn the_hosts_player_is_one_of_them() {
    let mut play = Play::new(config(), trains(2, 1), 4);
    let one = play.enter(1, LineQuality::GOOD);
    let host = &mut play.net.host;
    host.take_train(VehicleId(0));
    host.set_radio(ON);
    host.say(ChatScope::Everybody, "welcome");
    play.run(0.5);
    assert!(play.host_log.contains(&HostEvent::SeatAnswer {
        vehicle: VehicleId(0),
        result: TakeResult::Granted
    }));
    assert_eq!(lines(&play, one), ["welcome"]);
    play.session(one).take_train(VehicleId(0));
    play.run(0.5);
    let taken = ClientEvent::SeatAnswer {
        vehicle: VehicleId(0),
        result: TakeResult::Taken,
    };
    assert!(play.logs[one].contains(&taken));
    // the host gives the train to the player, and gets it back
    let player = play.player(one);
    play.net.host.offer_train(Some(player));
    play.run(0.5);
    play.take(one, 0);
    assert_eq!(play.net.host.simulator(VehicleId(0)), player);
    play.session(one).offer_train(Some(HOST));
    play.run(0.5);
    assert!(play.host_log.contains(&HostEvent::Offered {
        vehicle: VehicleId(0),
        by: player
    }));
    play.net.host.take_train(VehicleId(0));
    play.run(0.5);
    assert_eq!(play.net.host.simulator(VehicleId(0)), HOST);
    assert!(play.host.vehicles.contains_key(&VehicleId(0)) && play.games[one].vehicles.is_empty());
    // they talk
    play.session(one).set_radio(RadioSet {
        kind: RadioKind::Cab,
        ..ON
    });
    play.run(0.2);
    play.session(one)
        .speak(voice(VoiceWay::Radio { channel: 3 }, 0, true));
    play.run(0.2);
    assert_eq!(play.net.host.next_voice().unwrap().from, player);
    play.net
        .host
        .speak(voice(VoiceWay::Radio { channel: 3 }, 0, true));
    play.run(0.2);
    assert_eq!(play.session(one).next_voice().unwrap().from, HOST);
}

#[test]
fn the_time_is_the_same_everywhere() {
    let mut play = Play::new(config(), trains(1, 1), 5);
    let (one, two) = (play.enter(1, LineQuality::BAD), play.enter(2, LineQuality::GOOD));
    play.run(20.0);
    let differs = |play: &mut Play, index: usize| {
        let host = play.net.host.world_time();
        (play.session(index).world_time() - host).abs()
    };
    assert!(differs(&mut play, one) < 0.03 && differs(&mut play, two) < 0.003);
    play.net.host.set_clock(10.0, false, Some(1_000_000));
    play.run(10.0);
    assert!(differs(&mut play, one) < 0.3);
    let (own, there) = (play.net.host.world_clock(), play.session(one).world_clock());
    assert_eq!(own, there);
    let time = play.net.host.time();
    assert!((own.calendar_at(time) - 1_100_000).abs() < 1000);
    play.net.host.set_clock(10.0, true, None);
    play.run(1.0);
    let stands = play.session(two).world_time();
    play.run(5.0);
    assert_eq!(play.session(two).world_time(), stands);
    assert_eq!(play.net.host.world_time(), stands);
    // the weather goes with it
    let weather = Weather {
        clouds: 0.5,
        visibility: 300.0,
        ..Weather::default()
    };
    assert!(play.net.host.publish(WorldChange::Weather(weather)));
    assert!(!play.net.host.publish(WorldChange::Weather(Weather {
        clouds: f32::NAN,
        ..weather
    })));
    play.run(1.0);
    assert_eq!(play.session(one).weather(), weather);
}
