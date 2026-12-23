// SPDX-License-Identifier: MPL-2.0
//! Messages as bytes. Reading either gives a whole message with sound numbers, or an error; it never panics and never
//! allocates by a count which was only announced.

use crate::message::*;
use crate::packet::{MAX_COORDINATE, MAX_SPEED, MAX_TIME};
use rsz_core::glam::{DQuat, DVec3};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The largest message, by who sends it. What is larger goes in parts (`BlobBegin`).
pub const MAX_CLIENT_MESSAGE: usize = 96 * 1024;
/// ... and of the host.
pub const MAX_HOST_MESSAGE: usize = 128 * 1024;
/// The largest first message of somebody who hasn't been let in.
pub const MAX_HELLO: usize = 1024;

/// In front of the first message of each side, with the protocol version: the same in every version, so that any two can tell
/// each other apart.
const MAGIC: [u8; 4] = *b"RSZN";

/// Why bytes aren't a message.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WireError {
    #[error("the message is empty")]
    Empty,
    #[error("the message is of {0} bytes, more than it may be")]
    TooLong(usize),
    #[error("there is no kind {0} of messages")]
    Kind(u32),
    #[error("the message is cut short or damaged: {0}")]
    Damaged(#[from] postcard::Error),
    #[error("{0} bytes too many after the message")]
    Rest(usize),
    #[error("a value is out of its range: {0}")]
    Range(&'static str),
    #[error("this isn't RuSzyna")]
    Foreign,
    #[error("protocol version {0} instead of {PROTOCOL_VERSION}")]
    Version(u32),
}

pub(crate) fn check(holds: bool, what: &'static str) -> Result<(), WireError> {
    if holds {
        Ok(())
    } else {
        Err(WireError::Range(what))
    }
}

/// Reads one value which takes all the bytes.
pub(crate) fn whole<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, WireError> {
    let (value, rest) = postcard::take_from_bytes(bytes)?;
    if rest.is_empty() {
        Ok(value)
    } else {
        Err(WireError::Rest(rest.len()))
    }
}

fn encoded<T: Serialize>(first: bool, message: &T) -> Vec<u8> {
    let mut bytes = Vec::new();
    if first {
        bytes.extend_from_slice(&MAGIC);
        bytes.extend_from_slice(&PROTOCOL_VERSION.to_le_bytes());
    }
    // writing into memory can't fail for these types; an empty message is refused by the other side
    postcard::to_extend(message, bytes).unwrap_or_default()
}

/// Takes the magic and the version off the first message of a connection.
fn without_prefix(bytes: &[u8]) -> Result<&[u8], WireError> {
    let (magic, rest) = bytes.split_first_chunk::<4>().ok_or(WireError::Foreign)?;
    let (version, rest) = rest.split_first_chunk::<4>().ok_or(WireError::Foreign)?;
    if *magic != MAGIC {
        return Err(WireError::Foreign);
    }
    match u32::from_le_bytes(*version) {
        PROTOCOL_VERSION => Ok(rest),
        other => Err(WireError::Version(other)),
    }
}

impl ClientMessage {
    /// The message as bytes; a hello with the version in front.
    pub fn encode(&self) -> Vec<u8> {
        encoded(matches!(self, ClientMessage::Hello(_)), self)
    }

    /// `first`: it's the first message of the connection, which has the version in front.
    pub fn decode(bytes: &[u8], first: bool) -> Result<Self, WireError> {
        let most = if first { MAX_HELLO } else { MAX_CLIENT_MESSAGE };
        if bytes.len() > most {
            return Err(WireError::TooLong(bytes.len()));
        }
        let message: Self = whole(if first { without_prefix(bytes)? } else { bytes })?;
        check(first == matches!(message, ClientMessage::Hello(_)), "order")?;
        message.check()?;
        Ok(message)
    }

    fn check(&self) -> Result<(), WireError> {
        match self {
            ClientMessage::Change(change) => change.check(),
            ClientMessage::Operate(operation) => check(operation.value.is_finite(), "value"),
            ClientMessage::BlobBegin(begin) => begin.check(),
            ClientMessage::Contact(contact) => contact.check(),
            _ => Ok(()),
        }
    }
}

impl HostMessage {
    /// `first`: it's the first one of the connection.
    pub fn encode(&self, first: bool) -> Vec<u8> {
        encoded(first, self)
    }

    /// `first`: it's the first message of the connection, which has the version in front.
    pub fn decode(bytes: &[u8], first: bool) -> Result<Self, WireError> {
        if bytes.len() > MAX_HOST_MESSAGE {
            return Err(WireError::TooLong(bytes.len()));
        }
        let message: Self = whole(if first { without_prefix(bytes)? } else { bytes })?;
        message.check()?;
        Ok(message)
    }

    fn check(&self) -> Result<(), WireError> {
        match self {
            HostMessage::Welcome(welcome) => {
                time(welcome.time)?;
                check((0.0..=86_400.0).contains(&welcome.kept_for), "time")?;
                check(welcome.world.is_sound(), "clock")
            }
            HostMessage::Change { change, .. } | HostMessage::OrderRefused { change, .. } => change.check(),
            HostMessage::Operate { operation, .. } => check(operation.value.is_finite(), "value"),
            HostMessage::Clock(world) => check(world.is_sound(), "clock"),
            HostMessage::Weather(news) => news.check(),
            HostMessage::Struck { verdict, felt } => {
                verdict.check()?;
                check(felt.is_finite(), "impulse")
            }
            HostMessage::Fleet { vehicles, .. } => {
                check(vehicles.iter().all(|one| one.is_sound()), "vehicle")
            }
            HostMessage::BlobBegin(begin) => begin.check(),
            _ => Ok(()),
        }
    }
}

fn time(time: f64) -> Result<(), WireError> {
    check((0.0..=MAX_TIME).contains(&time), "time")
}

pub(crate) fn is_place(place: DVec3) -> bool {
    // no comparison holds for what isn't a number
    place.to_array().iter().all(|value| value.abs() <= MAX_COORDINATE)
}

fn is_rotation(rotation: DQuat) -> bool {
    (rotation.length_squared() - 1.0).abs() < 0.01
}

impl WorldChange {
    pub(crate) fn check(&self) -> Result<(), WireError> {
        match self {
            WorldChange::MemCell { values, .. } => {
                check(values.iter().all(|value| value.is_finite()), "value")
            }
            WorldChange::Event { delay, .. } => check((0.0..=1e7).contains(delay), "delay"),
            WorldChange::OffTrack {
                position, rotation, ..
            } => {
                check(is_place(*position), "place")?;
                check(is_rotation(*rotation), "rotation")
            }
            WorldChange::Added { vehicle, .. } => check(vehicle.is_sound(), "vehicle"),
            WorldChange::Weather(command) => crate::weather::check_command(command),
            WorldChange::Moved { along, .. } => check((0.0..=1e7).contains(along), "along"),
            WorldChange::Clock(clock) => check(clock.is_sound(), "clock"),
            _ => Ok(()),
        }
    }
}

impl TrainPlace {
    fn check(&self) -> Result<(), WireError> {
        time(self.time)?;
        check(is_place(self.position), "place")?;
        check((0.0..=1e7).contains(&self.along), "along")?;
        check(self.travelled.abs() <= 1e10, "distance")?;
        check(
            self.speed.abs() <= MAX_SPEED && self.acceleration.abs() <= 1000.0,
            "speed",
        )
    }
}

impl BlobBegin {
    fn check(&self) -> Result<(), WireError> {
        match &self.kind {
            BlobKind::TrainGranted { at, motion, .. } => {
                time(*at)?;
                motion.as_ref().map_or(Ok(()), TrainPlace::check)
            }
            BlobKind::TrainLeft { at, .. }
            | BlobKind::TrainHanded { at, .. }
            | BlobKind::Checkpoint { at, .. } => time(*at),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bounded::{Bytes, Line, List, Text};
    use crate::clock::WorldClock;
    use proptest::prelude::*;
    use rsz_core::{EventId, MemCellId, PlayerId, VehicleId};

    fn hello() -> ClientMessage {
        ClientMessage::Hello(Hello {
            build: Line::tidy("0.1.0"),
            name: Line::tidy("Zażółć"),
            password: None,
            resume: Some(5),
        })
    }

    #[test]
    fn the_first_message_tells_the_version() {
        let bytes = hello().encode();
        assert_eq!(ClientMessage::decode(&bytes, true), Ok(hello()));
        // not as the first one, and nothing else as the first one
        assert!(ClientMessage::decode(&bytes, false).is_err());
        assert!(ClientMessage::decode(&bytes[8..], false).is_err());
        assert_eq!(
            ClientMessage::decode(&ClientMessage::Goodbye.encode(), true),
            Err(WireError::Foreign)
        );
        let mut other = bytes.clone();
        other[4] = 77;
        // whatever follows, it isn't looked at
        other.truncate(10);
        assert_eq!(ClientMessage::decode(&other, true), Err(WireError::Version(77)));
        let refused = HostMessage::Refused(Refusal::Full);
        assert_eq!(HostMessage::decode(&refused.encode(true), true), Ok(refused));
    }

    #[test]
    fn a_message_is_read_as_a_whole() {
        let message = ClientMessage::TakeTrain(VehicleId(300));
        let mut bytes = message.encode();
        assert_eq!(ClientMessage::decode(&bytes, false), Ok(message));
        bytes.push(0);
        assert_eq!(ClientMessage::decode(&bytes, false), Err(WireError::Rest(1)));
        assert!(ClientMessage::decode(&bytes[..1], false).is_err());
        assert!(ClientMessage::decode(&[], false).is_err());
        assert!(matches!(
            ClientMessage::decode(&vec![0; MAX_CLIENT_MESSAGE + 1], false),
            Err(WireError::TooLong(_))
        ));
    }

    #[test]
    fn values_out_of_their_range_are_refused() {
        let sound = WorldChange::MemCell {
            cell: MemCellId(1),
            text: Text::new("x").unwrap(),
            values: [1.0, 2.0],
        };
        assert!(ClientMessage::decode(&ClientMessage::Change(sound).encode(), false).is_ok());
        for bad in [
            WorldChange::MemCell {
                cell: MemCellId(1),
                text: Text::default(),
                values: [f64::NAN, 0.0],
            },
            WorldChange::Event {
                event: EventId(1),
                activator: None,
                delay: -1.0,
                choice: 0,
            },
            WorldChange::OffTrack {
                vehicle: VehicleId(1),
                position: DVec3::splat(f64::INFINITY),
                rotation: DQuat::IDENTITY,
                rests: true,
            },
            WorldChange::OffTrack {
                vehicle: VehicleId(1),
                position: DVec3::ZERO,
                rotation: DQuat::from_xyzw(0.0, 0.0, 0.0, 0.0),
                rests: true,
            },
            WorldChange::Weather(rsz_weather::Command::Text {
                text: "x".repeat(20_000),
                seconds: 0.0,
            }),
            WorldChange::Moved {
                vehicle: VehicleId(1),
                track: rsz_core::TrackId(1),
                along: f64::INFINITY,
                reversed: false,
            },
            WorldChange::Clock(WorldClock {
                speed: 1e9,
                ..WorldClock::default()
            }),
        ] {
            let client = ClientMessage::Change(bad.clone()).encode();
            assert!(
                matches!(ClientMessage::decode(&client, false), Err(WireError::Range(_))),
                "{bad:?}"
            );
            let host = HostMessage::Change {
                by: PlayerId(0),
                change: bad,
            }
            .encode(false);
            assert!(matches!(
                HostMessage::decode(&host, false),
                Err(WireError::Range(_))
            ));
        }
    }

    #[test]
    fn the_largest_messages_fit() {
        let whole = ClientMessage::BlobPart(Bytes::new(vec![0; BLOB_PART]).unwrap());
        assert!(ClientMessage::decode(&whole.encode(), false).is_ok());
        let part = crate::content::Part {
            kind: crate::content::PartKind::Addon,
            name: Line::tidy(&"x".repeat(96)),
            version: Line::tidy(&"x".repeat(32)),
            hash: [255; 16],
        };
        let manifest = crate::content::Manifest {
            parts: List::first(vec![part; 1000]),
        };
        let bytes = ClientMessage::Ready(manifest).encode();
        assert!(
            bytes.len() <= MAX_CLIENT_MESSAGE && ClientMessage::decode(&bytes, false).is_ok(),
            "{}",
            bytes.len()
        );
    }

    #[test]
    fn the_password_is_not_told() {
        let proof = password_proof("tajne", &[1; 32], &[2; 32]);
        assert_eq!(proof, password_proof(" tajne ", &[1; 32], &[2; 32]));
        assert_ne!(proof, password_proof("Tajne", &[1; 32], &[2; 32]));
        assert_ne!(proof, password_proof("tajne", &[1; 32], &[3; 32]));
        assert_ne!(proof, password_proof("tajne", &[3; 32], &[2; 32]));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]
        #[test]
        fn garbage_is_read_without_a_panic(kind in 0_u8..32, inner in 0_u8..18, bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
            let mut message = vec![kind, inner];
            message.extend_from_slice(&bytes);
            for bytes in [&bytes, &message] {
                let _ = ClientMessage::decode(bytes, true);
                let _ = HostMessage::decode(bytes, true);
                if let Ok(read) = ClientMessage::decode(bytes, false) {
                    prop_assert!(ClientMessage::decode(&read.encode(), false).is_ok());
                }
                if let Ok(read) = HostMessage::decode(bytes, false) {
                    prop_assert!(HostMessage::decode(&read.encode(false), false).is_ok());
                }
                let mut first = b"RSZN\x02\0\0\0".to_vec();
                first.extend_from_slice(bytes);
                let _ = ClientMessage::decode(&first, true);
                let _ = HostMessage::decode(&first, true);
            }
        }
    }
}
