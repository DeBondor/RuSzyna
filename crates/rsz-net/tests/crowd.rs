// SPDX-License-Identifier: MPL-2.0
//! A whole session: 16 players, 8 of them drive, over lines which lose five of a hundred packets and take 150 ms each way. With the
//! weather, animals, cars, voices and people on foot, and with the bytes each player gets and sends counted.

mod common;

use common::*;
use rsz_core::glam::DVec3;
use rsz_core::{Frame, Rng, TrackId, VehicleId, WalkerId};
use rsz_net::bounded::Bytes;
use rsz_net::channel::ChannelId;
use rsz_net::client::ClientStage;
use rsz_net::host::{HostConfig, HostEvent};
use rsz_net::message::*;
use rsz_net::packet::{Voice, VoiceWay, WalkerMotion};
use rsz_net::radio::{RadioKind, RadioSet};
use rsz_net::session::walker_of;
use rsz_net::stream::PACKET_OVERHEAD;
use rsz_net::virtual_net::LineQuality;
use rsz_weather::{Command, Setup};

const PLAYERS: usize = 16;
const TRAINS: u32 = 8;
const VEHICLES: u32 = 8;
const CARS: u32 = 60;

const LINE: LineQuality = LineQuality {
    delay: 0.15,
    jitter: 0.03,
    loss: 0.05,
    doubled: 0.01,
    rate: 2e6,
};

struct Measured {
    /// Bytes in a second to each player and from each, without and with the overhead of a datagram.
    down: Vec<f64>,
    up: Vec<f64>,
}

fn is_driver(index: usize) -> bool {
    index < TRAINS as usize
}

/// What everybody does in 10 ms.
fn act(play: &mut Play, rng: &mut Rng, step: u32, started: &[usize]) {
    let t = f64::from(step) * 0.01;
    for index in started {
        let player = *index as u32;
        // drivers stand in their cabs, the others walk about in the trains or beside the line
        let (frame, x) = if is_driver(*index) {
            (
                Frame::Vehicle(VehicleId(player * VEHICLES)),
                0.5 * (t * 0.3).sin(),
            )
        } else if player.is_multiple_of(2) {
            let vehicle = (player % TRAINS) * VEHICLES + 3;
            (Frame::Vehicle(VehicleId(vehicle)), 8.0 * (t * 0.2).sin())
        } else {
            (Frame::World, f64::from(player) * 40.0 + 1.4 * t)
        };
        let walker = WalkerMotion {
            walker: WalkerId(0),
            time: 0.0,
            frame,
            position: DVec3::new(x, 0.0, 2.0),
            yaw: t * 0.5,
            pitch: 0.1,
            posture: 0,
            action: 0,
        };
        play.session(*index).report_walker(walker);
        if is_driver(*index) {
            let session = play.session(*index);
            for vehicle in player * VEHICLES..(player + 1) * VEHICLES {
                // pressures and currents, and one which stays
                let wave = |rate: f64| ((t * rate + f64::from(vehicle)).sin() * 200.0) as i32;
                session.report_levels(VehicleId(vehicle), &[(0, wave(0.7)), (1, wave(0.2)), (2, 5)]);
            }
        }
    }
    // two speak, each half of the time: one by the radio, one to those beside them
    if step.is_multiple_of(2) && started.len() == PLAYERS {
        let talk = step / 300;
        for (index, way) in [(1, VoiceWay::Radio { channel: 3 }), (9, VoiceWay::Near)] {
            if (talk + index as u32).is_multiple_of(2) {
                let number = (step % 300 / 2) as u16;
                play.session(index).speak(Voice {
                    from: rsz_net::crew::HOST,
                    way,
                    distance: 0,
                    talk: talk as u16,
                    number,
                    last: number == 149,
                    data: Bytes::new(vec![number as u8; 60]).unwrap(),
                });
            }
        }
    }
    let host = &mut play.net.host;
    if step.is_multiple_of(5) {
        for key in 0..CARS {
            let along = f64::from(key) * 90.0 + 14.0 * t;
            let place = DVec3::new(along % 4000.0, 0.0, 30.0);
            let mut data = ((along * 100.0) as i64).to_le_bytes()[..4].to_vec();
            data.extend([key as u8, 14, 3, 0, 0, 1]);
            assert!(host.show(ChannelId::TRAFFIC, key, Some(place), data));
        }
    }
    if rng.unit() < 0.002 {
        let command = Command::Preset {
            kind: None,
            seconds: 20.0,
        };
        assert!(host.publish(WorldChange::Weather(command)));
    }
    if rng.unit() < 0.02 {
        let note: Vec<u8> = (0..40).map(|_| rng.next_u64() as u8).collect();
        play.host
            .notes
            .entry(ChannelId::ANIMALS)
            .or_default()
            .extend(&note);
        assert!(host.tell(ChannelId::ANIMALS, note));
    }
    if rng.unit() < 0.02 {
        let change = WorldChange::Switch {
            track: TrackId((rng.unit() * 100.0) as u32),
            position: (rng.unit() * 2.0) as u8,
        };
        assert!(host.publish(change.clone()));
        if let WorldChange::Switch { track, position } = change {
            play.host.switches.insert(track.0, position);
        }
    }
}

