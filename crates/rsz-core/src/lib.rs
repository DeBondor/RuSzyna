// SPDX-License-Identifier: MPL-2.0
//! Shared vocabulary of RuSzyna. Everything here is plain data without behaviour of its own, so that any crate can
//! depend on it.
//!
//! Conventions, for the whole workspace:
//! - the world is the frame of the MaSzyna sceneries: metres, `y` up, `x`/`z` horizontal, positions in `f64`;
//! - a vehicle's own frame is metres, `x` to its left, `y` up, `z` towards its front, origin at the middle of the
//!   vehicle at the height of the rail head;
//! - SI units, unless a name says otherwise (`_kmh`, `_bar`, `_kn`);
//! - no global state: what a function needs, it is given.

pub use glam;
pub mod math;

use glam::{DMat4, DQuat, DVec3};
use serde::{Deserialize, Serialize};

/// The step of the physics, in seconds.
pub const PHYSICS_DT: f64 = 0.01;
/// Standard gravity, m/s^2.
pub const GRAVITY: f64 = 9.81;

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident($repr:ty)),* $(,)?) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        pub struct $name(pub $repr);
        impl $name {
            pub fn index(self) -> usize { self.0 as usize }
        }
        impl From<usize> for $name {
            fn from(value: usize) -> Self {
                Self(<$repr>::try_from(value).expect("too many objects for the type of the id"))
            }
        }
    )*};
}

ids! {
    /// A vehicle of the simulation: its place in the table of the vehicles.
    VehicleId(u32),
    /// A track of the scenery.
    TrackId(u32),
    /// A piece of the overhead wire.
    WireId(u32),
    /// An event of the scenery.
    EventId(u32),
    /// A memory cell of the scenery.
    MemCellId(u32),
    /// A model placed in the scenery.
    InstanceId(u32),
    /// A person on foot, a player's or not.
    WalkerId(u32),
    /// A player of a session. 0 is the host.
    PlayerId(u16),
}

/// An end of a vehicle. `Front` is index 0 in the MaSzyna sources, `Rear` is 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum End {
    Front,
    Rear,
}

impl End {
    pub const BOTH: [End; 2] = [End::Front, End::Rear];

    pub fn index(self) -> usize {
        match self {
            End::Front => 0,
            End::Rear => 1,
        }
    }

    pub fn other(self) -> End {
        match self {
            End::Front => End::Rear,
            End::Rear => End::Front,
        }
    }

    /// +1 for the front, -1 for the rear.
    pub fn sign(self) -> f64 {
        match self {
            End::Front => 1.0,
            End::Rear => -1.0,
        }
    }
}

/// A value for each end of a vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ByEnd<T>(pub [T; 2]);

impl<T> ByEnd<T> {
    pub fn new(front: T, rear: T) -> Self {
        Self([front, rear])
    }

    pub fn iter(&self) -> impl Iterator<Item = (End, &T)> {
        End::BOTH.into_iter().zip(self.0.iter())
    }
}

impl<T> std::ops::Index<End> for ByEnd<T> {
    type Output = T;
    fn index(&self, end: End) -> &T {
        &self.0[end.index()]
    }
}

impl<T> std::ops::IndexMut<End> for ByEnd<T> {
    fn index_mut(&mut self, end: End) -> &mut T {
        &mut self.0[end.index()]
    }
}

/// Where something is and which way it is turned, in some frame.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    pub position: DVec3,
    pub rotation: DQuat,
}

impl Pose {
    pub const IDENTITY: Pose = Pose {
        position: DVec3::ZERO,
        rotation: DQuat::IDENTITY,
    };

    pub fn matrix(&self) -> DMat4 {
        DMat4::from_rotation_translation(self.rotation, self.position)
    }

    /// A point of this frame, in the frame the pose is given in.
    pub fn to_parent(&self, local: DVec3) -> DVec3 {
        self.position + self.rotation * local
    }

    /// A point of the frame the pose is given in, in this frame.
    pub fn to_local(&self, parent: DVec3) -> DVec3 {
        self.rotation.inverse() * (parent - self.position)
    }
}

/// What a position is measured from. Somebody aboard a train is placed in the vehicle, never in the world, so that
/// they neither shake nor fall behind at speed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Frame {
    World,
    Vehicle(VehicleId),
}

/// A small deterministic random number generator (SplitMix64). Every subsystem has its own, made from the seed of the
/// session and a name, so that the order in which subsystems run doesn't change what they draw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rng(u64);

impl Rng {
    pub fn named(seed: u64, name: &str) -> Self {
        // FNV-1a over the name, mixed with the seed
        let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
        Self(seed ^ hash)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1).
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// Uniform in [low, high).
    pub fn range(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pose_goes_there_and_back() {
        let pose = Pose {
            position: DVec3::new(120_000.0, 210.0, -80_000.0),
            rotation: DQuat::from_rotation_y(0.7),
        };
        let local = DVec3::new(1.2, 0.9, -8.0);
        assert!((pose.to_local(pose.to_parent(local)) - local).length() < 1e-9);
    }

    #[test]
    fn named_generators_are_independent_and_repeatable() {
        let mut a = Rng::named(7, "brakes");
        let mut b = Rng::named(7, "brakes");
        let mut c = Rng::named(7, "doors");
        let (x, y, z) = (a.next_u64(), b.next_u64(), c.next_u64());
        assert_eq!(x, y);
        assert_ne!(x, z);
        assert!((0..1000).all(|_| (0.0..1.0).contains(&a.unit())));
    }

    #[test]
    fn ends() {
        let mut v = ByEnd::new(1, 2);
        v[End::Rear] = 5;
        assert_eq!((v[End::Front], v[End::Front.other()]), (1, 5));
    }
}
