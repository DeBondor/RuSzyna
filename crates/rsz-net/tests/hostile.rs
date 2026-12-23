// SPDX-License-Identifier: MPL-2.0
//! Clients and hosts which mean harm, or are broken.

mod common;

use common::*;
use rsz_core::glam::{DQuat, DVec3};
use rsz_core::{End, EventId, Frame, InstanceId, MemCellId, PlayerId, Rng, TrackId, VehicleId, WalkerId};
use rsz_net::bounded::{Bytes, Line, List, Text};
use rsz_net::channel::{ChannelId, Piece};
use rsz_net::client::{ClientEvent, ClientSession, ClientStage, Ended};
use rsz_net::clock::WorldClock;
use rsz_net::contact::{Contact, Ends};
use rsz_net::crew::HOST;
use rsz_net::fleet::Coupling;
use rsz_net::host::{HostConfig, HostEvent, HostOutput, HostSession};
use rsz_net::message::*;
use rsz_net::packet::*;
use rsz_net::radio::{RadioKind, RadioSet};
use rsz_net::roles::Role;
use rsz_net::session::{ConnId, PeerAddress};
use rsz_net::virtual_net::LineQuality;

/// Makes up messages and packets which can be read, with whatever in them.
struct Liar {
    rng: Rng,
    /// Keeps to the form, so that it isn't sent out at once: only what it wants is not its business.
    polite: bool,
}

impl Liar {
    fn below(&mut self, most: u32) -> u32 {
        (self.rng.unit() * f64::from(most)) as u32
    }

    fn vehicle(&mut self) -> VehicleId {
        VehicleId(if self.rng.unit() < 0.9 {
            self.below(8)
        } else {
            u32::MAX - self.below(3)
        })
    }

    fn number(&mut self) -> f64 {
        if self.polite {
            return self.rng.range(0.0, 1000.0);
        }
        let odd = [0.0, -1.0, 1e300, -1e300, f64::NAN, f64::INFINITY, 1e-300, 1e8];
        match self.below(4) {
            0 => odd[self.below(8) as usize],
            _ => self.rng.range(-1000.0, 1000.0),
        }
    }

    fn place(&mut self) -> DVec3 {
        DVec3::new(self.number(), self.number(), self.number())
    }

    fn end(&mut self) -> End {
        if self.below(2) == 0 { End::Front } else { End::Rear }
    }

    fn vehicles(&mut self) -> Vehicles {
        let count = self.below(20);
        List::first((0..count).map(|_| self.vehicle()).collect())
    }

    fn change(&mut self) -> WorldChange {
        match self.below(16) {
            0 => WorldChange::Switch {
                track: TrackId(self.below(9)),
                position: self.below(256) as u8,
            },
            1 => WorldChange::Signal {
                signal: InstanceId(self.below(9)),
                lights: List::first(vec![-5, 7]),
            },
            2 => WorldChange::MemCell {
                cell: MemCellId(self.below(9)),
                text: Text::new("text").unwrap(),
                values: [self.number(), self.number()],
            },
            3 => WorldChange::Event {
                event: EventId(self.below(9)),
                activator: Some(self.vehicle()),
                delay: self.number(),
                choice: 0,
            },
            4 => WorldChange::Vehicle {
                vehicle: self.vehicle(),
                values: List::first(vec![(1, i32::MIN)]),
            },
            5 | 6 => {
                let with = Coupling {
                    other: self.vehicle(),
                    other_end: self.end(),
                    flags: self.below(4),
                };
                WorldChange::Coupling(CouplingChange::Joined {
                    vehicle: self.vehicle(),
                    end: self.end(),
                    with,
                })
            }
            7 => WorldChange::Coupling(CouplingChange::Parted {
                vehicle: self.vehicle(),
                end: self.end(),
                broken: true,
            }),
            8 => WorldChange::OffTrack {
                vehicle: self.vehicle(),
                position: self.place(),
                rotation: DQuat::from_xyzw(if self.polite { 0.0 } else { self.number() }, 0.0, 0.0, 1.0),
                rests: false,
            },
            9 => WorldChange::Added {
                vehicle: vehicle(self.below(30)),
                data: Bytes::default(),
            },
            10 => WorldChange::Removed {
                vehicle: self.vehicle(),
            },
            11 => WorldChange::Moved {
                vehicle: self.vehicle(),
                track: TrackId(1),
                along: self.number().abs(),
                reversed: false,
            },
            12 => WorldChange::StopAll,
            13 => WorldChange::Weather(rsz_weather::Command::Temperature(self.number() as f32)),
            14 => WorldChange::Object {
                number: 1,
                data: Bytes::default(),
            },
            _ => WorldChange::Clock(WorldClock {
                session: self.number(),
                speed: if self.polite { 2.0 } else { self.number() },
                ..WorldClock::default()
            }),
        }
    }

