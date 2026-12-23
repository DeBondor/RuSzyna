// SPDX-License-Identifier: MPL-2.0
//! The weather, the channels of other crates, the state for who joins, and orders of the map.

mod common;

use common::*;
use rsz_core::glam::DVec3;
use rsz_core::{EventId, Rng, TrackId, VehicleId};
use rsz_net::channel::{ChannelId, MAX_NOTE, MAX_PIECE, Senders};
use rsz_net::client::{ClientConfig, ClientEvent, ClientStage, Ended};
use rsz_net::crew::HOST;
use rsz_net::host::{HostConfig, HostEvent};
use rsz_net::message::*;
use rsz_net::roles::{Permission, Role};
use rsz_net::virtual_net::LineQuality;
use rsz_weather::{Command, Kind, Setup};
use rsz_wildlife::{Around, Change, Ground, Herds, Keeper, Points, Settings, Sky, Snapshot, Train};

#[test]
fn everybody_has_the_same_weather() {
    let setup = Setup {
        seed: 9,
        temperature: 2.0,
        ..Setup::default()
    };
    let mut play = Play::new(config(), trains(1, 1), 1).with_weather(setup);
    let (one, two) = (play.enter(1, LineQuality::BAD), play.enter(2, LineQuality::BAD));
    // not everybody makes the weather
    let preset = |kind, seconds| Command::Preset { kind, seconds };
    play.session(one)
        .change(WorldChange::Weather(preset(Some(Kind::Blizzard), 5.0)));
    play.run(1.0);
    assert!(
        play.last(one, |event| match event {
            ClientEvent::OrderRefused {
                why: OrderRefusal::NotAllowed,
                ..
            } => Some(()),
            _ => None,
        })
        .is_some()
    );
    let first = play.player(one);
    play.net.host.set_role(first, Role::Moderator);
    play.run(0.5);
    let mut rng = Rng::named(2, "commands");
    let mut late = Vec::new();
    for step in 0..60 {
        let kind = (rng.unit() < 0.5).then_some(Kind::Blizzard);
        let command = match step % 4 {
            0 => preset(kind, 3.0),
            1 => Command::Overcast(rng.range(0.0, 2.0) as f32),
            2 => Command::FogRange(rng.range(100.0, 9000.0) as f32),
            _ => Command::Temperature(rng.range(-9.0, 9.0) as f32),
        };
        if step % 3 == 0 {
            play.session(one).change(WorldChange::Weather(command));
        } else {
            assert!(play.net.host.publish(WorldChange::Weather(command)));
        }
        if step == 40 {
            // in a pause it changes as well
            play.net.host.set_clock(1.0, true, None);
        }
        if step == 45 {
            play.net.host.set_clock(4.0, false, None);
        }
        if step % 20 == 13 {
            late.push(play.join(client(10 + step as u8), LineQuality::BAD));
        }
        play.run(1.0);
    }
    play.run(3.0);
    // to the same step everywhere: the clocks differ by some milliseconds
    let last = play.host.weather.as_ref().unwrap().step() + 200;
    let state = |weather: &mut Option<rsz_net::WeatherKeeper>| {
        let weather = weather.as_mut().unwrap();
        weather.advance_to(last);
        assert!(weather.is_in_step());
        weather.state()
    };
    let right = state(&mut play.host.weather);
    assert_eq!(right.commands, 60);
    for index in late.into_iter().chain([one, two]) {
        assert_eq!(state(&mut play.games[index].weather), right, "{index}");
    }
}

/// The changes one after another, each with its length before it.
fn read(mut notes: &[u8], mut each: impl FnMut(&[u8])) {
    while let Some((length, rest)) = notes.split_first_chunk::<4>() {
        let (note, rest) = rest.split_at(u32::from_le_bytes(*length) as usize);
        each(note);
        notes = rest;
    }
}

