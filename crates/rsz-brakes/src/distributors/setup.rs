// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/setup.cpp (CreateBrakeValve,
// CheckLocomotiveParameters)
//! The setting up of a new distributor from the definition of its vehicle.

use super::{Distributor, DistributorConfig};
use crate::kinds::DistributorKind;
use serde::{Deserialize, Serialize};

/// All a definition says of the distributor of a vehicle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DistributorSetup {
    /// What every valve is made with.
    pub config: DistributorConfig,
    /// The size of a [`super::nest3`] valve (`Size=`).
    pub size: i32,
    /// Its parameters: the whole text of `BrakeValve=`.
    pub parameters: String,
    /// The mass of the empty vehicle, kg.
    pub tare_mass: f64,
    /// The mass the highest pressure is given from, kg (`MaxBPMass=`). Under 2 there is no weighing by the mass, and the
    /// pressure of the load setting is weighed instead.
    pub load_mass: f64,
    /// The highest cylinder pressure of the empty vehicle, bar (`TareMaxBP=`, `MaxBrakePress[1]`).
    pub tare_pressure: f64,
    /// The pressure of the braking against slipping, bar (`MaxBrakePress[4]`).
    pub anti_slip_pressure: f64,
    /// The ratio of the rapid step (`RM=`).
    pub rapid_ratio: f64,
    /// The speed it works over, km/h (`RV=`).
    pub rapid_speed: f64,
    /// The speed the rapid step of an LSt comes in over, km/h (`RapidOnSpeed=`); 0 when not given.
    pub rapid_on_speed: f64,
    /// The speed it goes out under, km/h (`RapidOffSpeed=`); 0 for the same as the other one.
    pub rapid_off_speed: f64,
}

impl Default for DistributorSetup {
    /// What a definition which says nothing gives.
    fn default() -> Self {
        Self {
            config: DistributorConfig::default(),
            size: 0,
            parameters: String::new(),
            tare_mass: 0.0,
            load_mass: 1.0,
            tare_pressure: 0.0,
            anti_slip_pressure: 0.0,
            rapid_ratio: 1.0,
            rapid_speed: 55.0,
            rapid_on_speed: 0.0,
            rapid_off_speed: 0.0,
        }
    }
}

impl DistributorConfig {
    /// Fills in the capacity of the auxiliary reservoir of a definition which leaves it out, or valves without air would
    /// give flows which are not numbers. It is as big as one emptying from 5 bar into the cylinders until both have the
    /// highest pressure. `individual` is for a vehicle without a train brake (`BrakeSystem=Individual`), which gets next to
    /// nothing. From a highest pressure of 5 bar on the original makes no sense, and gives a negative capacity.
    #[must_use]
    pub fn with_auxiliary_reservoir(mut self, individual: bool) -> Self {
        let highest = self.max_pressure;
        if self.auxiliary_volume == 0.0 && highest > 0.0 && !individual {
            self.auxiliary_volume = highest / (5.0 - highest)
                * (self.cylinder_radius
                    * self.cylinder_radius
                    * self.cylinder_stroke
                    * f64::from(self.cylinder_count)
                    * std::f64::consts::PI)
                * 1000.0;
        }
        if self.auxiliary_volume == 0.0 {
            self.auxiliary_volume = 0.01;
        }
        self
    }
}

