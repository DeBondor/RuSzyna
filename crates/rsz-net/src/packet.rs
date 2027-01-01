// SPDX-License-Identifier: MPL-2.0
//! What goes in datagrams: worth nothing once something newer is there, so it may be lost, doubled or overtaken. Each
//! packet can be understood by itself.
//!
//! Quantities are rounded to whole millimetres, centimetres and tenths of a millisecond, and written as short as they are:
//! a train takes about 30 bytes, a person 16. Rounding again changes nothing, so the host passes on what it was told.

use crate::bounded::{Bytes, List};
use crate::channel::Piece;
use crate::wire::{WireError, check, whole};
use rsz_core::glam::DVec3;
use rsz_core::{Frame, PlayerId, TrackId, VehicleId, WalkerId};
use serde::{Deserialize, Serialize};

/// The largest packet which is made: it has to fit into one datagram on every line.
pub const MAX_PACKET: usize = 1100;
/// The largest one which is read.
pub const MAX_PACKET_READ: usize = 1500;
/// The most values of the levels of a vehicle in one record.
pub const MAX_LEVELS: usize = 96;
/// The most bytes in a frame of a voice: 20 ms of a good voice codec take a third of it.
pub const MAX_VOICE: usize = 320;
/// Nothing is further from the origin than this, m.
pub const MAX_COORDINATE: f64 = 5e6;
/// Nothing is faster than this, m/s.
pub const MAX_SPEED: f64 = 200.0;
/// No session lasts longer than this, s.
pub const MAX_TIME: f64 = 1e8;

const TICKS: f64 = 10_000.0;

/// Where a train was and how it moved. A train is named after one of its vehicles, the reference vehicle (`Fleet::train_of`);
/// the others follow from the consist and the tracks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrainMotion {
    pub train: VehicleId,
    /// The time of the world it was so at, s.
    pub time: f64,
    /// The track the middle of the reference vehicle was on, and how far from the beginning of the track, m.
    pub track: TrackId,
    pub along: f64,
    /// The front of the reference vehicle looks to the beginning of the track.
    pub reversed: bool,
    /// Another number each time `travelled` begins anew or the train is put somewhere else.
    pub run: u8,
    /// How far the train has gone since then, m; less when it goes backwards.
    pub travelled: f64,
    /// The middle of the reference vehicle in the world, m.
    pub position: DVec3,
    /// Positive towards the front of the reference vehicle, m/s.
    pub speed: f64,
    /// m/s2
    pub acceleration: f64,
}

/// Values of a vehicle which change all the time (pressures, currents, needles), by numbers which only the simulation knows.
/// What is switched (lights, doors) goes by the ordered way: `WorldChange::Vehicle`.
#[derive(Clone, Debug, PartialEq)]
pub struct Levels {
    pub vehicle: VehicleId,
    /// The time of the world, s.
    pub time: f64,
    /// Those which have changed.
    pub values: List<(u8, i32), MAX_LEVELS>,
}

/// Where a person on foot was. In a vehicle the place is measured from the vehicle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WalkerMotion {
    pub walker: WalkerId,
    /// The time of the session it was so at, s: people walk on while the world stands in a pause.
    pub time: f64,
    pub frame: Frame,
    /// The feet, m.
    pub position: DVec3,
    /// Radians.
    pub yaw: f64,
    pub pitch: f64,
    /// Standing, crouching, sitting and so on: a number of the game.
    pub posture: u8,
    /// What they are doing: a number of the game. The simulations have the number of a seat or a ladder in it, and whether a torch is lit.
    pub action: u8,
}

/// One thing in a snapshot.
#[derive(Clone, Debug, PartialEq)]
pub enum Record {
    Train(TrainMotion),
    Levels(Levels),
    Walker(WalkerMotion),
    /// Only from the host.
    Piece(Piece),
}

/// Records which go together.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub number: u32,
    pub records: Vec<Record>,
}

/// Which snapshots have come: the newest one, and by the bits of the mask those before it (bit 0: the one right before).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ack {
    pub newest: u32,
    pub mask: u64,
    /// What the player looks at, if not from their own person or train: whole metres.
    pub view: Option<[i32; 3]>,
}

/// How a voice goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoiceWay {
    /// Through the air, to those who stand near.
    Near,
    /// To everybody aboard the same train.
    Train,
    Radio {
        channel: u8,
    },
}