#[test]
fn animals_are_the_same_for_all() {
    let mut play = Play::new(config(), trains(1, 1), 2);
    let early = play.enter(1, LineQuality::BAD);
    let points: Vec<DVec3> = (0..400).map(|i| DVec3::Z * f64::from(i) * 10.0).collect();
    let way = Points {
        points: &points,
        step: 10.0,
        plain: f64::INFINITY,
    };
    let land = |_: DVec3, _: f64| {
        Some(Ground {
            height: -0.3,
            water: false,
        })
    };
    let sky = Sky::default();
    let mut keeper = Keeper::new(7, Settings::default());
    let start = play.net.host.world_time();
    let (mut put, mut late) = (0, 0);
    for step in 0..6000 {
        let now = play.net.host.world_time();
        let place = DVec3::Z * 30.0 * (now - start);
        let train = Train::new(1, place, DVec3::Z, 30.0, &way);
        if step % 1500 == 10 && keeper.put(now, &train, step > 2000, 700.0, &land).is_ok() {
            put += 1;
        }
        keeper.update(
            now,
            0.01,
            &Around {
                trains: &[train],
                walkers: &[],
                land: &land,
                sky: &sky,
            },
        );
        for change in keeper.take_changes() {
            let bytes = postcard::to_stdvec(&change).unwrap();
            // in this test the notes of before are the state, too
            let mut note = (bytes.len() as u32).to_le_bytes().to_vec();
            note.extend(bytes);
            play.host
                .notes
                .entry(ChannelId::ANIMALS)
                .or_default()
                .extend(&note);
            assert!(play.net.host.tell(ChannelId::ANIMALS, note));
        }
        if step == 2100 {
            late = play.join(client(2), LineQuality::BAD);
        }
        play.step();
    }
    play.run(2.0);
    assert!(put >= 2);
    let right: Snapshot = keeper.herds().save();
    for index in [early, late] {
        let mut herds = Herds::new();
        read(&play.games[index].notes[&ChannelId::ANIMALS], |note| {
            herds.apply(&postcard::from_bytes::<Change>(note).unwrap());
        });
        assert_eq!(herds.save(), right);
    }
    assert!(postcard::to_stdvec(&right).unwrap().len() < MAX_NOTE);
}

#[test]
fn the_newest_of_the_cars_is_enough() {
    let mut play = Play::new(config(), trains(1, 1), 3);
    let bad = LineQuality {
        loss: 0.2,
        ..LineQuality::BAD
    };
    let one = play.enter(1, bad);
    play.session(one).set_view(Some(DVec3::ZERO));
    let mut two = 0;
    let car = |step: u32, key: u32| {
        let mut data = step.to_le_bytes().to_vec();
        data.extend([key as u8; 12]);
        data
    };
    for step in 0..1500_u32 {
        for key in 0..50 {
            let place = DVec3::new(f64::from(key) * 60.0, 0.0, 0.0);
            assert!(
                play.net
                    .host
                    .show(ChannelId::TRAFFIC, key, Some(place), car(step, key))
            );
        }
        if step == 700 {
            (0..10).for_each(|key| play.net.host.hide(ChannelId::TRAFFIC, 40 + key));
        }
        if step > 700 {
            (40..50).for_each(|key| play.net.host.hide(ChannelId::TRAFFIC, key));
        }
        if step == 900 {
            two = play.join(client(2), bad);
        }
        play.step();
    }
    play.run(5.0);
    for index in [one, two] {
        let shown = &play.games[index].shown;
        assert_eq!(shown.len(), 40);
        for ((_, key), data) in shown {
            assert_eq!(*data, car(1499, *key));
        }
    }
    // too much of anything
    let host = &mut play.net.host;
    assert!(!host.show(ChannelId::TRAFFIC, 1, None, vec![0; MAX_PIECE + 1]));
    assert!(!host.tell(ChannelId::TRAFFIC, vec![0; MAX_NOTE + 1]));
    assert!(!host.tell(ChannelId(99), vec![0]) && !host.show(ChannelId(99), 0, None, vec![0]));
}

