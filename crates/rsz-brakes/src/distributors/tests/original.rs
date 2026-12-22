// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_brakes.cpp,
// tests/unit/test_brake_rapid.cpp, tests/unit/test_est3al2_relay.cpp, tests/unit/test_light_engine_brake.cpp,
// tests/unit/test_brake_cycle.cpp
//! The tests of the C++ which are about the distributors, on a valve by itself instead of on a vehicle.

use super::super::{AnyDistributor, Distributor, DistributorConfig, DistributorSetup, InitialState};
use super::rig::Rig;
use crate::flags::{BrakeDelays, BrakeStatus, UniversalButtons};
use crate::friction::FrictionPair;
use crate::kinds::DistributorKind;

/// The valves the original goes through in its tests, by the name in a .fiz.
const VALVES: [&str; 13] = [
    "W", "K", "KE", "ESt", "ESt3", "NESt3", "ESt4", "ESt3AL2", "LSt", "EStED", "EP1", "EP2", "CV1",
];

/// The brake of the test wagon with this valve.
fn wagon(valve: &str) -> DistributorSetup {
    DistributorSetup {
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
        parameters: valve.to_owned(),
        tare_mass: 42.2,
        load_mass: 63.0,
        tare_pressure: 2.3,
        ..DistributorSetup::default()
    }
}

fn make(setup: &DistributorSetup, delay: BrakeDelays, weight: f64) -> Rig {
    let mut valve = AnyDistributor::new(DistributorKind::from_fiz(&setup.parameters), setup);
    valve.init(&InitialState {
        pipe: 5.0,
        pipe_high: 5.0,
        pipe_low: 3.5,
        cylinder: 0.0,
        delay,
    });
    valve.weigh(weight);
    Rig::new(valve)
}

fn near(value: f64, expected: f64, share: f64) -> bool {
    (value - expected).abs() <= share * (1.0 + expected.abs())
}

#[test]
fn ke_applies_up_to_its_tare_limit_and_releases_again() {
    let mut rig = make(&wagon("KE"), BrakeDelays::P, 42.2);
    assert!(rig.hold(5.0, 60.0) < 0.1);
    assert!(rig.auxiliary() > 4.5);
    let braked = rig.hold(3.5, 10.0);
    assert!(near(braked, 2.3, 0.05), "{braked}");
    assert!(rig.hold(5.0, 60.0) < 0.1);
}

#[test]
fn a_deeper_reduction_brakes_harder() {
    let applied = |pipe| {
        let mut setup = wagon("KE");
        setup.tare_pressure = 3.8; // no tare limit in the way
        let mut rig = make(&setup, BrakeDelays::P, 42.2);
        rig.hold(5.0, 60.0);
        rig.hold(pipe, 20.0)
    };
    let [light, medium, full] = [4.6, 4.2, 3.5].map(applied);
    assert!(light > 0.1);
    assert!(light < medium);
    assert!(medium < full);
    assert!(full <= 3.8 + 0.1);
}

#[test]
fn every_valve_charges_applies_and_releases() {
    for valve in VALVES {
        let mut rig = make(&wagon(valve), BrakeDelays::P, 42.2);
        let charged = rig.hold(5.0, 90.0);
        assert!(charged < 0.1, "{valve}: {charged}");
        let braked = rig.hold(3.5, 20.0);
        assert!(braked > 1.0 && braked <= 3.8 + 0.1, "{valve}: {braked}");
        let released = rig.hold(5.0, 90.0);
        assert!(released < 0.1, "{valve}: {released}");
    }
}

/// A unit hauled dead, with no air anywhere and nothing in its main pipe (eu07/maszyna#87).
#[test]
fn a_dead_ep2_unit_charges_from_the_brake_pipe_and_brakes() {
    let mut rig = make(&wagon("EP2"), BrakeDelays::P, 42.2);
    rig.valve.empty();
    let charged = rig.hold(5.0, 900.0);
    assert!(rig.auxiliary() > 4.8);
    assert!(rig.valve.control_pressure() > 4.8);
    assert!(charged < 0.1);
    assert!(rig.hold(3.5, 20.0) > 2.0);
    assert!(rig.hold(5.0, 60.0) < 0.1);
}

