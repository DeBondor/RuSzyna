// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/motiontelemetry.cpp
//! What a moving seat is told: how the vehicle speeds up, sways and leans, in the packet of MaSzyna.

use rsz_core::glam::{DMat3, DVec3};
use rsz_core::math::{asin, atan2};

/// How packets reach the program of the motion platform.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MotionProtocol {
    /// Each packet in a datagram of its own.
    #[default]
    Udp,
    /// Packets one after another in a stream.
    Tcp,
}

/// The settings of a motion platform. Off, and without an address, until the player types one.
#[derive(Clone, Debug, PartialEq)]
pub struct MotionSettings {
    /// Whether anything is sent.
    pub enabled: bool,
    /// How it is sent.
    pub protocol: MotionProtocol,
    /// The name or the number of the computer with the program of the platform. Never fill this in for the player.
    pub address: String,
    /// The port that program listens on. 0 means not set.
    pub port: u16,
    /// The least time between two packets, in seconds. With 0 one is sent for every picture; see [`MotionCalculator`] on why
    /// that is best.
    pub interval: f64,
    /// Whether the pull of the earth is part of the accelerations, so that a seat at rest feels 1 g from below.
    pub gravity: bool,
    /// Takes the acceleration forward from the positions of the vehicle, not from its physics.
    pub forward_from_position: bool,
    /// Takes the acceleration sideways from the positions of the vehicle, not from its physics.
    pub sideways_from_position: bool,
    /// Multiplies the bumps of the wheels on the rail joints.
    pub bump_scale: f64,
}

impl Default for MotionSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            protocol: MotionProtocol::Udp,
            address: String::new(),
            port: 0,
            interval: 0.0,
            gravity: true,
            forward_from_position: false,
            sideways_from_position: false,
            bump_scale: 1.0,
        }
    }
}

/// Why nothing can be sent with the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MotionFault {
    /// The player hasn't switched it on.
    #[error("the motion platform is switched off")]
    Disabled,
    /// There is no address, or a text which can't be one.
    #[error("the motion platform has no usable address")]
    Address,
    /// There is no port.
    #[error("the motion platform has no port")]
    Port,
}

impl MotionSettings {
    /// What keeps these settings from working, if anything does. Doesn't look the address up.
    pub fn check(&self) -> Result<(), MotionFault> {
        let fine =
            (1..=253).contains(&self.address.len()) && self.address.chars().all(|c| c.is_ascii_graphic());
        if !self.enabled {
            Err(MotionFault::Disabled)
        } else if !fine {
            Err(MotionFault::Address)
        } else if self.port == 0 {
            Err(MotionFault::Port)
        } else {
            Ok(())
        }
    }
}

/// How the vehicle with the player in it moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionState {
    /// The time of the simulation, in seconds.
    pub time: f64,
    /// The position of the vehicle in the world.
    pub position: DVec3,
    /// Where its front points, of length 1.
    pub front: DVec3,
    /// Where its roof points, of length 1.
    pub up: DVec3,
    /// Where its left side points, of length 1.
    pub left: DVec3,
    /// The speed towards its front, in m/s.
    pub speed: f64,
    /// The acceleration of its physics towards its front, in m/s² (`AccSVBased`).
    pub forward_acceleration: f64,
    /// The acceleration of its physics across the track, in m/s² (`AccN`).
    pub sideways_acceleration: f64,
    /// The acceleration of its physics upwards, from bumps, in m/s² (`AccVert`).
    pub upward_acceleration: f64,
    /// Whether it is driven from the rear cab, so that forward for the player is backward for the vehicle.
    pub from_rear_cab: bool,
    /// For a world on a globe the axes at the vehicle: the rows are the west, the vertical and the north. Nothing for a flat
    /// world.
    pub local_axes: Option<DMat3>,
}

/// One packet: twelve numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionPacket(
    /// In this order: the time in seconds; the speed in m/s; the accelerations up, forward and sideways in g; pitch, roll and
    /// yaw in degrees; the speed of the yaw in rad/s; 1 for a running simulation; and two zeros.
    pub [f32; 12],
);

/// The length of a packet in bytes.
pub const MOTION_PACKET: usize = 48;