    fn message(&mut self) -> ClientMessage {
        let player = PlayerId(self.below(5) as u16);
        let blob = |kind, size| BlobBegin {
            kind,
            size,
            whole: size,
            hash: [0; 16],
        };
        match self.below(26) {
            0 => ClientMessage::Chat {
                scope: ChatScope::Everybody,
                text: Line::tidy("x"),
            },
            1 | 2 => ClientMessage::TakeTrain(self.vehicle()),
            3 => ClientMessage::LeaveSeat(LeaveMode::Braked),
            4 => ClientMessage::OpenTrain(true),
            5 => ClientMessage::OfferTrain(Some(player)),
            6..=10 => ClientMessage::Change(self.change()),
            11 => ClientMessage::Operate(Operation {
                vehicle: self.vehicle(),
                place: [
                    ControlPlace::Cab,
                    ControlPlace::Door,
                    ControlPlace::Saloon,
                    ControlPlace::Coupler,
                ][self.below(4) as usize],
                control: 1,
                value: self.number() as f32,
                hold: Hold::Begin,
            }),
            12 => ClientMessage::Radio(RadioSet {
                on: true,
                kind: RadioKind::Station,
                channel: self.below(256) as u8,
            }),
            13 => ClientMessage::RadioSignal(RadioSignal::Stop),
            14 => ClientMessage::Moderate(Moderation::Ban {
                player,
                reason: Line::default(),
            }),
            15 => ClientMessage::Moderate(Moderation::Role {
                player,
                role: Role::Moderator,
            }),
            16 => ClientMessage::BlobBegin(blob(
                BlobKind::TrainHanded {
                    vehicles: self.vehicles(),
                    at: self.number(),
                },
                0,
            )),
            17 => ClientMessage::BlobBegin(blob(
                BlobKind::TrainLeft {
                    vehicles: self.vehicles(),
                    at: 1.0,
                    mode: LeaveMode::Braked,
                },
                0,
            )),
            18 => ClientMessage::BlobBegin(blob(
                BlobKind::Checkpoint {
                    vehicles: self.vehicles(),
                    at: 1.0,
                },
                0,
            )),
            19 => ClientMessage::AllowCoupling(Some(player)),
            20 | 21 => ClientMessage::Contact(Contact {
                ends: Ends {
                    vehicle: VehicleId(self.below(4) * 2),
                    end: self.end(),
                    other: VehicleId(1 + self.below(4) * 2),
                    other_end: self.end(),
                },
                time: self.number().abs(),
                closing: self.number().abs() * if self.polite { 0.1 } else { 1.0 },
                mass: 100.0 + self.number().abs(),
                other_mass: 1e6,
                felt: self.number().abs(),
            }),
            22 => ClientMessage::Note {
                channel: ChannelId(self.below(60) as u8),
                data: Bytes::new(vec![1; 100]).unwrap(),
            },
            23 => ClientMessage::AskWeather,
            _ if self.polite => ClientMessage::TakeTrain(self.vehicle()),
            _ => match self.below(40) {
                0 => ClientMessage::BlobBegin(blob(
                    BlobKind::TrainHanded {
                        vehicles: List::default(),
                        at: 0.0,
                    },
                    u32::MAX,
                )),
                1 => ClientMessage::BlobPart(Bytes::new(vec![1; 100]).unwrap()),
                2 => ClientMessage::Goodbye,
                3 => ClientMessage::Ready(manifest("1")),
                4 => ClientMessage::StateWanted(List::first(vec![(0, 1)])),
                _ => ClientMessage::TakeTrain(self.vehicle()),
            },
        }
    }