impl DistributorSetup {
    /// Tells a new valve of the model `kind` what it is not made with: the load weighing, the rapid step, the pressure
    /// against slipping. The size and the parameters of the ESt valves are left to their making.
    pub fn configure(&self, kind: DistributorKind, valve: &mut dyn Distributor) {
        use DistributorKind::{EP1, EP2, ESt3, ESt3AL2, ESt4, EStED, K, KE, LSt, NESt3, W};
        // an EP2 has a rapid step it is never told the ratio of
        if matches!(kind, KE | LSt | EStED | EP1) {
            valve.set_rapid_ratio(self.rapid_ratio);
        }
        match kind {
            W | K | KE | NESt3 | ESt3 | ESt3AL2 | ESt4 | EStED if self.load_mass < 2.0 => {
                valve.set_load_weighing(0.0, self.config.max_pressure, 0.0);
            }
            W | K | KE | NESt3 | ESt3 | ESt3AL2 | ESt4 | EStED | EP1 | EP2 => {
                valve.set_load_weighing(self.tare_mass, self.load_mass, self.tare_pressure);
            }
            _ => {}
        }
        valve.base_mut().anti_slip_pressure = self.anti_slip_pressure;
        valve.base_mut().rapid_speed = self.rapid_speed;
        if self.rapid_on_speed > 0.0 {
            let off = if self.rapid_off_speed > 0.0 {
                self.rapid_off_speed
            } else {
                self.rapid_on_speed
            };
            valve.set_rapid_speeds(self.rapid_on_speed, off);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{DistributorBase, DistributorInput};
    use super::*;

    /// Remembers what it was told.
    #[derive(Debug, Default)]
    struct Listener {
        base: DistributorBase,
        load: Option<(f64, f64, f64)>,
        ratio: Option<f64>,
        speeds: Option<(f64, f64)>,
    }

    impl Distributor for Listener {
        fn base(&self) -> &DistributorBase {
            &self.base
        }
        fn base_mut(&mut self) -> &mut DistributorBase {
            &mut self.base
        }
        fn step(&mut self, _input: &DistributorInput) -> f64 {
            0.0
        }
        fn set_rapid_ratio(&mut self, ratio: f64) {
            self.ratio = Some(ratio);
        }
        fn set_rapid_speeds(&mut self, on: f64, off: f64) {
            self.speeds = Some((on, off));
        }
        fn set_load_weighing(&mut self, tare_mass: f64, load_mass: f64, tare_pressure: f64) {
            self.load = Some((tare_mass, load_mass, tare_pressure));
        }
    }

    fn told(kind: DistributorKind, setup: &DistributorSetup) -> Listener {
        let mut valve = Listener::default();
        setup.configure(kind, &mut valve);
        valve
    }

    #[test]
    fn each_model_is_told_what_the_original_tells_it() {
        let setup = DistributorSetup {
            config: DistributorConfig {
                max_pressure: 3.8,
                ..DistributorConfig::default()
            },
            tare_mass: 20_000.0,
            load_mass: 60_000.0,
            tare_pressure: 1.5,
            anti_slip_pressure: 0.7,
            rapid_ratio: 1.8,
            rapid_speed: 60.0,
            ..DistributorSetup::default()
        };
        let weighed = Some((20_000.0, 60_000.0, 1.5));
        for (kind, load, ratio) in [
            (DistributorKind::W, weighed, None),
            (DistributorKind::KE, weighed, Some(1.8)),
            (DistributorKind::ESt4, weighed, None),
            (DistributorKind::LSt, None, Some(1.8)),
            (DistributorKind::EStED, weighed, Some(1.8)),
            (DistributorKind::EP1, weighed, Some(1.8)),
            (DistributorKind::EP2, weighed, None),
            (DistributorKind::CV1_L_TR, None, None),
            (DistributorKind::Other, None, None),
        ] {
            let valve = told(kind, &setup);
            assert_eq!(
                (valve.load, valve.ratio, valve.speeds),
                (load, ratio, None),
                "{kind:?}"
            );
            assert_eq!(
                (valve.base.anti_slip_pressure, valve.base.rapid_speed),
                (0.7, 60.0)
            );
        }
    }

    #[test]
    fn without_a_load_mass_the_pressures_are_weighed() {
        let mut setup = DistributorSetup {
            tare_mass: 20_000.0,
            tare_pressure: 1.5,
            ..Default::default()
        };
        setup.config.max_pressure = 3.8;
        assert_eq!(told(DistributorKind::K, &setup).load, Some((0.0, 3.8, 0.0)));
        assert_eq!(
            told(DistributorKind::EP2, &setup).load,
            Some((20_000.0, 1.0, 1.5))
        );
    }

    #[test]
    fn the_two_speeds_of_the_rapid_step() {
        let mut setup = DistributorSetup {
            rapid_on_speed: 70.0,
            ..DistributorSetup::default()
        };
        assert_eq!(told(DistributorKind::LSt, &setup).speeds, Some((70.0, 70.0)));
        setup.rapid_off_speed = 50.0;
        assert_eq!(told(DistributorKind::LSt, &setup).speeds, Some((70.0, 50.0)));
    }

    #[test]
    fn a_reservoir_for_a_definition_without_one() {
        let config = DistributorConfig {
            max_pressure: 3.8,
            cylinder_radius: 0.2,
            cylinder_stroke: 0.1,
            cylinder_count: 2,
            ..DistributorConfig::default()
        };
        let volume = |config: &DistributorConfig, individual| {
            config.with_auxiliary_reservoir(individual).auxiliary_volume
        };
        // 25.13 l of cylinders, times 3.8 / 1.2
        assert!((volume(&config, false) - 79.587).abs() < 1e-3);
        assert_eq!(volume(&config, true), 0.01);
        assert_eq!(volume(&DistributorConfig::default(), false), 0.01);
        let given = DistributorConfig {
            auxiliary_volume: 57.0,
            ..config
        };
        assert_eq!(volume(&given, false), 57.0);
    }
}