/// A frame of what somebody says. The sound is what the encoder made of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Voice {
    /// Filled in by the host.
    pub from: PlayerId,
    pub way: VoiceWay,
    /// Filled in by the host for each listener: how far away the one who speaks is, m.
    pub distance: u32,
    /// Another number each time the button is pressed, and the number of the frame within it, from 0.
    pub talk: u16,
    pub number: u16,
    /// The button was let go of.
    pub last: bool,
    pub data: Bytes<MAX_VOICE>,
}

/// Everything which goes in a datagram.
#[derive(Clone, Debug, PartialEq)]
pub enum Packet {
    Snapshot(Snapshot),
    Ack(Ack),
    /// The clock of the sender, sent back as it is.
    Ping {
        sent: f64,
    },
    /// ... and the time of the session at the host.
    Pong {
        sent: f64,
        session: f64,
    },
    Voice(Voice),
}

#[derive(Serialize, Deserialize)]
struct TrainWire {
    train: VehicleId,
    late: i32,
    track: TrackId,
    along: u32,
    flags: u8,
    run: u8,
    travelled: i64,
    position: [i32; 3],
    speed: i32,
    acceleration: i16,
}

#[derive(Serialize, Deserialize)]
struct WalkerWire {
    walker: WalkerId,
    late: i32,
    /// 0: the world, otherwise the vehicle and one more.
    frame: u64,
    position: [i32; 3],
    yaw: u8,
    pitch: i8,
    posture: u8,
    action: u8,
}

#[derive(Serialize, Deserialize)]
struct LevelsWire {
    vehicle: VehicleId,
    late: i32,
    values: List<(u8, i32), MAX_LEVELS>,
}

fn centimetres(place: DVec3) -> [i32; 3] {
    // a number which isn't one becomes zero, and a too large one the largest
    place.to_array().map(|value| (value * 100.0).round() as i32)
}

fn place(centimetres: [i32; 3], most: f64) -> Result<DVec3, WireError> {
    let place = DVec3::from_array(centimetres.map(|value| f64::from(value) / 100.0));
    check(place.abs().max_element() <= most, "place")?;
    Ok(place)
}

fn ticks(time: f64) -> u64 {
    (time * TICKS).round() as u64
}

fn time_of(base: u64, late: i32) -> Result<f64, WireError> {
    let time = base
        .checked_add_signed(-i64::from(late))
        .ok_or(WireError::Range("time"))? as f64
        / TICKS;
    check(time <= MAX_TIME, "time")?;
    Ok(time)
}

const SNAPSHOT: u8 = 1;
const ACK: u8 = 2;
const PING: u8 = 3;
const PONG: u8 = 4;
const VOICE: u8 = 5;

const TRAIN: u8 = 1;
const LEVELS: u8 = 2;
const WALKER: u8 = 3;
const PIECE: u8 = 4;

fn append<T: Serialize>(bytes: &mut Vec<u8>, value: &T) {
    let taken = std::mem::take(bytes);
    // writing into memory can't fail for these types; if it did, the packet would be a broken one, which the other side drops
    *bytes = postcard::to_extend(value, taken).unwrap_or_default();
}

/// Puts records together to packets which fit into a datagram.
pub struct SnapshotWriter {
    bytes: Vec<u8>,
    base: u64,
    session: u64,
    start: usize,
    scratch: Vec<u8>,
}

impl SnapshotWriter {
    /// `world` and `session`: the times about those of the records.
    pub fn new(number: u32, world: f64, session: f64) -> Self {
        let (base, session) = (ticks(world), ticks(session));
        let mut bytes = vec![SNAPSHOT];
        // mostly both go on together
        append(&mut bytes, &(number, base, session.wrapping_sub(base) as i64));
        Self {
            start: bytes.len(),
            bytes,
            base,
            session,
            scratch: Vec::new(),
        }
    }