    fn packet(&mut self, number: u32, world: f64) -> Vec<u8> {
        let mut writer = SnapshotWriter::new(number, world.max(0.0), world.max(0.0));
        let sound = |value: f64| {
            if value.is_finite() {
                value.clamp(-5e6, 5e6)
            } else {
                0.0
            }
        };
        let position = self.place();
        let position = DVec3::new(sound(position.x), sound(position.y), sound(position.z));
        let time = world + self.rng.range(-1.0, 1.0);
        match self.below(6) {
            4 => writer.add(&Record::Piece(Piece {
                channel: ChannelId::TRAFFIC,
                key: self.below(5),
                count: self.below(100),
                data: Some(Bytes::new(vec![1; 40]).unwrap()),
            })),
            0 | 1 => writer.add(&Record::Train(TrainMotion {
                train: self.vehicle(),
                time,
                track: TrackId(0),
                along: 0.0,
                reversed: false,
                run: self.below(256) as u8,
                travelled: sound(self.number()),
                position,
                speed: self.rng.range(-200.0, 200.0),
                acceleration: 0.0,
            })),
            2 => writer.add(&Record::Levels(Levels {
                vehicle: self.vehicle(),
                time,
                values: List::first(vec![(1, 2)]),
            })),
            3 => writer.add(&Record::Walker(WalkerMotion {
                walker: WalkerId(self.below(6)),
                time,
                frame: if self.below(2) == 0 {
                    Frame::World
                } else {
                    Frame::Vehicle(self.vehicle())
                },
                position,
                yaw: 0.0,
                pitch: 0.0,
                posture: 0,
                action: 0,
            })),
            _ => {
                return Packet::Voice(Voice {
                    from: PlayerId(self.below(4) as u16),
                    way: VoiceWay::Radio {
                        channel: self.below(12) as u8,
                    },
                    distance: 0,
                    talk: 0,
                    number: 0,
                    last: false,
                    data: Bytes::new(vec![0; 50]).unwrap(),
                })
                .encode();
            }
        };
        writer.finish()
    }
}

/// Somebody who doesn't use the client of this crate.
struct Raw {
    conn: ConnId,
    gone: bool,
}

impl Raw {
    /// Says hello and gets into the world like everybody else.
    fn enter(play: &mut Play, number: u8) -> Self {
        let conn = ConnId(1_000_000 + u64::from(number));
        let now = play.net.now;
        let host = &mut play.net.host;
        host.connected(
            conn,
            PeerAddress {
                identity: identity(number),
                place: Some([number; 16]),
            },
            now,
        );
        let hello = Hello {
            build: Line::default(),
            name: Line::default(),
            password: None,
            resume: None,
        };
        host.receive(conn, &ClientMessage::Hello(hello).encode(), now);
        host.receive(conn, &ClientMessage::Ready(manifest("1")).encode(), now);
        play.run(0.1);
        // whatever is in the state, it isn't wanted
        let (host, now) = (&mut play.net.host, play.net.now);
        host.receive(conn, &ClientMessage::StateWanted(List::default()).encode(), now);
        play.run(0.05);
        Self { conn, gone: false }
    }

    fn step(&mut self, play: &mut Play) {
        // the outputs have to be looked at before the virtual net takes them
        play.net.host.set_line(self.conn, 0, None);
        play.step();
    }
}

fn is_closed(host: &mut HostSession, conn: ConnId) -> bool {
    let mut closed = false;
    while let Some(output) = host.next_output() {
        closed |= matches!(output, HostOutput::Close { conn: one, .. } if one == conn);
    }
    closed
}