impl MotionPacket {
    /// The packet as it is sent, each number with its lowest byte first.
    pub fn to_bytes(self) -> [u8; MOTION_PACKET] {
        let mut bytes = [0; MOTION_PACKET];
        for (to, value) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(self.0) {
            *to = value.to_le_bytes();
        }
        bytes
    }

    /// Whether all numbers are numbers.
    pub fn is_finite(&self) -> bool {
        self.0.iter().all(|v| v.is_finite())
    }
}

/// Makes the packets of one vehicle, each from its state and the one before.
///
/// The numbers are those of the C++ to the bit, with what it does wrong: `dt` is the time of the last step or picture, while
/// the packet before may be several of them old. With an interval longer than a picture the speeds from positions
/// come out too large, and the accelerations even more so. A turn over the south gives one packet with a huge speed of the yaw.
///
/// Only the first two packets differ. The C++ takes the vehicle to come from the origin of the world there, which throws the
/// seat about; here accelerations from positions start once there are enough positions.
#[derive(Clone, Copy, Debug, Default)]
pub struct MotionCalculator {
    position: Option<DVec3>,
    velocity: Option<DVec3>,
    yaw: Option<f64>,
}

const G: f64 = 9.81;

impl MotionCalculator {
    /// The next packet. `dt` is the time of the simulation the last step or picture took.
    pub fn packet(&mut self, settings: &MotionSettings, dt: f64, state: &MotionState) -> MotionPacket {
        let velocity = self.position.map(|last| (state.position - last) / dt);
        let acceleration = velocity.zip(self.velocity).map(|(now, last)| (now - last) / dt);
        self.position = Some(state.position);
        self.velocity = velocity;

        let (mut front, mut up, mut left) = (state.front, state.up, state.left);
        let mut acceleration = acceleration.unwrap_or(DVec3::ZERO);
        if let Some(axes) = state.local_axes {
            front = axes * front;
            up = axes * up;
            left = axes * left;
            acceleration = axes * acceleration;
        }

        let mut felt = DVec3::ZERO;
        if settings.gravity {
            let gravity = DVec3::new(0.0, G, 0.0);
            felt = DVec3::new(-gravity.dot(left), gravity.dot(up), gravity.dot(front));
        }
        felt.x -= if settings.sideways_from_position {
            acceleration.dot(left)
        } else {
            state.sideways_acceleration
        };
        // the scale is an f32 there
        let bump_scale = f64::from(settings.bump_scale as f32);
        felt.y += acceleration.dot(up) + state.upward_acceleration * bump_scale;
        felt.z += if settings.forward_from_position {
            acceleration.dot(front)
        } else {
            state.forward_acceleration
        };
        felt /= G;

        let mut angles = angles(front, up);
        let mut speed = state.speed;
        let mut yaw_speed = self.yaw.map_or(0.0, |last| (angles.y - last) / dt);
        self.yaw = Some(angles.y);
        if state.from_rear_cab {
            speed *= -1.0;
            felt.x *= -1.0;
            felt.z *= -1.0;
            yaw_speed *= -1.0;
            angles *= -1.0;
        }

        let numbers = [
            state.time,
            speed,
            felt.y,
            felt.z,
            felt.x,
            degrees(angles.x),
            degrees(angles.z),
            degrees(angles.y),
            yaw_speed,
            1.0,
            0.0,
            0.0,
        ];
        MotionPacket(numbers.map(|v| v as f32))
    }
}

/// Pitch, yaw and roll in radians.
fn angles(front: DVec3, up: DVec3) -> DVec3 {
    // from here on the axes are left-handed
    let front = DVec3::new(front.x, front.y, -front.z);
    let up = DVec3::new(up.x, up.y, -up.z);
    // up may lean a little towards the front, so it is made square to it
    let right = normalize(up.cross(front));
    let up = front.cross(right);
    // the same two without any roll
    let level_right = normalize(DVec3::Y.cross(front));
    let level_up = front.cross(level_right);

    let cosine = level_up.dot(up);
    let size = level_right.abs();
    // the axis which divides by the largest number
    let sine = if size.x > size.y && size.x > size.z {
        (level_up.x * cosine - up.x) / level_right.x
    } else if size.y > size.x && size.y > size.z {
        (level_up.y * cosine - up.y) / level_right.y
    } else {
        (level_up.z * cosine - up.z) / level_right.z
    };
    DVec3::new(asin(-front.y), atan2(front.x, front.z), asin(sine))
}

