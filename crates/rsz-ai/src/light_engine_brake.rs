// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/lightenginebrake.h
//! Whether a light engine is braked with its independent brake, or as a train.
//!
//! The independent brake acts on its own vehicle alone: of two locomotives in multiple control the other one stayed unbraked, and
//! the pair ran past a signal. Only a vehicle with induction motors spreads its braking over those it controls; any other such pair
//! is braked with the train brake, once that acts.

use crate::brake_charge::MARGIN;

/// What is coupled to an end of a vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Neighbour {
    /// There is one.
    pub present: bool,
    /// Coupled by the control cable.
    pub control: bool,
    /// It has power.
    pub powered: bool,
}

/// What the distributor of a vehicle has to brake with.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Distributor {
    /// The pressure in its control reservoir, or in the auxiliary one if it has none \[bar\].
    pub reservoir: f64,
    /// It has a control reservoir.
    pub control: bool,
    /// The brake is on, or in lap.
    pub applied: bool,
}

/// Whether the train is still a light engine on this side of one of its vehicles: nothing is there, or a powered vehicle by the
/// control cable (`LightEngineSide`).
pub fn stays_light(side: &Neighbour) -> bool {
    !side.present || (side.control && side.powered)
}

/// Whether the train brake of a vehicle acts, the pipe being charged to the `working` pressure \[bar\] (`TrainBrakeActs`): the
/// distributor applies once the pipe falls under its control reservoir, which a vehicle started cold fills long after the pipe. A
/// valve without one goes by the auxiliary reservoir, which falls with the pipe while the brake is on.
pub fn train_brake_acts(distributor: &Distributor, working: f64) -> bool {
    distributor.reservoir >= working - MARGIN || (!distributor.control && distributor.applied)
}

/// Whether such vehicles are braked with the independent brake of the one he sits in (`IndependentBrake`): when it spreads its
/// braking, or while the train brake doesn't act on all of them, for the brake of one is better than none.
pub fn is_independent(blended: bool, train_brake_acts: bool) -> bool {
    blended || !train_brake_acts
}

#[cfg(test)]
mod tests {
    //! The cases of `test_light_engine_brake.cpp`. Those with vehicles go by their distributor valves alone here.

    use rsz_brakes::{
        AnyDistributor, BrakeDelays, DistributorConfig, DistributorInput, DistributorKind, DistributorSetup,
        FrictionPair, InitialState,
    };

    use super::*;

    fn acts(reservoir: f64, control: bool, applied: bool) -> bool {
        let distributor = Distributor {
            reservoir,
            control,
            applied,
        };
        train_brake_acts(&distributor, 5.0)
    }

    #[test]
    fn only_powered_vehicles_by_the_control_cable_keep_a_light_engine() {
        let side = |present, control, powered| {
            stays_light(&Neighbour {
                present,
                control,
                powered,
            })
        };
        assert!(side(false, false, false) && side(true, true, true));
        assert!(!side(true, true, false) && !side(true, false, true));
    }

    #[test]
    fn locomotives_in_multiple_take_the_train_brake_unless_theirs_is_blended() {
        assert!(!is_independent(false, true));
        assert!(is_independent(true, true) && is_independent(true, false));
    }

    #[test]
    fn started_cold_they_keep_the_independent_brake_until_the_other_acts() {
        assert!(!acts(3.3, true, false) && is_independent(false, acts(3.3, true, false)));
        assert!(acts(5.0 - MARGIN, true, false) && acts(5.0, true, false));
        assert!(!is_independent(false, acts(4.9, true, false)));
    }

    #[test]
    fn an_applied_valve_counts_only_without_a_control_reservoir() {
        assert!(acts(4.0, false, true));
        assert!(!acts(4.0, false, false) && !acts(4.0, true, true) && !acts(4.0, true, false));
    }

    /// A valve on a pipe held at a pressure, as [`acts`] looks at it.
    struct Valve(AnyDistributor);

    impl Valve {
        fn new(name: &str) -> Self {
            let setup = DistributorSetup {
                config: DistributorConfig {
                    max_pressure: 3.8,
                    cylinder_radius: 0.127,
                    cylinder_stroke: 0.04,
                    auxiliary_volume: 125.0,
                    cylinder_count: 12,
                    delays: BrakeDelays::G | BrakeDelays::P | BrakeDelays::R,
                    friction: FrictionPair::Disc1,
                },
                size: 16,
                parameters: name.to_owned(),
                tare_mass: 42.2,
                load_mass: 63.0,
                tare_pressure: 2.3,
                ..DistributorSetup::default()
            };
            let mut valve = AnyDistributor::new(DistributorKind::from_fiz(name), &setup);
            valve.init(&InitialState {
                pipe: 5.0,
                pipe_high: 5.0,
                pipe_low: 3.5,
                cylinder: 0.0,
                delay: BrakeDelays::P,
            });
            valve.weigh(42.2);
            Self(valve)
        }

        /// Holds the pipe for a while, and counts the steps in which the brake didn't act.
        fn hold(&mut self, pipe: f64, seconds: f64) -> usize {
            let mut lost = 0;
            for _ in 0..(seconds * 100.0) as usize {
                self.0.step(&DistributorInput {
                    pipe,
                    dt: 0.01,
                    speed: 0.0,
                });
                lost += usize::from(!self.acts());
            }
            lost
        }

        fn acts(&self) -> bool {
            let applied = self.0.base().status.contains(rsz_brakes::BrakeStatus::HOLD);
            acts(self.0.control_pressure(), self.0.has_control_reservoir(), applied)
        }
    }

    #[test]
    fn the_train_brake_acts_all_through_an_application_with_every_valve() {
        for name in [
            "W", "K", "KE", "ESt", "ESt3", "NESt3", "ESt4", "ESt3AL2", "LSt", "EStED", "EP1", "EP2", "CV1",
        ] {
            let mut valve = Valve::new(name);
            valve.hold(5.0, 90.0);
            assert!(valve.acts(), "{name}");
            for pipe in [4.5, 4.2, 3.9, 3.5] {
                assert_eq!(valve.hold(pipe, 10.0), 0, "{name} at {pipe} bar");
                assert!(valve.0.base().cylinder_pressure() > 0.1, "{name} at {pipe} bar");
            }
        }
    }

    #[test]
    fn a_westinghouse_valve_acts_while_applied_and_not_while_it_charges() {
        let mut valve = Valve::new("W");
        assert!(!valve.0.has_control_reservoir());
        // cold: the pipe is charged first
        valve.0.empty();
        valve.hold(5.0, 5.0);
        assert!(valve.0.control_pressure() < 5.0 - MARGIN && !valve.acts());
        valve.hold(5.0, 600.0);
        assert!(valve.acts());
        // its auxiliary reservoir goes down with the pipe, and that is the brake at work
        valve.hold(4.0, 20.0);
        assert!(valve.0.base().cylinder_pressure() > 0.4);
        assert!(valve.0.control_pressure() < 5.0 - MARGIN && valve.acts());
        valve.hold(5.0, 3.0);
        assert!(valve.0.control_pressure() < 5.0 - MARGIN && !valve.acts());
        valve.hold(5.0, 600.0);
        assert!(valve.acts());
    }
}
