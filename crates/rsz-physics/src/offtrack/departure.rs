// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/derailmotion.h, vehicle/derailmotion.cpp
//! How a vehicle leaves its track, what sets one apart from the next, and how far it slides.

use std::f64::consts::FRAC_PI_2;

use rsz_core::{GRAVITY, math};
use rsz_dynamics::derailment::{OFF_RAILS_FRICTION, OVERTURNED_FRICTION};

use super::state::{LeavingCause, Scatter};
use super::vector::{clamp, lerp, max, min};

/// The friction of a vehicle tipping over on its outer wheels, which still roll on the outer rail (`guided_friction`).
pub const GUIDED_FRICTION: f64 = 0.1;
/// The friction of the wheels, or of the body on its side, sliding across the heading (`lateral_friction`).
pub const LATERAL_FRICTION: f64 = 0.5;
/// The friction of the tyres of a road vehicle wrecked in a road collision on dry asphalt, along the heading and across it: the
/// usual value of accident reconstruction for a sliding tyre (`tyreFriction`).
pub const TYRE_FRICTION: f64 = 0.7;
/// The friction across a road wreck whose wheels furrow the soil of a verge or a field (`soilTripFriction`). An estimate of the
/// original: a car of the usual shape trips over reaching the field sideways at some 25 km/h, and not at walking speed.
pub(super) const SOIL_TRIP_FRICTION: f64 = 2.5;

/// How far the flange or the wheel goes sideways over the head of the rail before it drops off it \[m\] (`climb_width`).
pub const CLIMB_WIDTH: f64 = 0.1;
/// The largest angle the vehicle turns off the track by \[rad\] (`most_departure`).
pub const MOST_DEPARTURE: f64 = 0.2;

/// The friction along the heading of a vehicle tipped over by an angle \[rad\]: upright on its wheels on the sleepers and the
/// ballast, rising to the friction of a vehicle on its side (`sliding_friction`).
pub fn sliding_friction(tipping: f64, guided: bool) -> f64 {
    if guided {
        return GUIDED_FRICTION;
    }
    let share = clamp(tipping.abs() / FRAC_PI_2, 0.0, 1.0);
    lerp(OFF_RAILS_FRICTION, OVERTURNED_FRICTION, share)
}

impl LeavingCause {
    /// It goes straight on as it was going, with no departure angle nor its scatter: off the end of the track, pushed off in a
    /// collision, or thrown by a road collision, whose hit gives it its way (`straightOn`).
    pub fn goes_straight_on(self) -> bool {
        matches!(self, Self::EndOfTrack | Self::Collision | Self::Road)
    }
}

/// The angle \[rad\] the heading turns out of the curve by: the sideways speed the lateral acceleration \[m/s2\] gives the wheels
/// over the climb width, against the speed \[m/s\] (`departure_angle`).
pub fn departure_angle(cause: LeavingCause, speed: f64, acceleration: f64) -> f64 {
    if cause.goes_straight_on() {
        return 0.0;
    }
    let sideways = (2.0 * acceleration.abs() * CLIMB_WIDTH).sqrt();
    min(MOST_DEPARTURE, math::atan2(sideways, max(speed.abs(), 1.0)))
}

/// The Mersenne Twister, as far as [`draw_scatter`] draws from it: `std::mt19937` gives the same numbers with every library.
struct MersenneTwister {
    state: [u32; Self::SIZE],
    next: usize,
}

impl MersenneTwister {
    const SIZE: usize = 624;
    const SHIFT: usize = 397;

    fn new(seed: u32) -> Self {
        let mut state = [seed; Self::SIZE];
        let mut last = seed;
        for (index, word) in state.iter_mut().enumerate().skip(1) {
            last = (last ^ (last >> 30))
                .wrapping_mul(1_812_433_253)
                .wrapping_add(index as u32);
            *word = last;
        }
        Self {
            state,
            next: Self::SIZE,
        }
    }