fn crowd(spacing: f64, seconds: u32) -> Measured {
    let mut own = HostConfig {
        player: None,
        players: PLAYERS,
        ..config()
    };
    own.collisions = false;
    let mut play = Play::new(own, trains(TRAINS, VEHICLES), 21).with_weather(Setup::default());
    for (id, vehicle) in &mut play.host.vehicles {
        vehicle.0 = f64::from(id.0 / VEHICLES) * spacing;
    }
    let mut rng = Rng::named(3, "crowd");
    let mut ballast = Rng::named(4, "ballast");
    play.host.ballast = (0..300_000)
        .map(|i| if i % 3 == 0 { ballast.next_u64() as u8 } else { 0 })
        .collect();
    let mut step = 0;
    let mut started = Vec::new();
    // they come one after another, while the others play already
    for index in 0..PLAYERS {
        play.join(client(index as u8 + 1), LINE);
        let mut waited = 0;
        while play.session(index).stage() != ClientStage::Playing {
            act(&mut play, &mut rng, step, &started);
            play.step();
            (step, waited) = (step + 1, waited + 1);
            assert!(waited < 2000, "{index}");
        }
        started.push(index);
        if is_driver(index) {
            let train = index as u32 * VEHICLES;
            play.take(index, train);
            play.set_speed(Some(index), train, 15.0 + f64::from(train) * 0.2);
            play.session(index).set_radio(RadioSet {
                on: true,
                kind: RadioKind::Cab,
                channel: 3,
            });
        }
    }
    for _ in 0..500 {
        act(&mut play, &mut rng, step, &started);
        play.step();
        step += 1;
    }
    let traffic =
        |play: &Play| -> Vec<(usize, usize)> { (0..PLAYERS).map(|index| play.net.traffic(index)).collect() };
    let packets =
        |play: &Play| -> Vec<(usize, usize)> { (0..PLAYERS).map(|index| play.net.packets(index)).collect() };
    let (bytes, count) = (traffic(&play), packets(&play));
    let (mut errors, mut walkers) = (Vec::new(), 0.0_f64);
    for _ in 0..seconds * 100 {
        act(&mut play, &mut rng, step, &started);
        play.step();
        step += 1;
        if step.is_multiple_of(10) {
            for viewer in 0..PLAYERS {
                for train in 0..TRAINS {
                    if viewer == train as usize {
                        continue;
                    }
                    let first = VehicleId(train * VEHICLES);
                    let (place, speed) = play.games[train as usize].vehicles[&first];
                    let shown = play.session(viewer).replicas().train(first).unwrap();
                    errors.push((shown.travelled + speed * shown.delay - place).abs());
                }
            }
            // somebody on foot beside the line, as another one beside it sees them
            let person = walker_of(play.player(11));
            let shown = play.session(9).replicas().walker(person).unwrap();
            let right = 11.0 * 40.0 + 1.4 * f64::from(step - 1) * 0.01;
            walkers = walkers.max((shown.position.x - right).abs());
        }
    }
    let (bytes_after, count_after) = (traffic(&play), packets(&play));
    let rate = |of: fn(&(usize, usize)) -> usize| -> Vec<f64> {
        (0..PLAYERS)
            .map(|index| {
                let bytes = of(&bytes_after[index]) - of(&bytes[index]);
                let packets = of(&count_after[index]) - of(&count[index]);
                (bytes + packets * PACKET_OVERHEAD) as f64 / f64::from(seconds) / 1024.0
            })
            .collect()
    };
    let measured = Measured {
        down: rate(|both| both.0),
        up: rate(|both| both.1),
    };
    errors.sort_by(f64::total_cmp);
    let middle = |part: f64| errors[((errors.len() - 1) as f64 * part) as usize];
    println!(
        "trains wrong by {:.3} m, 95 %: {:.3}, worst {:.3}; a walker by {walkers:.2} m",
        middle(0.5),
        middle(0.95),
        middle(1.0)
    );
    // the clocks differ by half of the jitter, 15 ms at 25 m/s
    assert!(middle(0.95) < 1.0 && middle(1.0) < 2.0);
    assert!(walkers < 1.5, "{walkers}");
    // in the end all of them have the same
    play.net.host.set_clock(1.0, true, None);
    // what was lost is told again after a second or so, and may be lost once more
    play.run(12.0);
    let last = play.host.weather.as_ref().unwrap().step() + 300;
    let state = |game: &mut Game| {
        let weather = game.weather.as_mut().unwrap();
        weather.advance_to(last);
        assert!(weather.is_in_step());
        weather.state()
    };
    let right = state(&mut play.host);
    assert!(right.commands > 2);
    let newest: Vec<_> = play.games[0].shown.clone().into_iter().collect();
    assert_eq!(newest.len(), CARS as usize);
    for index in 0..PLAYERS {
        let game = &mut play.games[index];
        assert_eq!(state(game), right);
        assert_eq!(game.switches, play.host.switches);
        assert!(game.notes == play.host.notes, "{index}");
        assert!(
            game.shown.clone().into_iter().eq(newest.iter().cloned()),
            "{index}"
        );
    }
    // nobody was taken for silent
    let falters = play.host_log.iter().any(|event| {
        matches!(
            event,
            HostEvent::PlayerFalters { .. } | HostEvent::PlayerLost { .. }
        )
    });
    assert!(!falters);
    measured
}

