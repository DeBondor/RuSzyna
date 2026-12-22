// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::fleet::tests::vehicle;
use crate::packet::Packet;
use rsz_core::{Rng, TrackId};

fn motion(train: u32, time: f64, speed: f64, x: f64) -> TrainMotion {
    TrainMotion {
        train: VehicleId(train),
        time,
        track: TrackId(1),
        along: 0.0,
        reversed: false,
        run: 0,
        travelled: speed * time,
        position: DVec3::new(x, 0.0, 0.0),
        speed,
        acceleration: 0.0,
    }
}

fn request(now: f64, points: &[DVec3], limit: f64) -> StreamRequest<'_> {
    StreamRequest {
        now,
        world: now,
        peer: PlayerId(1),
        points,
        backlog: 0,
        round_trip: 0.05,
        limit,
        refresh: f64::INFINITY,
    }
}

struct Side {
    keeper: AckKeeper,
    trains: HashMap<VehicleId, (TrainMotion, u32)>,
    levels: HashMap<(VehicleId, u8), i32>,
    bytes: usize,
}

impl Side {
    fn new() -> Self {
        Self {
            keeper: AckKeeper::default(),
            trains: HashMap::new(),
            levels: HashMap::new(),
            bytes: 0,
        }
    }

    fn take(&mut self, packet: &[u8]) {
        self.bytes += packet.len();
        let Ok(Packet::Snapshot(snapshot)) = Packet::decode(packet) else {
            panic!("not a snapshot");
        };
        assert!(self.keeper.came(snapshot.number));
        for record in snapshot.records {
            match record {
                Record::Train(one) => {
                    let known = self.trains.entry(one.train).or_insert((one, 0));
                    *known = (one, known.1 + 1);
                }
                Record::Levels(one) => {
                    self.levels.extend(
                        one.values
                            .iter()
                            .map(|(number, value)| ((one.vehicle, *number), *value)),
                    );
                }
                Record::Walker(_) => {}
            }
        }
    }
}

fn fleet(count: u32) -> Fleet {
    let mut fleet = Fleet::default();
    fleet.replace((0..count).map(vehicle));
    fleet
}

#[test]
fn near_trains_are_told_of_more_often_and_standing_ones_once() {
    let fleet = fleet(4);
    let (mut board, mut stream, mut side) = (Board::default(), PeerStream::default(), Side::new());
    let here = [DVec3::ZERO];
    for step in 0..1000 {
        let now = f64::from(step) * 0.01;
        for (train, speed, x) in [
            (0, 20.0, 100.0),
            (1, 20.0, 2_000.0),
            (2, 20.0, 30_000.0),
            (3, 0.0, 50.0),
        ] {
            board.set_train(motion(train, now, speed, x), HOST);
        }
        for packet in stream.take(&request(now, &here, 40_000.0), &board, &fleet) {
            side.take(&packet);
        }
        if let Some(ack) = side.keeper.take(None) {
            stream.acknowledge(&ack);
        }
    }
    let count = |train| side.trains[&VehicleId(train)].1;
    assert!((95..=105).contains(&count(0)), "{}", count(0));
    assert!((36..=42).contains(&count(1)), "{}", count(1));
    assert!((18..=21).contains(&count(2)), "{}", count(2));
    assert_eq!(count(3), 1);
    assert_eq!(stream.lost(), 0);
}

const HOST: PlayerId = PlayerId(0);

#[test]
fn the_own_train_is_not_told_back() {
    let fleet = fleet(2);
    let (mut board, mut stream, mut side) = (Board::default(), PeerStream::default(), Side::new());
    board.set_train(motion(0, 1.0, 5.0, 0.0), PlayerId(1));
    board.set_train(motion(1, 1.0, 5.0, 0.0), PlayerId(2));
    board.set_levels(VehicleId(0), 1.0, &[(1, 5)], PlayerId(1));
    for packet in stream.take(&request(1.0, &[], 40_000.0), &board, &fleet) {
        side.take(&packet);
    }
    assert_eq!(side.trains.keys().collect::<Vec<_>>(), [&VehicleId(1)]);
    assert!(side.levels.is_empty());
}