    /// Adds a record. Returns how many bytes it took, or none if it doesn't fit in any more.
    pub fn add(&mut self, record: &Record) -> Option<usize> {
        self.scratch.clear();
        let since = |base: u64, time: f64| {
            (base as i64)
                .saturating_sub(ticks(time) as i64)
                .clamp(-i64::from(i32::MAX), i64::from(i32::MAX)) as i32
        };
        let late = |time: f64| since(self.base, time);
        match record {
            Record::Train(one) => {
                self.scratch.push(TRAIN);
                append(
                    &mut self.scratch,
                    &TrainWire {
                        train: one.train,
                        late: late(one.time),
                        track: one.track,
                        along: (one.along * 1000.0).round() as u32,
                        flags: u8::from(one.reversed),
                        run: one.run,
                        travelled: (one.travelled * 1000.0).round() as i64,
                        position: centimetres(one.position),
                        speed: (one.speed * 1000.0).round() as i32,
                        acceleration: (one.acceleration * 100.0).round() as i16,
                    },
                );
            }
            Record::Levels(one) => {
                self.scratch.push(LEVELS);
                append(
                    &mut self.scratch,
                    &LevelsWire {
                        vehicle: one.vehicle,
                        late: late(one.time),
                        values: one.values.clone(),
                    },
                );
            }
            Record::Walker(one) => {
                self.scratch.push(WALKER);
                let turn = one.yaw.rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU;
                append(
                    &mut self.scratch,
                    &WalkerWire {
                        walker: one.walker,
                        late: since(self.session, one.time),
                        frame: match one.frame {
                            Frame::World => 0,
                            Frame::Vehicle(vehicle) => u64::from(vehicle.0) + 1,
                        },
                        position: centimetres(one.position),
                        yaw: ((turn * 256.0).round() as u16 % 256) as u8,
                        pitch: (one.pitch / std::f64::consts::FRAC_PI_2 * 127.0).round() as i8,
                        posture: one.posture,
                        action: one.action,
                    },
                );
            }
            Record::Piece(one) => {
                self.scratch.push(PIECE);
                append(&mut self.scratch, one);
            }
        }
        if self.bytes.len() + self.scratch.len() > MAX_PACKET {
            return None;
        }
        self.bytes.extend_from_slice(&self.scratch);
        Some(self.scratch.len())
    }

    /// Whether nothing is in it yet.
    pub fn is_empty(&self) -> bool {
        self.bytes.len() == self.start
    }

    /// The snapshot as the contents of a datagram.
    pub fn finish(self) -> Vec<u8> {
        self.bytes
    }
}

impl Packet {
    /// The packet as the contents of a datagram.
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        match self {
            Packet::Snapshot(snapshot) => {
                let newest = |of_walkers: bool| {
                    snapshot
                        .records
                        .iter()
                        .filter(|one| matches!(one, Record::Walker(_)) == of_walkers)
                        .map(Record::time)
                        .fold(0.0, f64::max)
                };
                let mut writer = SnapshotWriter::new(snapshot.number, newest(false), newest(true));
                for record in &snapshot.records {
                    writer.add(record);
                }
                return writer.finish();
            }
            Packet::Ack(ack) => {
                bytes.push(ACK);
                append(&mut bytes, ack);
            }
            Packet::Ping { sent } => {
                bytes.push(PING);
                append(&mut bytes, sent);
            }
            Packet::Pong { sent, session } => {
                bytes.push(PONG);
                append(&mut bytes, &(sent, session));
            }
            Packet::Voice(voice) => {
                bytes.push(VOICE);
                append(&mut bytes, voice);
            }
        }
        bytes
    }

    /// Reads a packet: all of it or nothing.
    pub fn decode(bytes: &[u8]) -> Result<Self, WireError> {
        check(bytes.len() <= MAX_PACKET_READ, "length")?;
        let (kind, rest) = bytes.split_first().ok_or(WireError::Empty)?;
        match *kind {
            SNAPSHOT => Self::snapshot(rest),
            ACK => {
                let ack: Ack = whole(rest)?;
                let near = |view: [i32; 3]| {
                    view.iter()
                        .all(|value| f64::from(value.unsigned_abs()) <= MAX_COORDINATE)
                };
                check(ack.view.is_none_or(near), "view")?;
                Ok(Packet::Ack(ack))
            }
            PING => {
                let sent: f64 = whole(rest)?;
                check(sent.is_finite(), "time")?;
                Ok(Packet::Ping { sent })
            }
            PONG => {
                let (sent, session): (f64, f64) = whole(rest)?;
                check(sent.is_finite() && (0.0..=MAX_TIME).contains(&session), "time")?;
                Ok(Packet::Pong { sent, session })
            }
            VOICE => Ok(Packet::Voice(whole(rest)?)),
            other => Err(WireError::Kind(u32::from(other))),
        }
    }

    fn snapshot(bytes: &[u8]) -> Result<Self, WireError> {
        let ((number, base, ahead), mut rest): ((u32, u64, i64), _) = postcard::take_from_bytes(bytes)?;
        let session = base.wrapping_add(ahead as u64);
        // the length of the packet bounds the records
        let mut records = Vec::new();
        while let Some((kind, body)) = rest.split_first() {
            let record;
            (record, rest) = match *kind {
                TRAIN => {
                    let (wire, rest): (TrainWire, _) = postcard::take_from_bytes(body)?;
                    (Record::Train(wire.read(base)?), rest)
                }
                LEVELS => {
                    let (wire, rest): (LevelsWire, _) = postcard::take_from_bytes(body)?;
                    let time = time_of(base, wire.late)?;
                    let levels = Levels {
                        vehicle: wire.vehicle,
                        time,
                        values: wire.values,
                    };
                    (Record::Levels(levels), rest)
                }
                WALKER => {
                    let (wire, rest): (WalkerWire, _) = postcard::take_from_bytes(body)?;
                    (Record::Walker(wire.read(session)?), rest)
                }
                PIECE => {
                    let (piece, rest): (Piece, _) = postcard::take_from_bytes(body)?;
                    (Record::Piece(piece), rest)
                }
                other => return Err(WireError::Kind(u32::from(other))),
            };
            records.push(record);
        }
        Ok(Packet::Snapshot(Snapshot { number, records }))
    }
}

