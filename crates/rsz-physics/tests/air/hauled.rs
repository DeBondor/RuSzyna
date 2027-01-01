// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_pullee.cpp, tests/unit/test_brakes.cpp, tests/unit/test_air_hauled_dead.cpp
//! Vehicles hauled dead behind an EU07, joined by the hook and the brake hose alone, as they are and made ready for it
//! (`PulleeModeSwitch`): their spring brakes, their emergency brakes, their valves.

use std::sync::Arc;

use rsz_brakes::{DistributorKind, HandlePosition};
use rsz_physics::air::suspension_pressure;
use rsz_physics::types::{CabActions, Scope};
use rsz_physics::{VehicleCommand, VehicleDefinition};
use rsz_vehicle_def::fiz::CouplerKind;

use crate::real::VEHICLES;
use crate::train::{FULL_COUPLING, FULL_LEVER, HOOK_AND_BRAKE_HOSE, Train, assert_near, changed, real};

const VECTRON: &str = "vectron_v1/wariant_7w";

fn prepare(train: &mut Train, index: usize) -> bool {
    train.command(index, VehicleCommand::PulleeModeSwitch { on: true })
}

/// An EU07 with nobody in it, whose pipe is held, and the vehicle it hauls: at a speed \[km/h\] ready to depart, standing braked.
fn hauled(definition: Arc<VehicleDefinition>, speed: f64, prepared: bool) -> Option<Train> {
    let mut train = Train::new();
    train.add(real("4e_v1/4e")?, 0, FULL_COUPLING, speed);
    train.add(definition, 0, HOOK_AND_BRAKE_HOSE, speed);
    if prepared {
        assert!(prepare(&mut train, 1));
    }
    train.hold_pipe(0, 5.0);
    Some(train)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_dead_en57_is_charged_through_the_brake_hose_alone() {
    let Some(locomotive) = real("sm42_v1/6d1") else {
        return;
    };
    let mut train = Train::new();
    train.add(locomotive, 0, FULL_COUPLING, 0.0);
    train.add(real("en57_v1/5bgb").unwrap(), 0, HOOK_AND_BRAKE_HOSE, 0.0);
    train.add(real("en57_v1/6ba_840").unwrap(), 0, FULL_COUPLING, 0.0);
    train.add(real("en57_v1/5bgaiii_led_spot").unwrap(), 0, FULL_COUPLING, 0.0);
    for index in 1..4 {
        assert_eq!(
            train.vehicle(index).definition().brakes.distributor,
            DistributorKind::EP2
        );
        train.empty(index);
    }
    train.hold_pipe(0, 5.0);
    train.run(900.0);
    for index in 1..4 {
        assert!(train.air(index).main_pipe.pressure < 0.1);
        let distributor = train.brakes(index).distributor.base();
        assert!(
            distributor.auxiliary_pressure() > 4.8,
            "{index}: {}",
            distributor.auxiliary_pressure()
        );
        let control = train.brakes(index).distributor.control_pressure();
        assert!(control > 4.8, "{index}: {control}");
        assert!(train.cylinder(index) < 0.1, "{index}: {}", train.cylinder(index));
    }
    train.hold_pipe(0, 3.5);
    train.run(20.0);
    for index in 1..4 {
        assert!(train.cylinder(index) > 2.0, "{index}: {}", train.cylinder(index));
    }
    train.hold_pipe(0, 5.0);
    train.run(60.0);
    for index in 1..4 {
        assert!(train.cylinder(index) < 0.1, "{index}: {}", train.cylinder(index));
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_dead_vectron_empties_the_pipe_of_its_train_unless_made_ready() {
    // it brakes for as long as none of its cabs is active, which none ever is in a vehicle hauled so
    for prepared in [false, true] {
        let Some(definition) = real(VECTRON) else { return };
        let mut train = hauled(definition, 60.0, prepared).unwrap();
        assert!(
            train
                .state(1)
                .cab
                .inactive_actions
                .has(CabActions::EMERGENCY_BRAKE)
        );
        train.run(120.0);
        let flow = train.brakes(1).emergency_valve.flow;
        if prepared {
            assert_eq!(flow, 0.0);
            assert!(train.pipe(0) > 4.99);
            assert!(train.cylinder(1) < 0.1);
            assert!(train.force(1) < 1.0);
            assert!(train.speed(1) > 40.0);
        } else {
            assert!(flow > 0.0);
            assert!(train.pipe(0) < 4.95);
            assert!(train.cylinder(1) > 0.4);
            assert!(train.speed(1) < 30.0);
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_spring_brake_of_a_dead_locomotive_without_air_stops_the_train_unless_made_ready() {
    for path in ["e186_v2/eu47", "ep09_v2/104e", VECTRON] {
        for prepared in [false, true] {
            let Some(definition) = real(path) else { return };
            assert!(definition.fiz.brakes.spring.max_force > 0.0);
            let mut train = hauled(definition, 60.0, prepared).unwrap();
            train.empty_main(1);
            train.run(60.0);
            assert!(train.brakes(1).spring.pressure < 0.1);
            let (force, speed) = (train.force(1), train.speed(1));
            if prepared {
                assert!(force < 1.0 && speed > 45.0, "{path}: {force} {speed}");
            } else {
                assert!(force > 30_000.0 && speed.abs() < 1.0, "{path}: {force} {speed}");
            }
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_dead_eu47_drags_once_its_reservoir_has_leaked_down_unless_made_ready() {
    for prepared in [false, true] {
        let Some(definition) = real("e186_v2/eu47") else {
            return;
        };
        let least = definition.fiz.brakes.spring.min_force_pressure;
        let mut train = hauled(definition, 0.0, prepared).unwrap();
        // what the driver of the train does before it leaves
        train.release_hand_brake(1);
        train.vehicle_mut(1).state.air.brakes.spring.activate = false;
        train.run(180.0);
        assert!(train.cylinder(1) < 0.1);
        assert!(train.force(1) < 1.0);
        train.run(1020.0);
        assert!(train.air(1).main_pipe.pressure < least);
        let force = train.force(1);
        assert_eq!(force < 1.0, prepared, "{force}");
        assert!(prepared || force > 5000.0, "{force}");
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_vehicle_made_ready_brakes_and_releases_with_the_train() {
    for path in [VECTRON, "e6act_v2/e6acta", "ep09_v2/104e", "e186_v2/eu47"] {
        for air in [true, false] {
            let Some(definition) = real(path) else { return };
            let mut train = hauled(definition, 60.0, true).unwrap();
            if !air {
                train.empty_main(1);
            }
            train.run(30.0);
            assert!(train.cylinder(1) < 0.1);
            train.hold_pipe(0, 3.5);
            train.run(20.0);
            assert!(train.cylinder(1) > 2.0, "{path}: {}", train.cylinder(1));
            assert!(train.force(1) > 30_000.0, "{path}: {}", train.force(1));
            train.hold_pipe(0, 5.0);
            train.run(90.0);
            assert!(train.cylinder(1) < 0.1, "{path}: {}", train.cylinder(1));
            assert!(train.force(1) < 1.0, "{path}: {}", train.force(1));
            assert_eq!(train.brakes(1).emergency_valve.flow, 0.0);
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_spring_brake_of_a_hauled_impuls_calls_the_emergency_brake_unless_made_ready() {
    let changes = [("Cntrl.", "InactiveCabFlag", "0")];
    for prepared in [false, true] {
        let Some(definition) = changed("pkp/impuls_v1/31we-a_pr", &changes) else {
            return;
        };
        assert_eq!(definition.fiz.brakes.spring.drive_emergency_speed, 2.0);
        let mut train = hauled(definition, 60.0, prepared).unwrap();
        train.empty_main(1);
        train.run(10.0);
        assert!(train.state(1).body.speed > 2.0);
        assert!(train.brakes(1).spring.active);
        assert_eq!(train.brakes(1).emergency_valve.flow > 0.0, !prepared);
        assert!(!prepared || train.cylinder(1) < 0.1);
    }
}

/// A vehicle ready to depart with a driver, whose inactive cab doesn't brake, made ready for hauling or not.
fn driven(path: &str, prepared: bool) -> Option<Train> {
    let mut train = Train::new();
    train.add(real(path)?, 1, FULL_COUPLING, 0.1);
    train.vehicle_mut(0).state.cab.inactive_actions = CabActions::default();
    if prepared {
        assert!(prepare(&mut train, 0));
    }
    Some(train)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_valves_in_the_cab_of_a_vehicle_made_ready_move_no_air() {
    for path in [
        "elf_v1/21we-a",
        "e186_v2/eu47",
        VECTRON,
        "ep09_v2/104e",
        "4e_v1/4e",
    ] {
        for prepared in [false, true] {
            let Some(mut train) = driven(path, prepared) else {
                return;
            };
            train.command(0, VehicleCommand::DecLocalBrakeLevel { speed: FULL_LEVER });
            train.run(20.0);
            assert!(train.cylinder(0) < 0.1);
            let charged = train.pipe(0);
            train.handle_to(0, HandlePosition::FullService);
            train.run(10.0);
            if prepared {
                assert_eq!(train.brakes(0).handle_flow, 0.0, "{path}");
                assert!(train.pipe(0) > charged - 0.1, "{path}");
                assert!(train.cylinder(0) < 0.1, "{path}");
            } else {
                assert!(train.pipe(0) < charged - 0.5, "{path}: {}", train.pipe(0));
                assert!(train.cylinder(0) > 1.0, "{path}: {}", train.cylinder(0));
            }
            train.handle_to(0, HandlePosition::Emergency);
            train.run(10.0);
            if prepared {
                assert_eq!(train.brakes(0).handle_flow, 0.0, "{path}");
                assert!(train.pipe(0) > charged - 0.1, "{path}");
            } else {
                assert!(train.pipe(0) < 1.0, "{path}: {}", train.pipe(0));
            }
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_independent_brake_of_a_vehicle_made_ready_stays_released() {
    for path in [VECTRON, "4e_v1/4e", "ep09_v2/104e"] {
        for prepared in [false, true] {
            let Some(mut train) = driven(path, prepared) else {
                return;
            };
            train.hold_pipe(0, 5.0);
            // by its lever and by the blending
            train.command(0, VehicleCommand::IncLocalBrakeLevel { speed: FULL_LEVER });
            train.vehicle_mut(0).state.air.brakes.levers.independent_eim = 1.0;
            train.run(20.0);
            let braked = train.cylinder(0);
            assert!(
                if prepared { braked < 0.1 } else { braked > 1.0 },
                "{path}: {braked}"
            );
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn making_a_vehicle_ready_lets_its_hand_and_spring_brakes_go() {
    let Some(definition) = real(VECTRON) else { return };
    let mut train = Train::of(definition);
    assert!(train.brakes(0).spring.activate);
    assert!(prepare(&mut train, 0));
    assert!(!train.brakes(0).spring.activate);
    assert!(!prepare(&mut train, 0));

    let mut train = Train::of(real("en57_v1/5bgb").unwrap());
    assert!(train.brakes(0).levers.hand_brake > 0);
    assert!(prepare(&mut train, 0));
    assert_eq!(train.brakes(0).levers.hand_brake, 0);

    let mut train = Train::running(real(VECTRON).unwrap(), 0.1);
    assert!(train.state(0).electrics.low_voltage.battery_on);
    assert!(prepare(&mut train, 0));
    assert!(!train.state(0).electrics.low_voltage.battery_on);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_cab_on_a_dead_battery_calls_the_emergency_brake_unless_made_ready() {
    for prepared in [false, true] {
        let Some(definition) = real(VECTRON) else { return };
        let mut train = Train::new();
        train.add(definition, 1, FULL_COUPLING, 0.0);
        train.vehicle_mut(0).state.cab.inactive_actions = CabActions::default();
        if prepared {
            assert!(prepare(&mut train, 0));
        }
        assert_eq!(
            train.command(0, VehicleCommand::CabActivisation { enforce: false }),
            !prepared
        );
        train.run(0.5);
        assert_eq!(
            train.state(0).security.protection.security.is_braking(),
            !prepared
        );
        assert_eq!(train.brakes(0).emergency_valve.flow > 0.0, !prepared);
    }
}

/// Whether a vehicle has hooks, which the draisine hasn't.
fn has_couplers(definition: &VehicleDefinition) -> bool {
    definition.fiz.couplers[rsz_core::End::Front].kind != CouplerKind::None
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_vehicle_made_ready_runs_free_without_air_of_its_own() {
    for path in VEHICLES {
        let Some(definition) = changed(path, &[]) else {
            return;
        };
        if !definition.is_rail() || !has_couplers(&definition) {
            continue;
        }
        let mut train = hauled(definition, 60.0, true).unwrap();
        train.empty_main(1);
        train.run(60.0);
        assert_eq!(train.brakes(1).emergency_valve.flow, 0.0, "{path}");
        assert!(train.cylinder(1) < 0.1, "{path}: {}", train.cylinder(1));
        assert!(train.force(1) < 1.0, "{path}: {}", train.force(1));
        assert!(train.pipe(0) > 4.99, "{path}: {}", train.pipe(0));
        assert!(train.speed(1) > 40.0, "{path}: {}", train.speed(1));
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_vehicle_standing_braked_releases_once_made_ready_and_charged() {
    for path in VEHICLES {
        let Some(definition) = changed(path, &[]) else {
            return;
        };
        if !definition.is_rail() || !has_couplers(&definition) {
            continue;
        }
        let mut train = hauled(definition, 0.0, true).unwrap();
        assert_eq!(train.brakes(1).levers.hand_brake, 0, "{path}");
        assert!(!train.brakes(1).spring.activate, "{path}");
        train.run(180.0);
        assert_eq!(train.brakes(1).emergency_valve.flow, 0.0, "{path}");
        assert!(train.cylinder(1) < 0.1, "{path}: {}", train.cylinder(1));
        // the cylinders of a few still let the last of their air out
        assert!(train.force(1) < 500.0, "{path}: {}", train.force(1));
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_battery_of_a_vehicle_made_ready_stays_off() {
    let Some(definition) = real(VECTRON) else { return };
    let mut train = Train::new();
    train.add(definition, 1, FULL_COUPLING, 0.0);
    assert!(prepare(&mut train, 0));
    let battery = VehicleCommand::BatterySwitch {
        on: true,
        scope: Scope::Consist,
    };
    assert!(!train.command(0, battery.clone()));
    train.run(5.0);
    assert_eq!(train.brakes(0).emergency_valve.flow, 0.0);
    assert!(train.command(0, VehicleCommand::PulleeModeSwitch { on: false }));
    assert!(train.command(0, battery));
}

const IMPULS: &str = "pkp/impuls_v1/31we-a_pr";

/// The main pipe of an empty unit after five minutes in a train whose brake pipe is at 5 bar.
fn main_pipe(changes: &[(&str, &str, &str)], prepared: bool) -> Option<f64> {
    let mut train = Train::of(changed(IMPULS, changes)?);
    train.empty_main(0);
    train.hold_pipe(0, 5.0);
    if prepared {
        assert!(prepare(&mut train, 0));
    }
    train.run(300.0);
    Some(train.air(0).main_pipe.pressure)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_brake_pipe_feeds_the_main_pipe_of_a_unit_hauled_dead_through_a_check_valve() {
    // a key of the newer original
    let key = [("Brake:", "HaulSupply", "0.1")];
    let Some(fed) = main_pipe(&key, true) else { return };
    assert!(fed > 4.0 && fed <= 5.01, "{fed} bar");
    // neither without the key, nor in a vehicle which isn't prepared for it
    for (changes, prepared) in [(&[][..], true), (&key[..], false)] {
        let pressure = main_pipe(changes, prepared).unwrap();
        assert!(pressure < 0.5, "{pressure} bar");
    }
}

const SPRINGS: [(&str, &str, &str); 2] = [("Brake:", "SuspVolume", "75"), ("Brake:", "SuspMinPress", "6.2")];

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_brakes_fill_before_the_air_springs() {
    let filled = |pipe: f64| {
        let mut train = Train::of(changed(IMPULS, &SPRINGS)?);
        train.vehicle_mut(0).state.air.suspension_air = 0.0;
        train.hold_reservoir(0, pipe);
        for _ in 0..6000 {
            let main = &mut train.vehicle_mut(0).state.air.main_pipe;
            main.reservoir.fill(pipe);
            main.pressure = pipe;
            train.step();
        }
        let vehicle = train.vehicle(0);
        Some(suspension_pressure(vehicle.definition(), &vehicle.state.air))
    };
    let Some(low) = filled(6.0) else { return };
    assert_eq!(low, 0.0);
    let high = filled(8.0).unwrap();
    assert!(high > 7.0 && high <= 8.01, "{high} bar");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_air_springs_start_with_the_pressure_of_the_unit_in_a_car_without_a_reservoir_too() {
    for speed in [0.0, 60.0] {
        let filled = |reservoir: &str| {
            let mut changes = SPRINGS.to_vec();
            changes.extend([("Brake:", "MinCP", "8.5"), ("Brake:", "Vv", reservoir)]);
            let train = Train::running(changed(IMPULS, &changes)?, speed);
            let vehicle = train.vehicle(0);
            Some(suspension_pressure(vehicle.definition(), &vehicle.state.air))
        };
        let Some(with) = filled("0.25") else { return };
        assert!(with > 4.0, "{speed} km/h: {with} bar");
        assert_near(filled("0").unwrap(), with, 1e-5);
    }
}
