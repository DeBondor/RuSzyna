// SPDX-License-Identifier: MPL-2.0
//! The real thing, over UDP on this computer only: no relays, no directory of others, nothing leaves 127.0.0.1.

mod common;

use common::{manifest, trains};
use iroh::address_lookup::EndpointInfo;
use iroh::{EndpointId, SecretKey};
use rsz_core::glam::DVec3;
use rsz_core::{TrackId, VehicleId};
use rsz_net::bounded::Bytes;
use rsz_net::client::{ClientEvent, ClientStage, Ended};
use rsz_net::code::Invitation;
use rsz_net::host::{HostConfig, HostEvent};
use rsz_net::message::*;
use rsz_net::net::{Client, Host, JoinConfig, Listing, NetConfig, PORTS, Reach, Search};
use rsz_net::packet::{TrainMotion, Voice, VoiceWay};
use rsz_net::radio::{RadioKind, RadioSet};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn here() -> NetConfig {
    NetConfig {
        reach: Reach::Localhost,
        ..NetConfig::default()
    }
}

fn host_config() -> HostConfig {
    HostConfig {
        content: manifest("1"),
        players: 16,
        state_rate: 50e6,
        ..HostConfig::default()
    }
}

fn join(invitation: Invitation, name: &str) -> Client {
    Client::join(JoinConfig {
        net: here(),
        ..JoinConfig::new(invitation, name)
    })
    .unwrap()
}

/// What the test does with a session of a host: gives the world and the trains to who asks.
fn serve(host: &Host, world: &[u8]) -> Vec<HostEvent> {
    let mut session = host.lock();
    let mut events = Vec::new();
    while let Some(event) = session.next_event() {
        match &event {
            HostEvent::WorldWanted => {
                if session.begin_world() {
                    session.finish_world(world.to_vec());
                }
            }
            HostEvent::TrainWanted { vehicle, .. } => {
                let members = session.fleet().members(*vehicle).to_vec();
                assert!(session.grant_train(&members, None, vec![7; 20_000]));
            }
            _ => {}
        }
        events.push(event);
    }
    events
}

fn follow(client: &Client) -> Vec<ClientEvent> {
    let mut session = client.lock();
    let mut events = Vec::new();
    while let Some(event) = session.next_event() {
        if let ClientEvent::Welcome(_) = event {
            session.ready(manifest("1"));
        }
        events.push(event);
    }
    events
}

/// Goes on until it's so, or panics after so many seconds.
fn wait(seconds: u64, what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < Duration::from_secs(seconds),
            "in {seconds} s it didn't come to this: {what}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn motion(train: VehicleId, time: f64, speed: f64, radius: f64) -> TrainMotion {
    // on a circle, each at its own place
    let travelled = speed * time;
    let angle = travelled / radius + f64::from(train.0);
    TrainMotion {
        train,
        time,
        track: TrackId((travelled / 150.0) as u32),
        along: travelled % 150.0,
        reversed: false,
        run: 0,
        travelled,
        position: radius * DVec3::new(angle.cos(), 0.0, angle.sin()),
        speed,
        acceleration: 0.0,
    }
}

const TRAINS: u32 = 40;
const PLAYERS: usize = 8;

fn speed_of(train: VehicleId) -> f64 {
    15.0 + f64::from(train.0 % 7) * 3.0
}

