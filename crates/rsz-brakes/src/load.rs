// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp
//! The load weighing of a distributor, the same for every kind which has it.

use serde::{Deserialize, Serialize};

/// The share of the highest cylinder pressure `max_pressure` a vehicle of `mass` gets: from `tare_pressure` at the tare
/// mass to all of it at the loaded mass and above. A loaded mass not above the tare one, or no `max_pressure`, weighs
/// nothing and gives all of it. Under the tare mass the line goes on down, as in the original.
pub fn load_coefficient(
    mass: f64,
    tare_mass: f64,
    load_mass: f64,
    tare_pressure: f64,
    max_pressure: f64,
) -> f64 {
    if mass >= load_mass || load_mass <= tare_mass || max_pressure == 0.0 {
        return 1.0;
    }
    // the 1 added and taken away again changes the last bits, so it stays
    1.0 + ((tare_pressure + (max_pressure - tare_pressure) * (mass - tare_mass) / (load_mass - tare_mass))
        / max_pressure
        - 1.0)
}

/// The load weighing of a distributor (`TareM`, `LoadM`, `TareBP`, `LoadC`). A new one gives no pressure at all, until
/// it is weighed for the first time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LoadWeighing {
    /// The mass of the empty vehicle.
    pub tare_mass: f64,
    /// The mass the highest pressure is given from.
    pub load_mass: f64,
    /// The cylinder pressure of the empty vehicle, bar.
    pub tare_pressure: f64,
    /// The share of the highest pressure for the mass weighed last.
    pub coefficient: f64,
}

impl LoadWeighing {
    /// Sets the masses and the pressure and leaves the coefficient (`SetLP`).
    pub fn set(&mut self, tare_mass: f64, load_mass: f64, tare_pressure: f64) {
        self.tare_mass = tare_mass;
        self.load_mass = load_mass;
        self.tare_pressure = tare_pressure;
    }

    /// Weighs the vehicle (`PLC`).
    pub fn weigh(&mut self, mass: f64, max_pressure: f64) {
        self.coefficient = load_coefficient(
            mass,
            self.tare_mass,
            self.load_mass,
            self.tare_pressure,
            max_pressure,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // tests/unit/test_brake_load_coefficient.cpp: tare 20 t, loaded 60 t; 1.5 bar empty of 3.8 at most
    #[test]
    #[allow(clippy::excessive_precision)]
    fn from_the_tare_pressure_to_the_whole_of_it() {
        let at = |mass| load_coefficient(mass, 20_000.0, 60_000.0, 1.5, 3.8);
        assert!((at(20_000.0) - 1.5 / 3.8).abs() < 1e-15);
        assert!((at(40_000.0) - (1.5 + 2.3 * 0.5) / 3.8).abs() < 1e-15);
        assert_eq!(at(60_000.0), 1.0);
        assert_eq!(at(80_000.0), 1.0);
        assert_eq!(at(33_333.0), 0.59648618421052635); // printed by the C++
    }

    #[test]
    fn a_load_mass_not_above_the_tare_one_weighs_nothing() {
        for mass in [19_000.0, 20_000.0, 21_000.0] {
            assert_eq!(load_coefficient(mass, 20_000.0, 20_000.0, 1.5, 3.8), 1.0);
        }
        assert_eq!(load_coefficient(10_000.0, 20_000.0, 15_000.0, 1.5, 3.8), 1.0);
        assert_eq!(load_coefficient(10_000.0, 5_000.0, 15_000.0, 1.5, 0.0), 1.0);
    }

    #[test]
    fn weighing() {
        let mut load = LoadWeighing::default();
        load.set(20.0, 60.0, 1.5);
        assert_eq!(load.coefficient, 0.0);
        load.weigh(40.0, 3.8);
        assert!((load.coefficient - 2.65 / 3.8).abs() < 1e-15);
        load.set(0.0, 3.8, 0.0);
        assert!((load.coefficient - 2.65 / 3.8).abs() < 1e-15, "not weighed again");
    }
}