/// The rapid step of the KE goes out with cast-iron blocks as the train slows down, and stays with discs.
#[test]
fn the_rapid_step_of_the_ke_goes_by_the_material() {
    let brake_from_120 = |friction| {
        let mut setup = wagon("KE");
        setup.config.friction = friction;
        setup.rapid_ratio = 1.4;
        setup.rapid_speed = 55.0;
        let mut rig = make(&setup, BrakeDelays::R, 42.2);
        rig.speed = 120.0;
        rig.hold(5.0, 5.0);
        let fast = rig.hold(3.5, 10.0);
        while rig.speed > 20.0 {
            rig.speed -= 0.04; // 1.1 m/s^2
            rig.step();
        }
        (fast, rig.cylinder())
    };
    let (iron_fast, iron_slow) = brake_from_120(FrictionPair::P10Bg);
    let (disc_fast, disc_slow) = brake_from_120(FrictionPair::Disc1);
    assert!(iron_fast > 1.0);
    assert!(near(iron_fast, disc_fast, 0.05));
    assert!(iron_slow < 0.9 * iron_fast);
    assert!(near(disc_slow, disc_fast, 0.05));
}

/// The times of an ESt3 with the AL2 and one cylinder of 16 inches, with the lever at empty, medium and loaded.
#[test]
fn the_fill_and_release_times_of_the_est3al2() {
    let setup = DistributorSetup {
        config: DistributorConfig {
            max_pressure: 3.8,
            cylinder_radius: 0.2032,
            cylinder_stroke: 0.14,
            auxiliary_volume: 100.0,
            cylinder_count: 1,
            delays: BrakeDelays::G | BrakeDelays::P,
            friction: FrictionPair::P10Bg,
        },
        size: 100,
        parameters: "ESt3AL2".to_owned(),
        // without the mass of the loaded wagon the lever sets the pressure itself
        load_mass: 0.0,
        ..DistributorSetup::default()
    };
    for (delay, lever, applied, fill, release) in [
        (BrakeDelays::G, 1.5, 1.736, 22.81, 33.89),
        (BrakeDelays::G, 2.6, 2.870, 21.98, 40.82),
        (BrakeDelays::G, 3.8, 3.991, 21.15, 43.98),
        (BrakeDelays::P, 1.5, 1.737, 3.84, 10.98),
        (BrakeDelays::P, 2.6, 2.871, 3.71, 13.18),
        (BrakeDelays::P, 3.8, 3.995, 3.62, 14.19),
    ] {
        let mut rig = make(&setup, delay, lever);
        assert!(rig.hold(5.0, 180.0) < 0.05);
        let mut course = Vec::new();
        rig.pipe = 0.0;
        for _ in 0..6000 {
            rig.step();
            course.push(rig.cylinder());
        }
        let reached = rig.cylinder();
        let filled = course
            .iter()
            .filter(|&&pressure| pressure < 0.95 * reached)
            .count() as f64
            * 0.01;
        rig.pipe = 5.0;
        let released = rig.until(|rig| rig.cylinder() <= 0.4);
        // the original allows the times 5 %
        assert!(
            (reached - applied).abs() < 0.01 * applied,
            "{delay:?} {lever}: {reached}"
        );
        assert!(
            (filled - fill).abs() < 0.02 * fill,
            "{delay:?} {lever}: {filled} s"
        );
        assert!(
            (released - release).abs() < 0.02 * release,
            "{delay:?} {lever}: {released} s"
        );
    }
}

/// What a driver goes by to know that the train brake works: the control reservoir charged, or the valve braking when it
/// has none.
fn acts(valve: &dyn Distributor) -> bool {
    valve.control_pressure() >= 5.0 - 0.5
        || (!valve.has_control_reservoir() && valve.base().status.contains(BrakeStatus::HOLD))
}