#[test]
fn a_channel_has_its_version_and_its_senders() {
    let mut own = config();
    own.channels[1].senders = Senders::With(Permission::Events);
    own.channels[2].version = 7;
    own.channels[2].needed = false;
    let lenient = |number| {
        let mut config = client(number);
        config.channels[2].needed = false;
        config
    };
    let mut play = Play::new(own, trains(1, 1), 4);
    let strict = play.join(client(1), LineQuality::GOOD);
    let one = play.join(lenient(2), LineQuality::GOOD);
    play.run(1.0);
    // the traffic is spoken of otherwise there
    let ended = play.last(strict, |event| match event {
        ClientEvent::Ended(why) => Some(why.clone()),
        _ => None,
    });
    assert!(matches!(
        ended,
        Some(Ended::AnotherChannel {
            channel: ChannelId::TRAFFIC,
            ..
        })
    ));
    assert_eq!(play.session(one).stage(), ClientStage::Playing);
    assert!(play.session(one).speaks(ChannelId::SCRIPTS) && !play.session(one).speaks(ChannelId::TRAFFIC));
    play.net.host.tell(ChannelId::TRAFFIC, vec![1]);
    play.net.host.tell(ChannelId::SCRIPTS, vec![2]);
    let player = play.player(one);
    assert!(play.net.host.tell_player(player, ChannelId::SCRIPTS, vec![3]));
    // only who may
    assert!(play.session(one).tell(ChannelId::SCRIPTS, vec![4]));
    assert!(play.session(one).tell(ChannelId::ANIMALS, vec![5]));
    play.run(0.5);
    play.net.host.set_role(player, Role::Dispatcher);
    assert!(play.session(one).tell(ChannelId::SCRIPTS, vec![6]));
    assert!(play.session(one).tell(ChannelId::ANIMALS, vec![7]));
    assert!(!play.session(one).tell(ChannelId::TRAFFIC, vec![8]));
    play.run(0.5);
    let games = &play.games[one];
    assert_eq!(games.notes.get(&ChannelId::SCRIPTS), Some(&vec![2, 3]));
    assert!(!games.notes.contains_key(&ChannelId::TRAFFIC));
    let heard: Vec<_> = play
        .host_log
        .iter()
        .filter_map(|event| match event {
            HostEvent::Note { by, channel, data } => Some((*by, *channel, data.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(heard, [(player, ChannelId::SCRIPTS, vec![6])]);
}

#[test]
fn a_state_goes_on_where_the_line_broke() {
    let slow = LineQuality {
        rate: 200e3,
        ..LineQuality::GOOD
    };
    let mut play = Play::new(
        HostConfig {
            ask: true,
            ..config()
        },
        trains(4, 2),
        5,
    );
    let mut rng = Rng::named(1, "ballast");
    play.host.ballast = (0..2_000_000).map(|_| rng.next_u64() as u8).collect();
    let one = play.join(client(1), slow);
    play.run(0.5);
    assert!(play.net.host.answer_join(1, true));
    assert!(play.run_until(20.0, |play| {
        play.session(one)
            .progress()
            .is_some_and(|progress| progress.share() > 0.6)
    }));
    let before = play.net.traffic(one).0;
    assert!((1_100_000..1_600_000).contains(&before), "{before}");
    let player = play.player(one);
    play.net.clients[one].cut = true;
    play.run(20.0);
    assert_eq!(play.session(one).stage(), ClientStage::Reconnecting);
    // the world isn't the same any more: something at the beginning is longer, and a switch is set
    play.host.ballast.splice(100..100, [5; 33]);
    play.net.host.publish(WorldChange::Switch {
        track: TrackId(1),
        position: 1,
    });
    play.host.switches.insert(1, 1);
    play.net.clients[one].cut = false;
    // nobody is asked about them again, and they have their number
    assert!(play.run_until(10.0, |play| play.session(one).progress().is_some()));
    let known = play.session(one).progress().unwrap();
    assert!(known.known * 2 > known.total, "{known:?}");
    assert!(play.run_until(10.0, |play| play.session(one).stage() == ClientStage::Playing));
    assert_eq!(play.player(one), player);
    assert_eq!(play.games[one].ballast, play.host.ballast);
    assert_eq!(play.games[one].switches, play.host.switches);
    let after = play.net.traffic(one).0;
    assert!(before + after < 2_250_000, "{before} + {after}");
    // whoever was in the world and is back gets next to nothing
    play.net.clients[one].cut = true;
    play.run(20.0);
    play.net.clients[one].cut = false;
    assert!(play.run_until(10.0, |play| play.session(one).stage() == ClientStage::Playing));
    let again = play.net.traffic(one).0;
    println!(
        "a state of 2 MB: {before} bytes until the line broke, {after} after it, {again} for one who is back"
    );
    assert!(again < 60_000, "{again}");
    assert_eq!(play.games[one].ballast, play.host.ballast);
}

#[test]
fn a_shunter_works_the_switches_of_the_scenery() {
    let mut play = Play::new(config(), trains(2, 1), 6);
    let (one, two) = (play.enter(1, LineQuality::GOOD), play.enter(2, LineQuality::GOOD));
    let shunter = play.player(one);
    play.net.host.set_role(shunter, Role::Shunter);
    // event 1 throws one switch and nothing else, 2 sets a route, 3 is the bell at a level crossing
    play.net
        .host
        .set_event_right(EventId(1), Some(Permission::Switches));
    play.net.host.set_event_right(EventId(3), None);
    play.run(0.2);
    let event = |event, activator: Option<u32>| WorldChange::Event {
        event: EventId(event),
        activator: activator.map(VehicleId),
        delay: 0.0,
        choice: 77,
    };
    for index in [one, two] {
        for number in 1..=3 {
            play.session(index).change(event(number, None));
        }
        play.session(index).change(WorldChange::StopAll);
        play.session(index).change(event(1, Some(0)));
    }
    play.run(0.5);
    let asked: Vec<_> = play
        .host_log
        .iter()
        .filter_map(|told| match told {
            HostEvent::Asked {
                by,
                change: WorldChange::Event { event, choice, .. },
            } => Some((*by, event.0, *choice)),
            HostEvent::Asked { .. } => panic!(),
            _ => None,
        })
        .collect();
    let driver = play.player(two);
    // the host draws, whatever they say
    assert_eq!(asked, [(shunter, 1, 0), (shunter, 3, 0), (driver, 3, 0)]);
    let refused = |play: &Play, index: usize| {
        play.logs[index]
            .iter()
            .filter_map(|event| match event {
                ClientEvent::OrderRefused { why, .. } => Some(*why),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let (no, taken) = (OrderRefusal::NotAllowed, OrderRefusal::Taken);
    assert_eq!(refused(&play, one), [no, no, taken]);
    assert_eq!(refused(&play, two), [no, no, no, taken]);
    // the game of the host has a reason of its own
    let change = WorldChange::Switch {
        track: TrackId(1),
        position: 1,
    };
    play.net
        .host
        .refuse_order(shunter, change.clone(), OrderRefusal::Occupied);
    play.run(0.2);
    assert!(play.logs[one].contains(&ClientEvent::OrderRefused {
        change,
        why: OrderRefusal::Occupied
    }));
    // a train nobody else has can be put somewhere else by who may
    play.take(two, 1);
    play.net.host.set_role(shunter, Role::Moderator);
    let moved = |vehicle| WorldChange::Moved {
        vehicle: VehicleId(vehicle),
        track: TrackId(5),
        along: 12.0,
        reversed: false,
    };
    play.session(one).change(moved(1));
    play.session(one).change(moved(0));
    play.run(0.5);
    assert_eq!(refused(&play, one).last(), Some(&taken));
    assert!(play.logs[two].contains(&ClientEvent::Changed {
        by: HOST,
        change: moved(0)
    }));
}

#[test]
fn a_client_without_channels_plays_without_them() {
    let bare = HostConfig {
        channels: Vec::new(),
        ..config()
    };
    let mut play = Play::new(bare, trains(1, 1), 7);
    let config = ClientConfig {
        channels: Vec::new(),
        ..client(1)
    };
    let one = play.join(config, LineQuality::GOOD);
    play.run(1.0);
    assert_eq!(play.session(one).stage(), ClientStage::Playing);
}
