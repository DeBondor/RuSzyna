// SPDX-License-Identifier: MPL-2.0
//! What others need to know of a person, in as few bytes as possible: 11 to 19 for one state,
//! and never more than 26.
//!
//! A place in a vehicle is measured from its middle and sent to 2 mm, so it is as exact at 160 km/h as at a stop.

use crate::body::Body;
use crate::person::{After, Mode, Walker, wrap};
use crate::world::{LadderRef, SeatRef};
use rsz_core::glam::{DQuat, DVec3};
use rsz_core::{Frame, VehicleId};
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};

/// What the body of a person does, for those who only see it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Posture {
    /// On the feet, walking or standing.
    #[default]
    Ground,
    /// Jumping or falling.
    Air,
    /// Pulling themselves up onto something, or on the way into or out of a seat.
    Moving,
    /// On a ladder of the frame they are in.
    Ladder(u16),
    /// In a seat of the vehicle they are in.
    Sitting(u16),
}

/// A person as others see them, and as it is sent. Everything is measured in the frame.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WalkState {
    /// What the place and the speed are in.
    pub frame: Frame,
    /// The feet.
    pub position: DVec3,
    /// m/s
    pub velocity: DVec3,
    /// As in [`Walker::yaw`].
    pub yaw: f64,
    /// Up is positive, radians.
    pub pitch: f64,
    /// From the feet to the top of the head, m.
    pub height: f64,
    /// On what the person is.
    pub posture: Posture,
}

/// Why a state which came over the network can't be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StateError {
    /// There were fewer bytes than the first ones promise, only this many.
    #[error("the state of a person ends after {0} bytes, before all of it was read")]
    Short(usize),
    /// A byte which means nothing.
    #[error("byte {at} of the state of a person is {found}, which no version of it uses")]
    Unknown {
        /// Counted from 0.
        at: usize,
        /// Its value.
        found: u8,
    },
}

/// m for one step of a place.
const PLACE: f64 = 0.002;
/// m/s for one step of a slow velocity, which takes a byte.
const SLOW: f64 = 0.05;
/// m/s for one step of a fast one, which takes two.
const FAST: f64 = 0.01;
const PITCH: f64 = 0.0125;
/// m for one step of the height of a body.
const HEIGHT: f64 = 0.01;

// the bits of the first byte
const VEHICLE: u8 = 1;
const MOVES: u8 = 2;
const IS_FAST: u8 = 4;
const BENT: u8 = 8;
const POSTURE: u32 = 4;

/// The height of a standing person, which isn't sent.
fn upright() -> f64 {
    Body::default().height
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], StateError> {
        let end = self.at + N;
        let found = self.bytes.get(self.at..end).and_then(|b| b.try_into().ok());
        self.at = end;
        found.ok_or(StateError::Short(self.bytes.len()))
    }

    fn small(&mut self) -> Result<f64, StateError> {
        Ok(f64::from(i8::from_le_bytes(self.take()?)))
    }

    fn short(&mut self) -> Result<f64, StateError> {
        Ok(f64::from(i16::from_le_bytes(self.take()?)))
    }

    fn long(&mut self) -> Result<f64, StateError> {
        Ok(f64::from(i32::from_le_bytes(self.take()?)))
    }

    /// A number in groups of seven bits, the lowest first.
    fn number(&mut self) -> Result<u32, StateError> {
        let mut n = 0_u32;
        for shift in [0, 7, 14, 21, 28] {
            let [b] = self.take()?;
            if shift == 28 && b > 15 {
                return Err(StateError::Unknown {
                    at: self.at - 1,
                    found: b,
                });
            }
            n |= u32::from(b & 127) << shift;
            if b < 128 {
                break;
            }
        }
        Ok(n)
    }
}

