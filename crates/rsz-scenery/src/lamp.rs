// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/AnimModel.cpp, model/AnimModel.h
//! What the lights of a model do, by the numbers of [`Model::lights`](crate::Model::lights) and of `lights` events.

use serde::{Deserialize, Serialize};

/// The lights a model can have.
pub const MODEL_LIGHTS: usize = 8;
/// A lamp which goes on in the dark does so at this brightness unless told another.
pub const USUAL_DARKNESS: f32 = 0.325;
/// A light with a whole number flashes half a second on and half a second off.
const HALF: f32 = 0.5;

/// What a light does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum LampState {
    /// 0: it is off.
    #[default]
    Off,
    /// 1: it is on.
    On,
    /// It flashes. 2, or a number with a fraction: with 0.x it takes 0.x s, with 1.x it is on for 0.x of a second, with 2.x it
    /// flashes 0.x times in a second.
    Flashing {
        /// Seconds it is on.
        on: f32,
        /// Seconds it is off.
        off: f32,
        /// A negative number: it flashes half a second later.
        late: bool,
    },
    /// 3: it is on while it is darker than that. The number after the point is the brightness.
    InTheDark(f32),
    /// 4: the same, but not from one to five at night, as in houses.
    AtHome(f32),
    /// 5: thought for the winter. The original never lights it, and no scenery uses it.
    InWinter,
    /// A number without a meaning: it is off.
    Unknown,
}

/// What the lamps go by.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Surroundings {
    /// The brightness outside, about 1.25 on a clear day at noon.
    pub brightness: f32,
    /// The clouds: 1 overcast, up to 2 with rain, which makes it darker.
    pub overcast: f32,
    /// The hour, 0 to 23.
    pub hour: u8,
    /// Seconds since the light got this state.
    pub seconds: f64,
}

impl LampState {
    /// What the number says.
    pub fn from_number(number: f32) -> Self {
        let size = if number.is_finite() { number.abs() } else { 0.0 };
        let (mode, fraction) = (size.trunc(), size.fract());
        let whole = fraction < 0.01;
        let darkness = match fraction {
            // the original takes the 3 or the 4 off the number as it is, so with a minus it never gets dark enough
            _ if number < 0.0 => number - mode,
            0.0 => USUAL_DARKNESS,
            fraction => fraction,
        };
        let (on, off) = match mode as u32 {
            0 if whole => return Self::Off,
            1 if whole => return Self::On,
            0 => (fraction * 0.5, fraction * 0.5),
            1 => (fraction * 2.0 * HALF, (1.0 - fraction) * 2.0 * HALF),
            2 if whole => (HALF, HALF),
            2 => (0.5 / fraction, 0.5 / fraction),
            3 => return Self::InTheDark(darkness),
            4 => return Self::AtHome(darkness),
            5 => return Self::InWinter,
            _ => return Self::Unknown,
        };
        Self::Flashing {
            on,
            off,
            late: number < 0.0,
        }
    }

    /// Whether it is lit. How it comes up and goes out in between is for those who draw.
    pub fn is_lit(self, around: Surroundings) -> bool {
        let dark = |limit| around.brightness - (around.overcast - 1.0).max(0.0) <= limit;
        match self {
            Self::Off | Self::InWinter | Self::Unknown => false,
            Self::On => true,
            Self::Flashing { on, off, late } => {
                let (on, off) = (f64::from(on), f64::from(off));
                let shift = if late { f64::from(HALF) } else { 0.0 };
                (around.seconds + shift).rem_euclid(on + off) < on
            }
            Self::InTheDark(limit) => dark(limit),
            Self::AtHome(limit) => dark(limit) && !(1..5).contains(&around.hour),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_their_meaning() {
        let flashing = |on: f32, off: f32, late| LampState::Flashing { on, off, late };
        for (number, expected) in [
            (0.0, LampState::Off),
            (1.0, LampState::On),
            (-1.0, LampState::On),
            (2.0, flashing(0.5, 0.5, false)),
            (-2.0, flashing(0.5, 0.5, true)),
            (0.5, flashing(0.25, 0.25, false)),
            (1.25, flashing(0.25, 0.75, false)),
            (2.25, flashing(2.0, 2.0, false)),
            (3.0, LampState::InTheDark(USUAL_DARKNESS)),
            (3.5, LampState::InTheDark(0.5)),
            (4.0, LampState::AtHome(USUAL_DARKNESS)),
            (5.0, LampState::InWinter),
            (12.0, LampState::Unknown),
            (f32::NAN, LampState::Off),
        ] {
            assert_eq!(LampState::from_number(number), expected, "{number}");
        }
    }

    #[test]
    fn when_they_are_lit() {
        let around = |brightness, overcast, hour, seconds| Surroundings {
            brightness,
            overcast,
            hour,
            seconds,
        };
        let day = around(1.0, 0.0, 12, 0.0);
        let night = around(0.1, 0.0, 2, 0.0);
        let evening = around(0.1, 0.0, 22, 0.0);
        let lit = |number, around| LampState::from_number(number).is_lit(around);
        assert_eq!(
            [lit(3.0, day), lit(3.0, night), lit(3.0, evening)],
            [false, true, true]
        );
        assert_eq!(
            [lit(4.0, day), lit(4.0, night), lit(4.0, evening)],
            [false, false, true]
        );
        // rain makes it dark earlier
        assert!(!lit(3.0, around(0.6, 1.0, 12, 0.0)) && lit(3.0, around(0.6, 1.5, 12, 0.0)));
        let at = |number, seconds| lit(number, around(1.0, 0.0, 12, seconds));
        assert_eq!([at(2.0, 0.1), at(2.0, 0.6), at(2.0, 1.1)], [true, false, true]);
        assert_eq!([at(-2.0, 0.1), at(-2.0, 0.6)], [false, true]);
        assert_eq!([at(1.25, 0.2), at(1.25, 0.3)], [true, false]);
        assert!(!lit(-3.0, night) && !lit(-4.5, evening));
        assert!(at(1.0, 5.0) && !at(0.0, 5.0) && !at(5.0, 5.0));
    }
}