/// A host and 8 clients with 40 trains of 5 vehicles, all of them moving, with brakes and currents which change all the time,
/// a voice on the radio, and a state of the world of 3 MB for each who joins.
fn play_with_forty_trains(radius: f64, most: f64) {
    let world: Vec<u8> = (0..3_000_000_u32)
        .map(|i| (i.wrapping_mul(i) >> 7) as u8)
        .collect();
    let host = Host::open(host_config(), here()).unwrap();
    assert!(host.code().is_none() && host.listing() == Listing::Without);
    assert!(host.addresses().iter().all(|address| address.ip().is_loopback()));
    host.lock().set_fleet(trains(TRAINS, 5));
    let started = Instant::now();
    let clients: Vec<Client> = (0..PLAYERS)
        .map(|number| join(host.invitation(), &format!("Player {number}")))
        .collect();
    let mut worlds = 0;
    wait(20, "everybody plays", || {
        serve(&host, &world);
        for client in &clients {
            worlds += follow(client)
                .iter()
                .filter(|event| **event == ClientEvent::World(world.clone().into()))
                .count();
        }
        // a world which came after its events were read is counted the next time
        worlds >= PLAYERS
            && clients
                .iter()
                .all(|client| client.lock().stage() == ClientStage::Playing)
    });
    assert_eq!(worlds, PLAYERS);
    println!("all in after {:.2} s", started.elapsed().as_secs_f64());
    // each one takes a train
    for (number, client) in clients.iter().enumerate() {
        assert!(client.lock().take_train(VehicleId(number as u32 * 5)));
    }
    wait(5, "everybody drives", || {
        serve(&host, &world);
        clients.iter().for_each(|client| drop(follow(client)));
        clients
            .iter()
            .all(|client| client.lock().own_vehicles().len() == 5)
    });
    let radio = RadioSet {
        on: true,
        kind: RadioKind::Cab,
        channel: 3,
    };
    clients.iter().for_each(|client| client.lock().set_radio(radio));

    let tell_host = |step: u32| {
        let mut session = host.lock();
        let time = session.world_time();
        for number in 0..TRAINS {
            let train = VehicleId(number * 5);
            if session.report_train(motion(train, time, speed_of(train), radius)) {
                for vehicle in train.0..train.0 + 5 {
                    // three values which change at every step, and one which doesn't
                    let changing = (step + vehicle) as i32 % 500;
                    let values = [(0, changing), (1, 500 - changing), (2, changing * 3), (3, 1)];
                    session.report_levels(VehicleId(vehicle), &values);
                }
            }
        }
    };
    let tell_client = |number: usize, step: u32| {
        let mut session = clients[number].lock();
        let time = session.world_time();
        let train = VehicleId(number as u32 * 5);
        assert!(session.report_train(motion(train, time, speed_of(train), radius)));
        for vehicle in train.0..train.0 + 5 {
            session.report_levels(VehicleId(vehicle), &[(0, step as i32 % 500), (1, 5)]);
        }
        if number == 0 {
            let data = Bytes::new(vec![step as u8; 60]).unwrap();
            let way = VoiceWay::Radio { channel: 3 };
            session.speak(Voice {
                from: rsz_net::crew::HOST,
                way,
                distance: 0,
                talk: 1,
                number: step as u16,
                last: false,
                data,
            });
        }
    };
    // 50 steps in a second
    let run = |seconds: u32, from: u32, each: &mut dyn FnMut()| {
        let start = Instant::now();
        for step in 0..seconds * 50 {
            tell_host(from + step);
            for number in 0..PLAYERS {
                tell_client(number, from + step);
            }
            each();
            let next = Duration::from_millis(20) * (step + 1);
            std::thread::sleep(next.saturating_sub(start.elapsed()));
        }
        start.elapsed().as_secs_f64()
    };
    run(3, 0, &mut || drop(serve(&host, &world)));
    let before: HashMap<_, _> = host.traffic().into_iter().map(|one| (one.player, one)).collect();
    for client in &clients {
        let mut session = client.lock();
        while session.next_voice().is_some() {}
    }
    let mut errors = Vec::new();
    let mut voices = [0; PLAYERS];
    let mut delays = Vec::new();
    let seconds = run(10, 150, &mut || {
        serve(&host, &world);
        for (number, client) in clients.iter().enumerate() {
            follow(client);
            let mut session = client.lock();
            while session.next_voice().is_some() {
                voices[number] += 1;
            }
            let time = session.world_time();
            for (train, shown) in session.replicas().trains() {
                let right = speed_of(train) * (time - shown.delay);
                errors.push((shown.travelled - right).abs());
                delays.push(shown.delay);
            }
        }
    });
    let after = host.traffic();
    assert_eq!(after.len(), PLAYERS);
    let (mut down, mut up) = (Vec::new(), Vec::new());
    for one in &after {
        let known = &before[&one.player];
        assert!(one.direct);
        down.push((one.sent - known.sent) as f64 / seconds / 1024.0);
        up.push((one.received - known.received) as f64 / seconds / 1024.0);
    }
    errors.sort_by(f64::total_cmp);
    delays.sort_by(f64::total_cmp);
    let middle = |list: &[f64], part: f64| list[((list.len() - 1) as f64 * part) as usize];
    println!(
        "to each player {:.1} to {:.1} KiB/s, all together {:.1}; from each {:.1} to {:.1}, all together {:.1}",
        down.iter().copied().fold(f64::MAX, f64::min),
        down.iter().copied().fold(0.0, f64::max),
        down.iter().sum::<f64>(),
        up.iter().copied().fold(f64::MAX, f64::min),
        up.iter().copied().fold(0.0, f64::max),
        up.iter().sum::<f64>(),
    );
    println!(
        "shown {:.0} ms in the past (95 %: {:.0} ms); wrong by {:.4} m (95 %: {:.3}, worst {:.3})",
        1000.0 * middle(&delays, 0.5),
        1000.0 * middle(&delays, 0.95),
        middle(&errors, 0.5),
        middle(&errors, 0.95),
        middle(&errors, 1.0),
    );
    println!("frames of a voice heard of 500: {voices:?}");
    // every client sees the 39 trains of the others
    for client in &clients {
        assert_eq!(client.lock().replicas().trains().count(), 39);
    }
    assert!(down.iter().all(|rate| *rate < most), "{down:?}");
    assert!(middle(&errors, 0.95) < 0.5);
    assert!(
        voices[0] == 0 && voices[1..].iter().all(|heard| *heard > 450),
        "{voices:?}"
    );
    // goodbye
    host.close();
    wait(5, "everybody has heard that it's over", || {
        clients
            .iter()
            .all(|client| client.lock().stage() == ClientStage::Ended)
    });
    let last = follow(&clients[0]).pop();
    assert_eq!(last, Some(ClientEvent::Ended(Ended::Refused(Refusal::Closing))));
}