fn tell(measured: &Measured) {
    for (index, (down, up)) in measured.down.iter().zip(&measured.up).enumerate() {
        let who = if is_driver(index) {
            "drives"
        } else {
            "rides or walks"
        };
        println!(
            "player {:2} ({who}): {down:5.1} KiB/s to them, {up:4.1} from them",
            index + 1
        );
    }
    println!(
        "from the host {:.0} KiB/s, to it {:.0}",
        measured.down.iter().sum::<f64>(),
        measured.up.iter().sum::<f64>()
    );
}

/// The trains are 3 km apart: a line with stations.
#[test]
fn sixteen_players_on_a_line() {
    let measured = crowd(3000.0, 20);
    tell(&measured);
    assert!(
        measured.down.iter().all(|rate| *rate < 30.0),
        "{:?}",
        measured.down
    );
    assert!(measured.up.iter().all(|rate| *rate < 10.0), "{:?}", measured.up);
}

/// All of them in one station.
#[test]
fn sixteen_players_in_one_station() {
    let measured = crowd(60.0, 20);
    tell(&measured);
    // the limit is 40, and that of the host 512 for all of them together
    assert!(
        measured.down.iter().all(|rate| *rate < 41.0),
        "{:?}",
        measured.down
    );
    assert!(measured.up.iter().all(|rate| *rate < 10.0), "{:?}", measured.up);
}