#[test]
fn no_client_disturbs_the_others() {
    let mut liar = Liar {
        rng: Rng::named(1, "liar"),
        polite: false,
    };
    let mut thrown_out = [0; 2];
    for round in 0..40 {
        liar.polite = round % 2 == 0;
        let mut play = Play::new(
            HostConfig {
                players: 30,
                ..config()
            },
            trains(4, 2),
            round,
        );
        let good = play.enter(1, LineQuality::GOOD);
        play.take(good, 0);
        play.set_speed(Some(good), 0, 10.0);
        play.run(1.0);
        let start = play.games[good].vehicles[&VehicleId(0)].0;
        let mut raw = Raw::enter(&mut play, 100);
        for step in 1..400_u32 {
            let now = play.net.now;
            let world = play.net.host.world_time();
            for _ in 0..3 {
                let mut bytes = liar.message().encode();
                // now and then it's damaged as well
                if !liar.polite && liar.below(60) == 0 && !bytes.is_empty() {
                    let place = liar.below(bytes.len() as u32) as usize;
                    bytes[place] ^= 1 << liar.below(8);
                }
                if liar.polite {
                    ClientMessage::decode(&bytes, false).unwrap();
                }
                play.net.host.receive(raw.conn, &bytes, now);
                let mut bytes = liar.packet(step * 3, world);
                if liar.below(10) == 0 {
                    let place = liar.below(bytes.len() as u32) as usize;
                    bytes[place] ^= 1 << liar.below(8);
                }
                play.net.host.receive_packet(raw.conn, &bytes, now);
            }
            raw.step(&mut play);
            raw.gone = !play
                .net
                .host
                .players()
                .iter()
                .any(|one| one.id != HOST && one.id != play.player(good));
            if raw.gone {
                thrown_out[usize::from(liar.polite)] += 1;
                break;
            }
        }
        // whoever was at it, the good one has their train, and it goes as it went
        assert_eq!(play.session(good).stage(), ClientStage::Playing);
        assert_eq!(play.net.host.simulator(VehicleId(0)), play.player(good));
        assert_eq!(play.games[good].vehicles[&VehicleId(0)].1, 10.0);
        assert!(play.games[good].vehicles[&VehicleId(0)].0 > start);
        assert_eq!(play.net.host.dropped_events(), 0);
        let asked = play.host_log.iter().any(|event| {
            matches!(event, HostEvent::Asked { change, .. }
            if !matches!(change, WorldChange::Event { .. }))
        });
        assert!(!asked, "somebody without a permission was heard");
        // nothing on a channel, no weather, and nobody has hit the train of the good one
        let heard = play
            .host_log
            .iter()
            .any(|event| matches!(event, HostEvent::Note { .. } | HostEvent::Weather(_)));
        assert!(!heard);
        // the consist of the good one is as it was
        assert_eq!(play.net.host.fleet().members(VehicleId(0)).len(), 2);
    }
    // the damaged ones don't last, the polite ones play to the end
    assert!(thrown_out[0] == 20 && thrown_out[1] < 5, "{thrown_out:?}");
}

#[test]
fn a_flood_ends_the_connection() {
    let mut play = Play::new(config(), trains(1, 1), 1);
    let raw = Raw::enter(&mut play, 100);
    let chat = ClientMessage::Chat {
        scope: ChatScope::Everybody,
        text: Line::tidy("spam"),
    }
    .encode();
    let now = play.net.now;
    let mut taken = 0;
    for _ in 0..100_000 {
        play.net.host.receive(raw.conn, &chat, now);
        taken += 1;
        if is_closed(&mut play.net.host, raw.conn) {
            break;
        }
    }
    assert!(taken <= 2001, "{taken}");
    play.step();
    // of all of it a few lines were heard
    let heard = play
        .host_log
        .iter()
        .filter(|event| matches!(event, HostEvent::Chat { .. }))
        .count();
    assert!((1..=5).contains(&heard), "{heard}");
    // datagrams are only dropped
    let raw = Raw::enter(&mut play, 101);
    let now = play.net.now;
    let voice = Liar {
        rng: Rng::named(1, "voice"),
        polite: true,
    }
    .packet(1, now);
    for _ in 0..100_000 {
        play.net.host.receive_packet(raw.conn, &voice, now);
    }
    assert!(!is_closed(&mut play.net.host, raw.conn));
}

#[test]
fn strangers_dont_fill_the_house() {
    let mut play = Play::new(config(), trains(1, 1), 1);
    let mut closed = 0;
    for number in 0..200_u64 {
        let peer = PeerAddress {
            identity: [number as u8; 32],
            place: None,
        };
        play.net.host.connected(ConnId(5000 + number), peer, play.net.now);
        while let Some(output) = play.net.host.next_output() {
            closed += usize::from(matches!(output, HostOutput::Close { .. }));
        }
    }
    assert_eq!(closed, 192);
    // there's room for somebody who says hello
    play.enter(1, LineQuality::GOOD);
    // and the silent ones go after a while
    play.run(11.0);
    assert!(!play.net.host.answer_join(1, true));
    assert_eq!(play.net.host.players().len(), 2);
    // before a hello nothing else is listened to
    let conn = ConnId(9000);
    let peer = PeerAddress {
        identity: [99; 32],
        place: None,
    };
    for first in [
        ClientMessage::Goodbye.encode(),
        vec![0; 5000],
        Vec::new(),
        b"GET / HTTP/1.1\r\n\r\n".to_vec(),
    ] {
        play.net.host.connected(conn, peer, play.net.now);
        play.net.host.receive(conn, &first, play.net.now);
        assert!(is_closed(&mut play.net.host, conn));
    }
}