/// Over a line: most of the trains are some kilometres away.
#[test]
fn eight_players_and_forty_trains() {
    play_with_forty_trains(3000.0, 25.0);
}

/// All of them within sight of everybody, which is more than there ever is.
#[test]
#[ignore = "a measurement: to be run by itself"]
fn eight_players_and_forty_trains_in_one_station() {
    play_with_forty_trains(400.0, 50.0);
}

#[test]
fn coming_going_and_being_sent_out() {
    let host = Host::open(
        HostConfig {
            password: Some("tor".into()),
            ..host_config()
        },
        here(),
    )
    .unwrap();
    host.lock().set_fleet(trains(2, 1));
    let invitation = Invitation::parse(&host.invitation().link()).unwrap();
    let wrong = join(invitation.clone(), "Wrong");
    let mut last = None;
    wait(10, "the password is asked for", || {
        last = follow(&wrong).pop().or(last.take());
        wrong.lock().stage() == ClientStage::Ended
    });
    assert_eq!(
        last,
        Some(ClientEvent::Ended(Ended::Refused(Refusal::PasswordNeeded)))
    );

    let config = JoinConfig {
        password: Some("tor".into()),
        net: here(),
        ..JoinConfig::new(invitation.clone(), "Right")
    };
    let client = Client::join(config.clone()).unwrap();
    let key = client.key();
    let mut events = Vec::new();
    wait(10, "the right one plays", || {
        events.extend(serve(&host, b"world"));
        follow(&client);
        client.lock().stage() == ClientStage::Playing
    });
    let player = client.lock().player();
    client.lock().take_train(VehicleId(1));
    wait(5, "a train", || {
        events.extend(serve(&host, b"world"));
        follow(&client);
        client.lock().is_own(VehicleId(1))
    });
    // the game breaks down, and is begun again with the same key
    drop(client);
    let again = JoinConfig {
        net: NetConfig {
            key: Some(key),
            ..here()
        },
        ..config
    };
    let client = Client::join(again).unwrap();
    wait(10, "the train is there again", || {
        events.extend(serve(&host, b"world"));
        follow(&client);
        client.lock().is_own(VehicleId(1))
    });
    assert_eq!(client.lock().player(), player);
    assert!(events.contains(&HostEvent::PlayerReturned { player }));
    // sent out
    assert!(host.lock().kick(player, "late"));
    let mut last = None;
    wait(5, "sent out", || {
        last = follow(&client).pop().or(last.take());
        client.lock().stage() == ClientStage::Ended
    });
    assert!(
        matches!(
            last,
            Some(ClientEvent::Ended(Ended::Refused(Refusal::Kicked { .. })))
        ),
        "{last:?}"
    );
    // leaving by oneself is heard at once
    let config = JoinConfig {
        password: Some("tor".into()),
        net: here(),
        ..JoinConfig::new(invitation, "Other")
    };
    let other = Client::join(config).unwrap();
    wait(10, "another one plays", || {
        serve(&host, b"world");
        follow(&other);
        other.lock().stage() == ClientStage::Playing
    });
    assert_eq!(host.lock().players().len(), 2);
    other.close();
    wait(3, "gone", || host.lock().players().len() == 1);
}