    fn draw(&mut self) -> u32 {
        if self.next >= Self::SIZE {
            for index in 0..Self::SIZE {
                let low = self.state[(index + 1) % Self::SIZE] & 0x7fff_ffff;
                let mixed = (self.state[index] & 0x8000_0000) | low;
                let odd = if mixed & 1 == 0 { 0 } else { 0x9908_b0df };
                self.state[index] = self.state[(index + Self::SHIFT) % Self::SIZE] ^ (mixed >> 1) ^ odd;
            }
            self.next = 0;
        }
        let mut word = self.state[self.next];
        self.next += 1;
        word ^= word >> 11;
        word ^= (word << 7) & 0x9d2c_5680;
        word ^= (word << 15) & 0xefc6_0000;
        word ^ (word >> 18)
    }

    fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * ((f64::from(self.draw()) + 0.5) / 4_294_967_296.0)
    }
}

/// What sets a vehicle apart from the others, of its seed: the departure angle +-0.01 rad, the yaw +-0.02 rad, the yaw rate
/// +-0.02 rad/s, the friction under each half 0.85 to 1.15 of the friction of the motion, and in two of three vehicles a bite of
/// the leading end into the ballast 0.2 to 1.5 s after it left the rails, for 0.3 to 0.8 s, with 2 to 4 times the friction under
/// that half then (`draw_scatter`).
pub fn draw_scatter(seed: u32) -> Scatter {
    let mut dice = MersenneTwister::new(seed);
    let mut result = Scatter {
        departure: dice.between(-0.01, 0.01),
        yaw: dice.between(-0.02, 0.02),
        yaw_rate: dice.between(-0.02, 0.02),
        friction_front: dice.between(0.85, 1.15),
        friction_rear: dice.between(0.85, 1.15),
        ..Scatter::default()
    };
    let bites = dice.between(0.0, 1.0) < 2.0 / 3.0;
    let when = dice.between(0.2, 1.5);
    let how_long = dice.between(0.3, 0.8);
    let how = dice.between(2.0, 4.0);
    let side = if dice.between(0.0, 1.0) < 0.5 { -1 } else { 1 };
    if bites {
        result.dig_in = when;
        result.dig_in_time = how_long;
        result.dig_in_friction = how;
        result.dig_in_side = side;
    }
    result
}

/// The seed of a vehicle: of the seed of the run and its name in the bytes of the scenery (`seed_of`).
pub fn seed_of(run: u32, name: &[u8]) -> u32 {
    // FNV-1a of the name, mixed with the seed of the run
    let hash = name.iter().fold(2_166_136_261_u32, |hash, byte| {
        (hash ^ u32::from(*byte)).wrapping_mul(16_777_619)
    });
    hash ^ run
        .wrapping_add(0x9e37_79b9)
        .wrapping_add(hash << 6)
        .wrapping_add(hash >> 2)
}

/// The distance \[m\] a vehicle slides from a speed \[m/s\] with a friction, on a grade (rise per metre along the way). None when
/// the grade doesn't let it stop (`stopping_distance`).
pub fn stopping_distance(speed: f64, friction: f64, grade: f64) -> Option<f64> {
    let angle = math::atan(grade);
    let deceleration = GRAVITY * (friction * math::cos(angle) + math::sin(angle));
    if deceleration <= 0.0 {
        return None;
    }
    Some(speed * speed / (2.0 * deceleration))
}

/// The Y/Q of the leading wheel of an end of a vehicle which the coupling pulls, or pushes, at an angle \[rad\] to its axis with a
/// force \[N\]: the part across, taken by the axles of that end (half of them), against the static load of a wheel of the vehicle
/// of a mass \[kg\] (`pull_ratio`).
pub fn pull_ratio(force: f64, angle: f64, mass: f64, axles: i32) -> f64 {
    let axles = f64::from(axles.max(2));
    let load = mass * GRAVITY / (2.0 * axles);
    if load <= 0.0 {
        return 0.0;
    }
    let across = (force * math::sin(angle)).abs();
    across / (0.5 * axles) / load
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dice_are_those_of_the_library_of_the_original() {
        let mut dice = MersenneTwister::new(5489);
        let numbers: Vec<u32> = (0..10_000).map(|_| dice.draw()).collect();
        assert_eq!(numbers[0], 3_499_211_612);
        // the number the C++ standard asks of a default std::mt19937
        assert_eq!(numbers[9999], 4_123_659_995);
    }
}