fn put_number(out: &mut Vec<u8>, mut n: u32) {
    while n > 127 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

impl WalkState {
    /// Writes the state at the end of `out`. A place further than 65 m from the middle of its vehicle, or 4000 km from the
    /// middle of the world, comes out at that border.
    pub fn write(&self, out: &mut Vec<u8>) {
        // `as` keeps to the range of the integer and makes 0 of what is no number
        let fast = self.velocity.abs().max_element() > 6.0;
        let moves = self.velocity.abs().max_element() >= 0.5 * SLOW;
        let bent = (self.height - upright()).abs() >= 0.5 * HEIGHT;
        let (posture, number) = match self.posture {
            Posture::Ground => (0, None),
            Posture::Air => (1, None),
            Posture::Moving => (2, None),
            Posture::Ladder(n) => (3, Some(n)),
            Posture::Sitting(n) => (4, Some(n)),
        };
        let mut first = posture << POSTURE;
        let vehicle = match self.frame {
            Frame::World => None,
            Frame::Vehicle(id) => Some(id),
        };
        for (bit, set) in [
            (VEHICLE, vehicle.is_some()),
            (MOVES, moves),
            (IS_FAST, moves && fast),
            (BENT, bent),
        ] {
            first |= if set { bit } else { 0 };
        }
        out.push(first);
        let place = (self.position / PLACE).round().to_array();
        match vehicle {
            Some(id) => {
                put_number(out, id.0);
                for p in place {
                    out.extend((p as i16).to_le_bytes());
                }
            }
            None => {
                for p in place {
                    out.extend((p as i32).to_le_bytes());
                }
            }
        }
        let yaw = (wrap(self.yaw) / TAU * 65536.0).round() as i32 as u16;
        out.extend(yaw.to_le_bytes());
        out.extend(((self.pitch / PITCH).round() as i8).to_le_bytes());
        if moves {
            for v in self.velocity.to_array() {
                if fast {
                    out.extend(((v / FAST).round() as i16).to_le_bytes());
                } else {
                    out.extend(((v / SLOW).round() as i8).to_le_bytes());
                }
            }
        }
        if bent {
            out.push((self.height / HEIGHT).round() as u8);
        }
        if let Some(n) = number {
            put_number(out, u32::from(n));
        }
    }

    /// Reads a state from the beginning of `bytes`, and tells how many of them it took. Whatever the bytes are, the numbers which
    /// come out are finite; whether the place makes sense is for [`crate::check::Checker`].
    pub fn read(bytes: &[u8]) -> Result<(Self, usize), StateError> {
        let mut r = Reader { bytes, at: 0 };
        let [first] = r.take()?;
        let unknown = StateError::Unknown { at: 0, found: first };
        if first & 128 != 0 || (first & IS_FAST != 0 && first & MOVES == 0) {
            return Err(unknown);
        }
        let (frame, position) = if first & VEHICLE != 0 {
            let id = VehicleId(r.number()?);
            (Frame::Vehicle(id), [r.short()?, r.short()?, r.short()?])
        } else {
            (Frame::World, [r.long()?, r.long()?, r.long()?])
        };
        let yaw = r.short()? / 65536.0 * TAU;
        let pitch = (r.small()? * PITCH).clamp(-1.5, 1.5);
        let velocity = if first & MOVES == 0 {
            [0.0; 3]
        } else if first & IS_FAST != 0 {
            [r.short()? * FAST, r.short()? * FAST, r.short()? * FAST]
        } else {
            [r.small()? * SLOW, r.small()? * SLOW, r.small()? * SLOW]
        };
        let height = if first & BENT != 0 {
            let [h] = r.take()?;
            (f64::from(h) * HEIGHT).clamp(0.5, 2.2)
        } else {
            upright()
        };
        let mut number = || {
            let at = r.at;
            let n = r.number()?;
            u16::try_from(n).map_err(|_| StateError::Unknown {
                at,
                found: bytes.get(at).copied().unwrap_or(0),
            })
        };
        let posture = match first >> POSTURE {
            0 => Posture::Ground,
            1 => Posture::Air,
            2 => Posture::Moving,
            3 => Posture::Ladder(number()?),
            4 => Posture::Sitting(number()?),
            _ => return Err(unknown),
        };
        let state = Self {
            frame,
            position: DVec3::from_array(position) * PLACE,
            velocity: DVec3::from_array(velocity),
            yaw,
            pitch,
            height,
            posture,
        };
        Ok((state, r.at))
    }

    /// Whether all of it are numbers, and an angle is an angle.
    pub fn is_finite(&self) -> bool {
        self.position.is_finite()
            && self.velocity.is_finite()
            && self.pitch.is_finite()
            && self.height.is_finite()
            && self.yaw.abs() <= 2.0 * PI
    }
}

impl Walker {
    /// What others need to know of this person.
    pub fn state(&self) -> WalkState {
        WalkState {
            frame: self.frame,
            position: self.position,
            velocity: self.velocity,
            yaw: self.yaw,
            pitch: self.pitch,
            height: self.height,
            posture: match self.mode {
                Mode::Ground => Posture::Ground,
                Mode::Air => Posture::Air,
                Mode::Shift(_) => Posture::Moving,
                Mode::Ladder(l) => Posture::Ladder(l.ladder),
                Mode::Sitting(s) => Posture::Sitting(s.seat),
            },
        }
    }

    /// Somebody as a state tells of them. Who was in the middle of climbing stands, or falls, from where they were.
    pub fn from_state(state: &WalkState, body: &Body) -> Self {
        let mut w = Self::new(state.frame, state.position, state.yaw, body);
        w.velocity = state.velocity;
        w.pitch = state.pitch;
        w.height = state.height.clamp(0.5, body.height.max(0.5));
        w.eye = w.height - body.eye_below_top;
        w.mode = match (state.posture, state.frame) {
            (Posture::Ground, _) => Mode::Ground,
            (Posture::Ladder(ladder), frame) => Mode::Ladder(LadderRef { frame, ladder }),
            (Posture::Sitting(seat), Frame::Vehicle(vehicle)) => Mode::Sitting(SeatRef { vehicle, seat }),
            _ => Mode::Air,
        };
        w
    }

    /// Takes over another state of the same person, but keeps the view where it was: it goes over to the new one smoothly.
    pub(crate) fn keep_view_of(&mut self, was: &Walker, relative: &rsz_core::Pose) {
        let eyes = was.eyes();
        self.keep_eyes(&rsz_core::Pose {
            position: relative.to_parent(eyes.position),
            rotation: relative.rotation * eyes.rotation,
        });
        // somebody put far away is there at once
        if relative.to_parent(was.position).distance(self.position) > 2.0 {
            self.sway = DVec3::ZERO;
            self.tilt = DQuat::IDENTITY;
        }
    }

    /// The seat or ladder this person is on the way to, or holds.
    pub fn goal(&self) -> Option<After> {
        match self.mode {
            Mode::Shift(s) => Some(s.then),
            Mode::Ladder(l) => Some(After::Ladder(l)),
            Mode::Sitting(s) => Some(After::Sit(s)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn bytes(s: &WalkState) -> Vec<u8> {
        let mut out = Vec::new();
        s.write(&mut out);
        out
    }

    fn walking() -> WalkState {
        WalkState {
            frame: Frame::Vehicle(VehicleId(300)),
            position: DVec3::new(-0.4213, 1.2001, -9.337),
            velocity: DVec3::new(0.1, 0.0, -1.6),
            yaw: 3.1,
            pitch: -0.3,
            height: 1.75,
            posture: Posture::Ground,
        }
    }

    #[test]
    fn is_as_small_as_it_was_planned() {
        let s = walking();
        assert_eq!(bytes(&s).len(), 15);
        let standing = WalkState {
            velocity: DVec3::ZERO,
            ..s
        };
        assert_eq!(bytes(&standing).len(), 12);
        let on_a_platform = WalkState {
            frame: Frame::World,
            position: DVec3::new(-123_456.789, 203.4, 88_000.125),
            ..s
        };
        assert_eq!(bytes(&on_a_platform).len(), 19);
        let (back, used) = WalkState::read(&bytes(&on_a_platform)).unwrap();
        assert_eq!(used, 19);
        assert!((back.position - on_a_platform.position).length() < 0.002);
    }

    #[test]
    fn a_walker_goes_through_it() {
        let body = Body::default();
        let mut w = Walker::new(
            Frame::Vehicle(VehicleId(4)),
            DVec3::new(1.0, 1.2, 3.0),
            -2.0,
            &body,
        );
        w.velocity = DVec3::new(0.0, -8.0, 31.0);
        w.mode = Mode::Ladder(LadderRef {
            frame: w.frame,
            ladder: 2,
        });
        let (s, _) = WalkState::read(&bytes(&w.state())).unwrap();
        let back = Walker::from_state(&s, &body);
        assert_eq!(back.mode, w.mode);
        assert_eq!(back.goal(), w.goal());
        assert!((back.velocity - w.velocity).length() < 0.02);
        assert!((back.position - w.position).length() < 0.002);
        assert!((back.yaw - w.yaw).abs() < 1e-4);
    }

    #[test]
    fn faults_are_told() {
        assert_eq!(WalkState::read(&[]), Err(StateError::Short(0)));
        assert_eq!(WalkState::read(&[1, 5, 0]), Err(StateError::Short(3)));
        assert_eq!(
            WalkState::read(&[0x50; 30]),
            Err(StateError::Unknown { at: 0, found: 0x50 })
        );
        let mut huge = vec![1, 255, 255, 255, 255, 255];
        huge.extend([0; 20]);
        assert_eq!(
            WalkState::read(&huge),
            Err(StateError::Unknown { at: 5, found: 255 })
        );
    }

    fn any_state() -> impl Strategy<Value = WalkState> {
        let posture = prop_oneof![
            Just(Posture::Ground),
            Just(Posture::Air),
            Just(Posture::Moving),
            any::<u16>().prop_map(Posture::Ladder),
            any::<u16>().prop_map(Posture::Sitting),
        ];
        (
            prop::option::of(any::<u32>()),
            prop::array::uniform3(-60.0..60.0_f64),
            prop::array::uniform3(-80.0..80.0_f64),
            (-3.0..3.0_f64, -1.5..1.5_f64, 0.7..1.9_f64),
            posture,
        )
            .prop_map(|(id, p, v, (yaw, pitch, height), posture)| WalkState {
                frame: id.map_or(Frame::World, |id| Frame::Vehicle(VehicleId(id))),
                position: p.into(),
                velocity: v.into(),
                yaw,
                pitch,
                height,
                posture,
            })
    }

    proptest! {
        #[test]
        fn what_is_written_is_read(s in any_state(), after in prop::collection::vec(any::<u8>(), 0..5)) {
            let mut b = bytes(&s);
            let length = b.len();
            prop_assert!(length <= 26);
            b.extend(after);
            let (back, used) = WalkState::read(&b).unwrap();
            prop_assert_eq!(used, length);
            prop_assert_eq!((back.frame, back.posture), (s.frame, s.posture));
            prop_assert!((back.position - s.position).abs().max_element() <= 0.0011);
            prop_assert!((back.velocity - s.velocity).abs().max_element() <= 0.026);
            prop_assert!(wrap(back.yaw - s.yaw).abs() < 1e-4);
            prop_assert!((back.pitch - s.pitch).abs() < 0.007);
            prop_assert!((back.height - s.height).abs() < 0.006);
        }

        #[test]
        fn garbage_does_no_harm(b in prop::collection::vec(any::<u8>(), 0..40)) {
            if let Ok((s, used)) = WalkState::read(&b) {
                prop_assert!(used <= b.len() && s.is_finite());
                // and what was read is written the same way again, in the meaning if not in the bytes
                let (again, _) = WalkState::read(&bytes(&s)).unwrap();
                prop_assert_eq!(again.frame, s.frame);
                prop_assert!((again.position - s.position).length() < 1e-6);
            }
        }

        #[test]
        fn nonsense_can_be_written(p in prop::array::uniform3(any::<f64>()), a in any::<f64>()) {
            let s = WalkState { position: p.into(), velocity: p.into(), yaw: a, pitch: a, height: a, ..walking() };
            let read = WalkState::read(&bytes(&s));
            prop_assert!(read.is_ok_and(|(s, _)| s.is_finite()));
        }
    }
}
