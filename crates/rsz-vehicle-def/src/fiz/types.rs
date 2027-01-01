// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicletypes.h
//! Types more than one section uses.

use serde::{Deserialize, Serialize};

use super::line::Line;
use super::tables::Row;
use crate::macros::words;

words! {
    /// How a device is started.
    pub enum Start {
        /// It cannot be.
        Disabled "Disabled",
        /// By hand only.
        Manual "Manual",
        /// By itself.
        Automatic "Automatic",
        /// By hand, and by itself if nobody does it.
        Mixed "Mixed",
        /// With the converter.
        Converter "Converter",
        /// With the battery.
        Battery "Battery",
        /// With the reverser set.
        Direction "Direction",
    }

    /// The kind of an engine.
    pub enum EngineKind {
        /// None, or one the original doesn't know.
        None,
        /// Direct current motors with resistors.
        ElectricSeriesMotor "ElectricSeriesMotor",
        /// A diesel engine which drives the wheels through gears.
        DieselEngine "DieselEngine",
        /// A steam engine.
        SteamEngine "SteamEngine",
        /// The wheels drive the device, as a handcar or a dynamo.
        WheelsDriven "WheelsDriven",
        /// An engine of no detail: a force and nothing more.
        Dumb "Dumb",
        /// A diesel engine with a generator and electric motors.
        DieselElectric "DieselElectric" "DumbDE",
        /// Asynchronous motors.
        ElectricInductionMotor "ElectricInductionMotor",
        /// The main engine of the vehicle, for a generator which takes its power from it.
        Main "Main",
    }

    /// The kind of the power a source gives.
    pub enum PowerKind {
        /// None.
        None,
        /// Muscles.
        Bio "BioPower",
        /// A shaft.
        Mechanical "MechPower",
        /// Electricity.
        Electric "ElectricPower",
        /// Steam.
        Steam "SteamPower",
    }
}

impl EngineKind {
    /// It burns diesel fuel.
    pub fn is_diesel(self) -> bool {
        matches!(self, Self::DieselEngine | Self::DieselElectric)
    }
}

impl Line<'_> {
    /// How the device of the key is started.
    pub(super) fn start(&self, key: &str, default: Start) -> Start {
        self.word(key).unwrap_or(default)
    }
}

/// The kinds of connection between two vehicles, as the sum of the numbers of the original.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Couplings(pub u32);

impl Couplings {
    /// The mechanical coupler.
    pub const COUPLER: Self = Self(0x1);
    /// The brake pipe.
    pub const BRAKE_HOSE: Self = Self(0x2);
    /// The control cable.
    pub const CONTROL: Self = Self(0x4);
    /// The high voltage cable.
    pub const HIGH_VOLTAGE: Self = Self(0x8);
    /// The gangway.
    pub const GANGWAY: Self = Self(0x10);
    /// The main reservoir pipe.
    pub const MAIN_HOSE: Self = Self(0x20);
    /// The cable of the train heating.
    pub const HEATING: Self = Self(0x40);
    /// Not parted by shunting.
    pub const PERMANENT: Self = Self(0x80);
    /// The 24 V cable.
    pub const POWER_24V: Self = Self(0x100);
    /// The 110 V cable.
    pub const POWER_110V: Self = Self(0x200);
    /// The 3x400 V cable.
    pub const POWER_3X400V: Self = Self(0x400);

    /// Whether all of the kinds are there.
    pub fn has(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Both together.
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// From the number of a definition. A negative one means a permanent coupling besides.
    pub fn from_number(number: i32) -> Self {
        let bits = Self(number.unsigned_abs());
        if number < 0 {
            bits.with(Self::PERMANENT)
        } else {
            bits
        }
    }
}

/// A table of a value by another one, in the order of the second.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Curve {
    points: Vec<(f64, f64)>,
}

impl Curve {
    /// The points, each argument once and in rising order.
    pub fn points(&self) -> &[(f64, f64)] {
        &self.points
    }

    /// Whether there are no points.
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Adds a point; of two with the same argument the first one stays.
    pub fn insert(&mut self, argument: f64, value: f64) -> bool {
        match self
            .points
            .binary_search_by(|(known, _)| known.total_cmp(&argument))
        {
            Ok(_) => false,
            Err(place) => {
                self.points.insert(place, (argument, value));
                true
            }
        }
    }

    /// Adds a point; one with the same argument takes the place of the one before.
    pub fn replace(&mut self, argument: f64, value: f64) {
        if !self.insert(argument, value)
            && let Some(known) = self.points.iter_mut().find(|(known, _)| *known == argument)
        {
            known.1 = value;
        }
    }

    /// Adds a point of a row, and tells if it isn't the first one of its argument.
    pub(super) fn add(&mut self, argument: f64, value: f64, row: &Row) {
        if !self.insert(argument, value) {
            row.repeated();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_negative_number_is_a_permanent_coupling() {
        let set = Couplings::from_number(-103);
        assert!(set.has(Couplings::PERMANENT) && set.has(Couplings::MAIN_HOSE));
        assert_eq!(set.0, 103 | 128);
        assert!(!Couplings::from_number(3).has(Couplings::CONTROL));
        assert_eq!(Couplings::from_number(i32::MIN).0, (1 << 31) | 128);
    }
}
