// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): Console/Console.cpp (BitsUpdate, Off)
//! The lamps of Caps Lock and Scroll Lock as those of the vigilance device, SHP and the resistors (`feedbackmode` 1 and 2).

use crate::desk::DeskState;

/// What the lamps of the keyboard show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LockLamps {
    /// Nothing: they are those of the keyboard. The original has [`Self::Resistors`] without an entry in its file.
    #[default]
    Off,
    /// Caps Lock: the vigilance device or SHP. Scroll Lock: the start goes over the resistors. `feedbackmode 1`.
    Resistors,
    /// Caps Lock: the vigilance device. Scroll Lock: SHP. `feedbackmode 2`.
    Shp,
}

impl LockLamps {
    /// All of them.
    pub const ALL: [Self; 3] = [Self::Off, Self::Resistors, Self::Shp];

    /// The name in the settings.
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Resistors => "resistors",
            Self::Shp => "shp",
        }
    }

    /// The one of a name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|lamps| lamps.name() == name)
    }

    /// How Caps Lock and Scroll Lock are to be for a state of the cab. Nothing when they are left alone.
    pub fn wanted(self, state: &DeskState) -> Option<[bool; 2]> {
        let lamps = &state.lamps;
        match self {
            Self::Off => None,
            Self::Resistors => Some([lamps.shp || lamps.alerter, lamps.motor_resistors]),
            Self::Shp => Some([lamps.alerter, lamps.shp]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_ways_of_the_original() {
        let mut state = DeskState::default();
        state.lamps.shp = true;
        assert_eq!(LockLamps::Off.wanted(&state), None);
        assert_eq!(LockLamps::Resistors.wanted(&state), Some([true, false]));
        assert_eq!(LockLamps::Shp.wanted(&state), Some([false, true]));
        state.lamps.motor_resistors = true;
        state.lamps.shp = false;
        assert_eq!(LockLamps::Resistors.wanted(&state), Some([false, true]));
        for lamps in LockLamps::ALL {
            assert_eq!(LockLamps::from_name(lamps.name()), Some(lamps));
        }
    }
}