#[test]
fn the_last_word_arrives_though_a_third_is_lost() {
    let fleet = fleet(20);
    let mut line = Rng::named(3, "loss");
    let (mut board, mut stream, mut side) = (Board::default(), PeerStream::default(), Side::new());
    for step in 0..1500 {
        let now = f64::from(step) * 0.01;
        // everything moves for ten seconds and then stands
        if step <= 1000 {
            for train in 0..20 {
                let speed = if step == 1000 { 0.0 } else { 10.0 };
                board.set_train(motion(train, now, speed, f64::from(step)), HOST);
                board.set_levels(VehicleId(train), now, &[(1, step), (2, step / 100), (3, 7)], HOST);
            }
        }
        for packet in stream.take(&request(now, &[DVec3::ZERO], 40_000.0), &board, &fleet) {
            if line.unit() > 0.33 {
                side.take(&packet);
            }
        }
        if let Some(ack) = side.keeper.take(None).filter(|_| line.unit() > 0.33) {
            stream.acknowledge(&ack);
        }
    }
    assert!(stream.lost() > 50);
    for train in 0..20 {
        assert_eq!(side.trains[&VehicleId(train)].0.position.x, 1000.0);
        for (number, value) in [(1, 1000), (2, 10), (3, 7)] {
            assert_eq!(side.levels[&(VehicleId(train), number)], value);
        }
    }
}

#[test]
fn the_limit_holds_and_the_near_ones_go_first() {
    let fleet = fleet(400);
    let (mut board, mut stream, mut side) = (Board::default(), PeerStream::default(), Side::new());
    let mut packets = 0;
    for step in 0..2000 {
        let now = f64::from(step) * 0.01;
        for train in 0..400 {
            board.set_train(motion(train, now, 20.0, f64::from(train) * 100.0), HOST);
        }
        for packet in stream.take(&request(now, &[DVec3::ZERO], 10_000.0), &board, &fleet) {
            side.take(&packet);
            packets += 1;
        }
        if let Some(ack) = side.keeper.take(None) {
            stream.acknowledge(&ack);
        }
    }
    let rate = (side.bytes + packets * PACKET_OVERHEAD) as f64 / 20.0;
    assert!((9_000.0..=10_600.0).contains(&rate), "{rate}");
    let count = |train| side.trains[&VehicleId(train)].1;
    // nobody is forgotten
    assert_eq!(side.trains.len(), 400);
    assert!(count(0) > 3 * count(399), "{} {}", count(0), count(399));
}

#[test]
fn lost_snapshots_make_it_slower() {
    let fleet = fleet(50);
    let (mut board, mut stream) = (Board::default(), PeerStream::default());
    let mut bytes = [0; 2];
    for step in 0..2000 {
        let now = f64::from(step) * 0.01;
        for train in 0..50 {
            board.set_train(motion(train, now, 20.0, 0.0), HOST);
        }
        for packet in stream.take(&request(now, &[DVec3::ZERO], 8_000.0), &board, &fleet) {
            // nothing comes from the tenth second on
            if step < 1000 {
                stream.acknowledge(&Ack {
                    newest: stream.number,
                    mask: u64::MAX,
                    view: None,
                });
            }
            bytes[usize::from(step >= 1000)] += packet.len();
        }
    }
    assert!(bytes[1] < bytes[0] * 2 / 3, "{bytes:?}");
}

#[test]
fn acks_name_what_came_and_doubles_are_noticed() {
    let mut keeper = AckKeeper::default();
    assert!(keeper.came(10) && keeper.came(12) && keeper.came(11));
    assert!(!keeper.came(11) && !keeper.came(12) && !keeper.came(10));
    let ack = keeper.take(None).unwrap();
    assert_eq!((ack.newest, ack.mask), (12, 0b11));
    assert!(keeper.take(None).is_none());
    assert!(keeper.came(76));
    assert_eq!(keeper.take(None).unwrap().mask, 1 << 63);
    assert!(!keeper.came(5));
    assert!(keeper.came(1000));
    assert_eq!(keeper.take(None).unwrap().mask, 0);
    // an ack for what was never sent is of no interest
    let mut stream = PeerStream::default();
    stream.acknowledge(&Ack {
        newest: 500,
        mask: 0,
        view: None,
    });
    assert_eq!(stream.lost(), 0);
}