impl Record {
    /// The time the record is of: of the world, for a person of the session. A piece has none.
    pub fn time(&self) -> f64 {
        match self {
            Record::Train(one) => one.time,
            Record::Levels(one) => one.time,
            Record::Walker(one) => one.time,
            Record::Piece(_) => 0.0,
        }
    }
}

impl TrainWire {
    fn read(self, base: u64) -> Result<TrainMotion, WireError> {
        let motion = TrainMotion {
            train: self.train,
            time: time_of(base, self.late)?,
            track: self.track,
            along: f64::from(self.along) / 1000.0,
            reversed: self.flags & 1 != 0,
            run: self.run,
            travelled: self.travelled as f64 / 1000.0,
            position: place(self.position, MAX_COORDINATE)?,
            speed: f64::from(self.speed) / 1000.0,
            acceleration: f64::from(self.acceleration) / 100.0,
        };
        check(motion.speed.abs() <= MAX_SPEED, "speed")?;
        check(motion.travelled.abs() <= 1e10, "distance")?;
        Ok(motion)
    }
}

impl WalkerWire {
    fn read(self, base: u64) -> Result<WalkerMotion, WireError> {
        let frame = match self.frame.checked_sub(1) {
            None => Frame::World,
            Some(vehicle) => Frame::Vehicle(VehicleId(
                u32::try_from(vehicle).map_err(|_| WireError::Range("vehicle"))?,
            )),
        };
        let most = if frame == Frame::World {
            MAX_COORDINATE
        } else {
            100.0
        };
        Ok(WalkerMotion {
            walker: self.walker,
            time: time_of(base, self.late)?,
            frame,
            position: place(self.position, most)?,
            yaw: f64::from(self.yaw) / 256.0 * std::f64::consts::TAU,
            pitch: f64::from(self.pitch) / 127.0 * std::f64::consts::FRAC_PI_2,
            posture: self.posture,
            action: self.action,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    pub(crate) fn train(number: u32, time: f64) -> TrainMotion {
        TrainMotion {
            train: VehicleId(number),
            time,
            track: TrackId(1234),
            along: 345.678,
            reversed: true,
            run: 3,
            travelled: -12_345.678,
            position: DVec3::new(-120_000.12, 210.0, 80_000.34),
            speed: 33.333,
            acceleration: -0.25,
        }
    }

    fn walker(frame: Frame) -> WalkerMotion {
        WalkerMotion {
            walker: WalkerId(7),
            time: 699.98,
            frame,
            position: DVec3::new(1.25, 0.9, -8.0),
            yaw: std::f64::consts::PI,
            pitch: 0.0,
            posture: 2,
            action: 9,
        }
    }

    #[test]
    fn a_snapshot_is_short_and_comes_as_it_went() {
        let mut writer = SnapshotWriter::new(70_000, 100.0, 700.0);
        let sizes = [
            writer.add(&Record::Train(train(300, 99.95))).unwrap(),
            writer
                .add(&Record::Walker(walker(Frame::Vehicle(VehicleId(300)))))
                .unwrap(),
        ];
        assert!(sizes[0] <= 34 && sizes[1] <= 16, "{sizes:?}");
        let bytes = writer.finish();
        let packet = Packet::decode(&bytes).unwrap();
        let expected = Packet::Snapshot(Snapshot {
            number: 70_000,
            records: vec![
                Record::Train(train(300, 99.95)),
                Record::Walker(walker(Frame::Vehicle(VehicleId(300)))),
            ],
        });
        assert_eq!(packet, expected);
        // told on by the host it stays the same
        assert_eq!(Packet::decode(&packet.encode()).unwrap(), expected);
    }

    #[test]
    fn a_packet_is_never_too_long() {
        let mut writer = SnapshotWriter::new(1, 5.0, 5.0);
        let count = (0..1000)
            .take_while(|i| writer.add(&Record::Train(train(*i, 5.0))).is_some())
            .count();
        assert!((30..45).contains(&count), "{count}");
        assert!(writer.finish().len() <= MAX_PACKET);
        let voice = Voice {
            from: PlayerId(u16::MAX),
            way: VoiceWay::Radio { channel: 255 },
            distance: u32::MAX,
            talk: u16::MAX,
            number: u16::MAX,
            last: true,
            data: Bytes::new(vec![0; MAX_VOICE]).unwrap(),
        };
        let bytes = Packet::Voice(voice.clone()).encode();
        assert!(bytes.len() <= MAX_PACKET);
        assert_eq!(Packet::decode(&bytes), Ok(Packet::Voice(voice)));
    }

    #[test]
    fn numbers_which_cannot_be_are_refused() {
        for bad in [
            TrainMotion {
                speed: 500.0,
                ..train(1, 5.0)
            },
            TrainMotion {
                position: DVec3::new(1e7, 0.0, 0.0),
                ..train(1, 5.0)
            },
            TrainMotion {
                time: 1e9,
                ..train(1, 5.0)
            },
        ] {
            let bytes = Packet::Snapshot(Snapshot {
                number: 1,
                records: vec![Record::Train(bad)],
            })
            .encode();
            assert!(
                matches!(Packet::decode(&bytes), Err(WireError::Range(_))),
                "{bad:?}"
            );
        }
        // what isn't a number doesn't get on the wire at all
        let strange = TrainMotion {
            speed: f64::NAN,
            position: DVec3::NAN,
            ..train(1, 5.0)
        };
        let bytes = Packet::Snapshot(Snapshot {
            number: 1,
            records: vec![Record::Train(strange)],
        })
        .encode();
        assert!(Packet::decode(&bytes).is_ok());
        assert!(Packet::decode(&Packet::Ping { sent: f64::NAN }.encode()).is_err());
        assert!(
            Packet::decode(
                &Packet::Pong {
                    sent: 0.0,
                    session: f64::INFINITY
                }
                .encode()
            )
            .is_err()
        );
        let far = WalkerMotion {
            position: DVec3::new(500.0, 0.0, 0.0),
            ..walker(Frame::Vehicle(VehicleId(1)))
        };
        let bytes = Packet::Snapshot(Snapshot {
            number: 1,
            records: vec![Record::Walker(far)],
        })
        .encode();
        assert!(Packet::decode(&bytes).is_err());
    }

    proptest! {
        #[test]
        fn garbage_is_read_without_a_panic(bytes in proptest::collection::vec(any::<u8>(), 0..1600)) {
            let _ = Packet::decode(&bytes);
            for kind in 1..=5 {
                let mut bytes = bytes.clone();
                if let Some(first) = bytes.first_mut() { *first = kind; }
                if let Ok(packet) = Packet::decode(&bytes) {
                    // whatever was understood can be told on
                    prop_assert!(Packet::decode(&packet.encode()).is_ok());
                }
            }
        }

        #[test]
        fn a_damaged_snapshot_is_read_or_refused(place in 0_usize..60, value in any::<u8>(), cut in 0_usize..60) {
            let snapshot = Packet::Snapshot(Snapshot { number: 9, records: vec![Record::Train(train(5, 50.0)), Record::Walker(walker(Frame::World))] });
            let mut bytes = snapshot.encode();
            let place = place % bytes.len();
            bytes[place] = value;
            let _ = Packet::decode(&bytes);
            bytes.truncate(cut);
            let _ = Packet::decode(&bytes);
        }
    }
}