#[test]
fn nobody_is_there() {
    // a port which was free a moment ago
    let host = Host::open(host_config(), here()).unwrap();
    let invitation = host.invitation();
    drop(host);
    let client = join(invitation, "Lonely");
    let mut last = None;
    wait(45, "it's given up", || {
        last = follow(&client).pop().or(last.take());
        client.lock().stage() == ClientStage::Ended
    });
    // it may have ended between the two looks at it
    last = follow(&client).pop().or(last);
    assert_eq!(last, Some(ClientEvent::Ended(Ended::Unreachable)));
}

/// A directory like the public one, as far as the codes need it: PUT and GET of a note under a key.
async fn directory(listener: tokio::net::TcpListener, notes: Arc<Mutex<HashMap<String, Vec<u8>>>>) {
    loop {
        let (mut stream, _) = listener.accept().await.unwrap();
        let notes = notes.clone();
        tokio::spawn(async move {
            let mut request = Vec::new();
            let (head, length) = loop {
                if stream.read_buf(&mut request).await.unwrap_or(0) == 0 {
                    return;
                }
                let Some(end) = request.windows(4).position(|four| four == b"\r\n\r\n") else {
                    continue;
                };
                let head = String::from_utf8_lossy(&request[..end]).to_lowercase();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: ")?.parse().ok());
                break (
                    String::from_utf8_lossy(&request[..end]).into_owned(),
                    end + 4 + length.unwrap_or(0),
                );
            };
            while request.len() < length {
                if stream.read_buf(&mut request).await.unwrap_or(0) == 0 {
                    return;
                }
            }
            let mut words = head.split(' ');
            let (method, path) = (words.next().unwrap(), words.next().unwrap().to_owned());
            let body = &request[head.len() + 4..];
            let (status, answer) = if method == "PUT" {
                notes.lock().unwrap().insert(path, body.to_vec());
                ("204 No Content", Vec::new())
            } else {
                match notes.lock().unwrap().get(&path) {
                    Some(note) => ("200 OK", note.clone()),
                    None => ("404 Not Found", Vec::new()),
                }
            };
            let head = format!(
                "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                answer.len()
            );
            let _ = stream.write_all(head.as_bytes()).await;
            let _ = stream.write_all(&answer).await;
        });
    }
}

