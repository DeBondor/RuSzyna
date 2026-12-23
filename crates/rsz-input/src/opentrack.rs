// SPDX-License-Identifier: MPL-2.0
//! Hears the head from OpenTrack, whose output "UDP over network" sends six numbers for every picture of its camera.

use crate::head::HeadPose;
use rsz_core::glam::DVec3;
use std::io::{self, ErrorKind};
use std::net::{Ipv4Addr, UdpSocket};

/// The port OpenTrack sends to unless it is told otherwise.
pub const OPENTRACK_PORT: u16 = 4242;

/// Reads a datagram of OpenTrack: x, y and z in centimetres, then yaw, pitch and roll in degrees, each an `f64` with its lowest
/// byte first. A number of the picture may follow, which some senders add. Nothing for anything else.
pub fn decode_opentrack(bytes: &[u8]) -> Option<HeadPose> {
    if !matches!(bytes.len(), 48 | 52 | 56) {
        return None;
    }
    let mut numbers = [0.0; 6];
    for (number, bytes) in numbers.iter_mut().zip(bytes.as_chunks::<8>().0) {
        *number = f64::from_le_bytes(*bytes);
    }
    let [x, y, z, yaw, pitch, roll] = numbers;
    let pose = HeadPose {
        offset: DVec3::new(x, y, z) / 100.0,
        yaw: yaw.to_radians(),
        pitch: pitch.to_radians(),
        roll: roll.to_radians(),
    };
    pose.is_plausible().then_some(pose)
}

/// The most datagrams taken at once, so that a flood of them can't stop the game. OpenTrack sends 250 in a second at most.
const MOST: usize = 256;

/// Listens for OpenTrack.
#[derive(Debug)]
pub struct OpenTrack {
    socket: UdpSocket,
    port: u16,
}

impl OpenTrack {
    /// Listens on a port, or with 0 on one the system chooses. Only programs on this computer are heard, unless `from_network`
    /// asks for more.
    pub fn listen(port: u16, from_network: bool) -> io::Result<Self> {
        let from = if from_network {
            Ipv4Addr::UNSPECIFIED
        } else {
            Ipv4Addr::LOCALHOST
        };
        let socket = UdpSocket::bind((from, port))?;
        socket.set_nonblocking(true)?;
        let port = socket.local_addr()?.port();
        Ok(Self { socket, port })
    }

    /// The port listened on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The newest pose which came since the last call, if any did. Never waits.
    pub fn poll(&mut self) -> Option<HeadPose> {
        let mut newest = None;
        // one more than the longest, to tell a longer one
        let mut buffer = [0; 57];
        for _ in 0..MOST {
            match self.socket.recv(&mut buffer) {
                Ok(length) => {
                    let pose = buffer.get(..length).and_then(decode_opentrack);
                    newest = pose.or(newest);
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                // Windows makes an error of a datagram longer than the buffer. The next one may be fine.
                Err(_) => {}
            }
        }
        newest
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn six_numbers_make_a_pose() {
        let mut bytes: Vec<u8> = [10.0f64, -20.0, 5.0, 90.0, -45.0, 180.0]
            .into_iter()
            .flat_map(f64::to_le_bytes)
            .collect();
        let pose = decode_opentrack(&bytes).unwrap();
        assert_eq!(pose.offset, DVec3::new(0.1, -0.2, 0.05));
        let angles = [pose.yaw, pose.pitch, pose.roll].map(f64::to_degrees);
        assert_eq!(angles, [90.0, -45.0, 180.0]);
        bytes.extend([1, 0, 0, 0]);
        assert_eq!(decode_opentrack(&bytes), Some(pose));
        for wrong in [0, 47, 49, 51] {
            assert_eq!(decode_opentrack(&bytes[..wrong]), None, "{wrong}");
        }
        for fault in [f64::NAN, f64::INFINITY, 1e30] {
            bytes[24..32].copy_from_slice(&fault.to_le_bytes());
            assert_eq!(decode_opentrack(&bytes), None, "{fault}");
        }
    }

    #[test]
    fn only_this_computer_is_heard_unless_asked() {
        let near = OpenTrack::listen(0, false).unwrap();
        assert!(near.socket.local_addr().unwrap().ip().is_loopback());
        assert_ne!(near.port(), 0);
        assert!(OpenTrack::listen(near.port(), false).is_err());
    }

    proptest! {
        #[test]
        fn any_bytes_are_taken(bytes in proptest::collection::vec(any::<u8>(), 0..70)) {
            if let Some(pose) = decode_opentrack(&bytes) {
                prop_assert!(pose.is_plausible());
            }
        }
    }
}