#[test]
fn the_train_brake_acts_all_through_an_application() {
    for valve in VALVES {
        let mut rig = make(&wagon(valve), BrakeDelays::P, 42.2);
        rig.hold(5.0, 90.0);
        assert!(acts(&*rig.valve), "{valve}");
        for pipe in [4.5, 4.2, 3.9, 3.5] {
            rig.pipe = pipe;
            for _ in 0..1000 {
                rig.step();
                assert!(acts(&*rig.valve), "{valve} at {pipe}");
            }
            assert!(rig.cylinder() > 0.1, "{valve} at {pipe}");
        }
    }
}

/// Without a control reservoir a cold valve doesn't act until its auxiliary reservoir is charged, nor after a release.
#[test]
fn a_westinghouse_valve_acts_while_applied_and_not_while_it_charges() {
    let mut rig = make(&wagon("W"), BrakeDelays::P, 42.2);
    assert!(!rig.valve.has_control_reservoir());
    rig.valve.empty();
    rig.hold(5.0, 5.0);
    assert!(rig.auxiliary() < 4.5);
    assert!(!acts(&*rig.valve));
    rig.run(300.0);
    assert!(acts(&*rig.valve));
    assert!(rig.hold(4.0, 20.0) > 0.4);
    assert!(rig.valve.control_pressure() < 4.5);
    assert!(acts(&*rig.valve));
    rig.hold(5.0, 3.0);
    assert!(rig.valve.control_pressure() < 4.5);
    assert!(!acts(&*rig.valve));
    rig.run(300.0);
    assert!(acts(&*rig.valve));
}

/// The course of tests/unit/test_brake_cycle.cpp, with what holds for every vehicle of the original.
#[test]
fn every_valve_through_the_whole_cycle() {
    for valve in VALVES {
        for delay in [BrakeDelays::G, BrakeDelays::P, BrakeDelays::R] {
            let mut rig = make(&wagon(valve), delay, 42.2);
            let [charge, light, medium, full, _, _, _, emergency, _] = [
                (5.0, 90.0),
                (4.6, 20.0),
                (4.2, 20.0),
                (3.5, 20.0),
                (5.0, 40.0),
                (5.4, 15.0),
                (5.0, 45.0),
                (0.0, 15.0),
                (5.0, 90.0),
            ]
            .map(|(pipe, seconds)| rig.hold(pipe, seconds));
            let all = format!("{valve} {delay:?}: {charge} {light} {medium} {full} {emergency}");
            assert!(charge < 0.1, "{all}");
            assert!(light <= medium && medium <= full + 0.01, "{all}");
            assert!(full > 1.0, "{all}");
            assert!(emergency > 0.5, "{all}");
        }
    }
}

/// Braked at full service, the request against slipping for 2 s and the button of the releaser for 3 s: the button lets the
/// cylinders of the LSt out for good, and not those of the KE.
#[test]
fn the_releaser_button_works_on_the_lst_and_not_on_the_ke() {
    for (valve, releases) in [("KE", false), ("LSt", true)] {
        let mut rig = make(&wagon(valve), BrakeDelays::P, 63.0);
        rig.main = 8.0;
        rig.hold(5.0, 60.0);
        assert!(rig.hold(3.5, 10.0) > 2.0, "{valve}");
        rig.valve.base_mut().set_anti_slip(true, true);
        rig.run(2.0);
        rig.valve.base_mut().set_anti_slip(false, false);
        rig.run(3.0);
        rig.valve.base_mut().buttons = UniversalButtons::RELEASE;
        rig.run(3.0);
        rig.valve.base_mut().buttons = UniversalButtons::NONE;
        assert_eq!(rig.cylinder() < 1.0, releases, "{valve}");
        rig.run(40.0);
        assert_eq!(rig.cylinder() < 0.1, releases, "{valve}");
    }
}