/// As GLM does it: by the inverse of the length.
fn normalize(v: DVec3) -> DVec3 {
    v * (1.0 / v.dot(v).sqrt())
}

/// As GLM does it.
fn degrees(radians: f64) -> f64 {
    radians * 57.295_779_513_082_32
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn level() -> MotionState {
        MotionState {
            time: 1.0,
            position: DVec3::new(100.0, 5.0, -20.0),
            front: DVec3::Z,
            up: DVec3::Y,
            left: DVec3::X,
            speed: 10.0,
            forward_acceleration: 0.981,
            sideways_acceleration: 0.0,
            upward_acceleration: 0.0,
            from_rear_cab: false,
            local_axes: None,
        }
    }

    fn packet(settings: &MotionSettings, state: &MotionState) -> [f32; 12] {
        MotionCalculator::default().packet(settings, 0.02, state).0
    }

    #[test]
    fn a_seat_on_level_track_feels_its_weight_and_the_push() {
        let [
            time,
            speed,
            up,
            forward,
            sideways,
            pitch,
            roll,
            _,
            yaw_speed,
            running,
            ..,
        ] = packet(&MotionSettings::default(), &level());
        assert_eq!((time, speed, up, running), (1.0, 10.0, 1.0, 1.0));
        assert!((forward - 0.1).abs() < 1e-6);
        assert_eq!((sideways, pitch, roll, yaw_speed), (0.0, 0.0, 0.0, 0.0));
        let settings = MotionSettings {
            gravity: false,
            ..MotionSettings::default()
        };
        assert_eq!(packet(&settings, &level())[2], 0.0);
    }

    #[test]
    fn the_rear_cab_turns_everything_around() {
        let settings = MotionSettings::default();
        let front = packet(&settings, &level());
        let rear = packet(
            &settings,
            &MotionState {
                from_rear_cab: true,
                ..level()
            },
        );
        assert_eq!((rear[1], rear[3]), (-front[1], -front[3]));
        assert_eq!(rear[2], front[2]);
    }

    #[test]
    fn the_first_packets_do_not_jolt() {
        let settings = MotionSettings {
            forward_from_position: true,
            ..MotionSettings::default()
        };
        let mut calculator = MotionCalculator::default();
        let mut state = level();
        for _ in 0..5 {
            let packet = calculator.packet(&settings, 0.02, &state).0;
            assert!(
                (packet[2] - 1.0).abs() < 1e-3 && packet[3].abs() < 1e-3,
                "{packet:?}"
            );
            state.position.z += state.speed * 0.02;
        }
        // from here on it speeds up by 1 m/s²
        state.position.z += 0.02 * 0.02;
        let packet = calculator.packet(&settings, 0.02, &state).0;
        assert!((packet[3] - 1.0 / 9.81).abs() < 1e-3, "{packet:?}");
    }

    #[test]
    fn the_bytes_have_the_lowest_first() {
        let mut numbers = [0.0; 12];
        numbers[1] = 1.0;
        let bytes = MotionPacket(numbers).to_bytes();
        assert_eq!(bytes[..8], [0, 0, 0, 0, 0, 0, 0x80, 0x3F]);
    }

    #[test]
    fn nothing_goes_out_unless_the_player_said_where() {
        let mut settings = MotionSettings::default();
        assert_eq!(settings.check(), Err(MotionFault::Disabled));
        settings.enabled = true;
        for address in ["", "a b", "żółw", &"a".repeat(254)] {
            settings.address = address.to_owned();
            assert_eq!(settings.check(), Err(MotionFault::Address), "{address}");
        }
        settings.address = "192.168.1.7".into();
        assert_eq!(settings.check(), Err(MotionFault::Port));
        settings.port = 4123;
        assert_eq!(settings.check(), Ok(()));
    }
}