#[test]
fn a_train_which_leaps_is_not_believed_at_once() {
    let mut play = Play::new(config(), trains(3, 1), 1);
    let (cheat, viewer) = (play.enter(1, LineQuality::GOOD), play.enter(2, LineQuality::GOOD));
    play.take(cheat, 0);
    play.run(1.0);
    // to the train at 200 m, and coupled to it at once
    play.games[cheat].vehicles.get_mut(&VehicleId(0)).unwrap().0 = 10_000.0;
    play.run(0.5);
    assert!(play.place_seen_by(viewer, 0).unwrap() < 1.0);
    let with = Coupling {
        other: VehicleId(2),
        other_end: End::Front,
        flags: 1,
    };
    let couple = WorldChange::Coupling(CouplingChange::Joined {
        vehicle: VehicleId(0),
        end: End::Rear,
        with,
    });
    play.games[cheat].vehicles.get_mut(&VehicleId(0)).unwrap().0 = 200.0;
    play.run(3.0);
    // it's shown there after all, since it says so all the time; but it can't do anything there for now
    assert_eq!(play.place_seen_by(viewer, 0), Some(200.0));
    play.session(cheat).change(couple.clone());
    play.run(1.0);
    assert_eq!(play.net.host.fleet().members(VehicleId(0)).len(), 1);
    play.run(10.0);
    play.session(cheat).change(couple);
    play.run(1.0);
    assert_eq!(play.net.host.fleet().members(VehicleId(0)).len(), 2);
}

#[test]
fn a_client_survives_any_host() {
    let mut rng = Rng::named(3, "bad host");
    for round in 0..300 {
        let mut session = ClientSession::new(client(1), 0.0);
        session.connected(0.0);
        let mut now = 0.0;
        // a host which begins well and then says anything
        let mut host = HostSession::new(config(), 0.0);
        host.set_fleet(trains(3, 2));
        let peer = PeerAddress {
            identity: identity(1),
            place: None,
        };
        host.connected(ConnId(1), peer, 0.0);
        for _ in 0..300 {
            now += 0.02;
            session.update(now);
            while let Some(output) = session.next_output() {
                match output {
                    rsz_net::client::ClientOutput::Message(bytes) => host.receive(ConnId(1), &bytes, now),
                    rsz_net::client::ClientOutput::Packet(bytes) => {
                        host.receive_packet(ConnId(1), &bytes, now)
                    }
                    _ => {}
                }
            }
            host.update(now);
            if host.begin_world() {
                host.finish_world(vec![1, 2, 3]);
            }
            while let Some(output) = host.next_output() {
                let harm = |bytes: &mut Vec<u8>, rng: &mut Rng| {
                    if rng.unit() < 0.02 * f64::from(round % 5) && !bytes.is_empty() {
                        let place = (rng.unit() * bytes.len() as f64) as usize;
                        bytes[place] = rng.next_u64() as u8;
                    }
                };
                match output {
                    HostOutput::Message { mut bytes, .. } => {
                        harm(&mut bytes, &mut rng);
                        session.receive(&bytes, now);
                    }
                    HostOutput::Packet { mut bytes, .. } => {
                        harm(&mut bytes, &mut rng);
                        session.receive_packet(&bytes, now);
                    }
                    HostOutput::Close { .. } => {}
                }
            }
            while let Some(event) = session.next_event() {
                if let ClientEvent::Welcome(_) = event {
                    session.ready(manifest("1"));
                }
            }
        }
        let is_sound = matches!(session.stage(), ClientStage::Playing);
        assert!(is_sound || round % 5 != 0);
    }
    // another program at the same address
    let mut session = ClientSession::new(client(1), 0.0);
    session.connected(0.0);
    session.receive(b"SSH-2.0-OpenSSH_9.6", 0.0);
    let ended = std::iter::from_fn(|| session.next_event()).last();
    assert_eq!(ended, Some(ClientEvent::Ended(Ended::HostNonsense)));
    // another version
    let mut session = ClientSession::new(client(1), 0.0);
    session.connected(0.0);
    session.receive(b"RSZN\x09\0\0\0whatever", 0.0);
    let ended = std::iter::from_fn(|| session.next_event()).last();
    let refusal = Refusal::Version {
        host: 9,
        build: Line::default(),
    };
    assert_eq!(ended, Some(ClientEvent::Ended(Ended::Refused(refusal))));
}
