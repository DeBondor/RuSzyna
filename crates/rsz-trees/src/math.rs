// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treemath.h
//! Deterministic arithmetic and random numbers for tree generation.
//!
//! A seed produces the exact same tree on every compiler and platform: random numbers come from a fixed PCG32 stream and
//! angles use a polynomial sine and cosine built only from `+`, `-`, `*`, `/`, `sqrt`, and `floor`.

use rsz_core::glam::Vec3;

/// Default PCG32 stream selector matching the original generator.
pub const DEFAULT_STREAM: u64 = 0xda3e_39cb_94b9_5bdb;

/// Linear interpolation `from + (to - from) * share`, computed the same way on every platform.
#[inline]
#[must_use]
pub fn lerp(from: f32, to: f32, share: f32) -> f32 {
    from + (to - from) * share
}

/// Permuted congruential generator (PCG32, XSH RR) matching `trees::random` bit for bit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRng {
    state: u64,
    increment: u64,
}

impl TreeRng {
    /// Creates a generator from a seed on the default stream.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self::with_stream(seed, DEFAULT_STREAM)
    }

    /// Creates a generator from a seed and a stream identifier.
    #[must_use]
    pub fn with_stream(seed: u64, stream: u64) -> Self {
        let mut rng = Self {
            state: 0,
            increment: (stream << 1) | 1,
        };
        let _ = rng.next_u32();
        rng.state = rng.state.wrapping_add(seed);
        let _ = rng.next_u32();
        rng
    }

    /// Advances the generator and returns the next 32-bit word.
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old
            .wrapping_mul(6_364_136_223_846_793_005_u64)
            .wrapping_add(self.increment);
        let shifted = (((old >> 18) ^ old) >> 27) as u32;
        let rotation = (old >> 59) as u32;
        shifted.rotate_right(rotation)
    }

    /// Uniform value in `[0, 1)` with 24-bit significand precision.
    #[inline]
    pub fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0_f32 / 16_777_216.0_f32)
    }

    /// Uniform value in `[low, high)`.
    #[inline]
    pub fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }

    /// Uniform value in `[-half, half)`.
    #[inline]
    pub fn spread(&mut self, half: f32) -> f32 {
        self.range(-half, half)
    }

    /// Uniform integer in `low..=high`.
    #[inline]
    pub fn integer(&mut self, low: i32, high: i32) -> i32 {
        if high <= low {
            return low;
        }
        let span = (i64::from(high) - i64::from(low) + 1) as u32;
        low + (self.next_u32() % span) as i32
    }

    /// Returns `true` with the given probability in `[0, 1]`.
    #[inline]
    pub fn chance(&mut self, probability: f32) -> bool {
        self.unit() < probability
    }

    /// Random point inside the unit ball.
    pub fn in_ball(&mut self) -> Vec3 {
        for _ in 0..32 {
            let x = self.range(-1.0, 1.0);
            let y = self.range(-1.0, 1.0);
            let z = self.range(-1.0, 1.0);
            let point = Vec3::new(x, y, z);
            if point.dot(point) <= 1.0 {
                return point;
            }
        }
        Vec3::ZERO
    }

    /// Uniformly distributed unit direction vector.
    pub fn direction(&mut self) -> Vec3 {
        for _ in 0..32 {
            let x = self.range(-1.0, 1.0);
            let y = self.range(-1.0, 1.0);
            let z = self.range(-1.0, 1.0);
            let point = Vec3::new(x, y, z);
            let length2 = point.dot(point);
            if length2 > 1e-4 && length2 <= 1.0 {
                return point / length2.sqrt();
            }
        }
        Vec3::Y
    }

    /// Forks an independent child generator for a sub-stage of generation.
    #[must_use]
    pub fn fork(&mut self, salt: u32) -> Self {
        let high = u64::from(self.next_u32());
        let low = u64::from(self.next_u32());
        Self::with_stream(
            (high << 32) | low,
            0x5851_f42d_4c95_7f2d_u64.wrapping_add(u64::from(salt)),
        )
    }
}

/// 64-bit FNV-1a hash of a byte slice, used to mix species and variant names into seeds.
#[must_use]
pub const fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut index = 0;
    while index < bytes.len() {
        hash ^= bytes[index] as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
        index += 1;
    }
    hash
}

/// 64-bit FNV-1a hash of a UTF-8 string.
#[must_use]
pub const fn hash_text(text: &str) -> u64 {
    hash_bytes(text.as_bytes())
}

/// Deterministic polynomial sine matching `trees::sine` in `world/trees/treemath.h`.
#[inline]
#[must_use]
pub fn sine(angle: f32) -> f32 {
    const PI: f32 = std::f32::consts::PI;
    const TWO_PI: f32 = 2.0 * PI;
    const HALF_PI: f32 = 0.5 * PI;
    let mut x = angle - TWO_PI * (angle / TWO_PI + 0.5).floor();
    if x > HALF_PI {
        x = PI - x;
    }
    if x < -HALF_PI {
        x = -PI - x;
    }
    let x2 = x * x;
    x * (1.0
        + x2 * (-1.0 / 6.0
            + x2 * (1.0 / 120.0 + x2 * (-1.0 / 5040.0 + x2 * (1.0 / 362_880.0 - x2 / 39_916_800.0)))))
}

/// Deterministic polynomial cosine matching `trees::cosine` in `world/trees/treemath.h`.
#[inline]
#[must_use]
pub fn cosine(angle: f32) -> f32 {
    sine(angle + 0.5 * std::f32::consts::PI)
}

/// Converts degrees to radians.
#[inline]
#[must_use]
pub fn radians(degrees: f32) -> f32 {
    degrees * (std::f32::consts::PI / 180.0)
}

/// Returns a unit vector in the direction of `vector`, or `fallback` when too short.
#[inline]
#[must_use]
pub fn unit_or(vector: Vec3, fallback: Vec3) -> Vec3 {
    let length2 = vector.dot(vector);
    if length2 < 1e-12 {
        return fallback;
    }
    vector / length2.sqrt()
}

/// Returns a unit vector in the direction of `vector`, falling back to `+Y`.
#[inline]
#[must_use]
pub fn unit(vector: Vec3) -> Vec3 {
    unit_or(vector, Vec3::Y)
}

/// Returns an arbitrary unit vector perpendicular to `direction`.
#[inline]
#[must_use]
pub fn square_to(direction: Vec3) -> Vec3 {
    let helper = if direction.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    unit(direction.cross(helper))
}

/// Rotates `vector` by `angle` radians around unit `axis` (Rodrigues formula).
#[inline]
#[must_use]
pub fn turned(vector: Vec3, axis: Vec3, angle: f32) -> Vec3 {
    let c = cosine(angle);
    let s = sine(angle);
    vector * c + axis.cross(vector) * s + axis * (axis.dot(vector) * (1.0 - c))
}