#[test]
fn a_host_is_found_by_its_code() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let url = format!("http://{}/pkarr", listener.local_addr().unwrap());
    let notes = Arc::new(Mutex::new(HashMap::new()));
    runtime.spawn(directory(listener, notes.clone()));
    let net = NetConfig {
        directory: Some(url),
        ..here()
    };

    let host = Host::open(host_config(), net.clone()).unwrap();
    let code = host.code().unwrap();
    wait(10, "the code is listed", || host.listing() == Listing::Listed);
    // read aloud, written down with small letters and without the lines
    let written = code.to_string().replace('-', " ").to_lowercase();
    let invitation = Invitation::parse(&written).unwrap();
    let config = JoinConfig {
        net: net.clone(),
        ..JoinConfig::new(invitation, "Guest")
    };
    let client = Client::join(config.clone()).unwrap();
    wait(10, "the guest plays", || {
        serve(&host, b"world");
        follow(&client);
        client.lock().stage() == ClientStage::Playing
    });
    assert_eq!(host.lock().players().len(), 2);
    // with the same key the code is the same one
    let key = host.key();
    host.close();
    let host = Host::open(
        host_config(),
        NetConfig {
            key: Some(key),
            ..net.clone()
        },
    )
    .unwrap();
    assert_eq!(host.code(), Some(code));
    drop(host);
    let gives_up = |code| {
        let config = JoinConfig {
            invitation: Invitation::Code(code),
            ..config.clone()
        };
        let client = Client::join(config).unwrap();
        let mut last = None;
        wait(20, "it's given up", || {
            last = follow(&client).pop().or(last.take());
            client.lock().stage() == ClientStage::Ended
        });
        last
    };
    // somebody else who knows the code puts a note about a host of their own under it
    let other = Host::open(host_config(), net.clone()).unwrap();
    wait(10, "the other one is listed", || {
        other.listing() == Listing::Listed
    });
    let Invitation::Direct { host: id, addresses } = other.invitation() else {
        panic!()
    };
    let rendezvous = SecretKey::from_bytes(&code.rendezvous_seed());
    let real = EndpointId::from_bytes(&id).unwrap().to_string();
    let note = EndpointInfo::new(rendezvous.public())
        .with_ip_addrs(addresses)
        .with_user_data(Some(real.parse().unwrap()))
        .to_pkarr_signed_packet(&rendezvous, 30)
        .unwrap();
    let path = format!("/pkarr/{}", rendezvous.public().to_z32());
    assert!(
        notes
            .lock()
            .unwrap()
            .insert(path.clone(), note.to_relay_payload())
            .is_some()
    );
    assert_eq!(gives_up(code), Some(ClientEvent::Ended(Ended::Unreachable)));
    // nothing is there
    notes.lock().unwrap().remove(&path);
    assert_eq!(gives_up(code), Some(ClientEvent::Ended(Ended::Unreachable)));
    // damaged on the way: the signature doesn't fit any more
    for note in notes.lock().unwrap().values_mut() {
        note[80] ^= 1;
    }
    assert_eq!(
        gives_up(other.code().unwrap()),
        Some(ClientEvent::Ended(Ended::NoDirectory))
    );
}

#[test]
fn a_game_is_found_in_the_local_network_once_it_may_be() {
    let config = HostConfig {
        scenario: "C:/Users/Somebody/scenery/line.scn".into(),
        password: Some("tor".into()),
        player: Some("Somebody".into()),
        ..host_config()
    };
    let host = Host::open(config, here()).unwrap();
    // only this computer is asked, and nobody answers before the player says so
    let mut search = Search::begin(Reach::Localhost).unwrap();
    let own = |search: &mut Search, host: &Host| {
        let Invitation::Direct { host: key, .. } = host.invitation() else {
            panic!()
        };
        search.look().into_iter().find(|found| found.host == key)
    };
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(2000) {
        assert!(own(&mut search, &host).is_none());
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!host.is_findable());
    host.set_findable(true).unwrap();
    host.set_findable(true).unwrap();
    assert!(host.is_findable());
    // another game on the same computer
    let second = Host::open(host_config(), here()).unwrap();
    second.set_findable(true).unwrap();
    let mut found = None;
    wait(5, "both are found", || {
        found = own(&mut search, &host);
        found.is_some() && own(&mut search, &second).is_some()
    });
    let found = found.unwrap();
    assert!(found.is_compatible() && found.password && !found.asks);
    // without the folder, and with no name of anybody
    assert_eq!(found.scenario, "line.scn");
    assert_eq!((found.players, found.most), (1, 16));
    // it's the way in
    let client = Client::join(JoinConfig {
        password: Some("tor".into()),
        net: here(),
        ..JoinConfig::new(found.invitation(), "Guest")
    })
    .unwrap();
    wait(10, "the guest plays", || {
        serve(&host, b"world");
        follow(&client);
        client.lock().stage() == ClientStage::Playing
    });
    wait(5, "there are two now", || {
        own(&mut search, &host).is_some_and(|found| found.players == 2)
    });
    // whatever else comes there is no question
    let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
    for port in PORTS {
        for bytes in [&b"RSZ?"[..], &[0; 1400], &b"M-SEARCH * HTTP/1.1"[..]] {
            socket.send_to(bytes, ("127.0.0.1", port)).unwrap();
        }
    }
    let mut bytes = [0; 2000];
    assert!((0..4).all(|_| socket.recv_from(&mut bytes).is_err()));
    host.set_findable(false).unwrap();
    wait(10, "it isn't shown any more", || {
        own(&mut search, &host).is_none()
    });
}
