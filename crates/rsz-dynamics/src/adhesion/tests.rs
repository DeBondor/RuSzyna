// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_sm31.cpp
use super::*;
use crate::num::testing::{approx, approx_eps};
use proptest::prelude::*;

#[test]
fn the_law_nothing_at_no_creep_odd_rising_to_its_peak_and_falling_with_the_slip_velocity() {
    let dry = RailLaw::DRY;
    assert_eq!(dry.coefficient(0.0, 0.0, 0.004), 0.0);
    approx(
        dry.coefficient(-0.01, -0.1, 0.004),
        -dry.coefficient(0.01, 0.1, 0.004),
    );
    // Polach's formula at a creep of 0.04 (epsilon 10) and a slip velocity of 0.4 m/s
    let mu = 0.55 * (0.6 * (-0.6_f64 * 0.4).exp() + 0.4);
    let f = 2.0 / PI * (10.0 / (1.0 + 100.0) + 4.0_f64.atan());
    approx(dry.coefficient(0.04, 0.4, 0.004), mu * f);
    assert!(dry.coefficient(0.04, 4.0, 0.004) < dry.coefficient(0.04, 0.4, 0.004));
}

#[test]
fn the_rail_by_the_friction_of_the_track_and_the_sand() {
    let config = AdhesionConfig::default();
    let dry = config.rail(0.15, false);
    approx(dry.mu0, 0.55);
    approx(dry.k_a, 1.0);
    let wet = config.rail(0.15 * 0.30 / 0.55, false);
    approx(wet.mu0, 0.30);
    approx(wet.k_a, 0.30);
    approx(wet.b, 0.20);
    approx(config.rail(0.15 * 0.30 / 0.55, true).mu0, 0.40);
    // the sand doesn't take a dry rail further
    approx(config.rail(0.15, true).mu0, 0.55);
}

fn locomotive() -> AdhesionInput<'static> {
    AdhesionInput {
        speed: 5.0,
        radius: 0.55,
        inertia: 300.0,
        weight: 1.0e6,
        wheelsets: 6,
        powered: 6,
        tractive_force: 300e3,
        rail: AdhesionConfig::default().rail(0.15, false),
        dt: 0.01,
        // the bases of the vehicle, Bd and Ad
        pivot_base: 8.75,
        bogie_base: 3.9,
        ..AdhesionInput::default()
    }
}

#[test]
fn the_tractive_force_unloads_the_leading_bogie_and_the_leading_wheelset_of_each_bogie() {
    let config = AdhesionConfig {
        pivot_height: Some(0.85),
        ..AdhesionConfig::default()
    };
    let mut adhesion = WheelsetAdhesion::default();
    adhesion.update(&config, &locomotive());
    let loads: Vec<f64> = adhesion
        .wheelsets()
        .iter()
        .map(|wheelset| wheelset.load)
        .collect();
    assert_eq!(loads.len(), 6);
    approx(loads.iter().sum(), 1.0e6);
    assert!(loads[0] < loads[1] && loads[1] < loads[2]);
    let (leading, trailing): (f64, f64) = (loads[..3].iter().sum(), loads[3..].iter().sum());
    assert!(leading < trailing);
    // within a bogie: its 150 kN at 0.85 m over the rails against its 3.9 m
    approx(loads[2] - loads[0], 2.0 * 150e3 * 0.85 / 3.9);
    // between the bogies: 300 kN at 0.21 m between the couplers and the pivots against 8.75 m
    approx(trailing - leading, 2.0 * 300e3 * 0.21 / 8.75);
}

#[test]
fn on_a_dry_rail_the_wheels_hold_on_a_wet_one_the_same_force_spins_them() {
    let config = AdhesionConfig::default();
    let run = |rail, tractive_force| {
        let input = AdhesionInput {
            rail,
            tractive_force,
            ..locomotive()
        };
        let mut adhesion = WheelsetAdhesion::default();
        let mut force = 0.0;
        for _ in 0..500 {
            force = adhesion.update(&config, &input);
        }
        (adhesion, force)
    };
    let (dry, force) = run(RailLaw::DRY, 300e3);
    assert!(!dry.is_slipping());
    // steady, the rails give what the motors do
    approx_eps(force, 300e3, 1e-6);
    let (wet, force) = run(RailLaw::WET, 300e3);
    assert!(wet.is_slipping());
    assert!(force < 300e3);
    assert!(wet.rim_speed(5.0) > 5.5);
    let mut settled = wet;
    settled.reset();
    assert!(!settled.is_slipping());
    assert_eq!(settled.rim_speed(5.0), 5.0);
}

#[test]
fn a_braked_wheelset_locks_and_stays_locked_until_it_is_let_go() {
    let config = AdhesionConfig::default();
    let mut input = AdhesionInput {
        tractive_force: 0.0,
        brake_force: 600e3,
        rail: RailLaw::WET,
        ..locomotive()
    };
    let mut adhesion = WheelsetAdhesion::default();
    let mut force = 0.0;
    for _ in 0..500 {
        force = adhesion.update(&config, &input);
    }
    assert!(force < 0.0);
    // the rims stand still, and don't turn back
    approx_eps(adhesion.rim_speed(5.0), 0.0, 1e-9);
    input.brake_force = 0.0;
    for _ in 0..500 {
        force = adhesion.update(&config, &input);
    }
    approx_eps(adhesion.rim_speed(5.0), 5.0, 1e-6);
    approx_eps(force, 0.0, 1e-3);
}

#[test]
fn the_motors_sharing_the_force_unalike() {
    let config = AdhesionConfig::default();
    let shares = [1.0, 1.0, 0.0, 0.0, 0.0, 0.0];
    let input = AdhesionInput {
        tractive_force: 60e3,
        force_shares: Some(ForceShares {
            shares: &shares,
            divisor: 2.0,
        }),
        ..locomotive()
    };
    let mut adhesion = WheelsetAdhesion::default();
    for _ in 0..500 {
        adhesion.update(&config, &input);
    }
    let wheelsets = adhesion.wheelsets();
    approx_eps(wheelsets[0].force, 30e3, 1e-6);
    approx_eps(wheelsets[2].force, 0.0, 1e-3);
    // a list of another count is no list
    let short = AdhesionInput {
        force_shares: Some(ForceShares {
            shares: &shares[..2],
            divisor: 2.0,
        }),
        ..input
    };
    let mut adhesion = WheelsetAdhesion::default();
    for _ in 0..500 {
        adhesion.update(&config, &short);
    }
    approx_eps(adhesion.wheelsets()[2].force, 10e3, 1e-6);
}

#[test]
fn the_friction_falls_with_the_speed_where_the_book_has_it() {
    let mut config = AdhesionConfig::default();
    assert_eq!(config.speed_factor(30.0), 1.0);
    // the design adhesion of Curtius and Kniffler
    config.speed = Some(SpeedLaw {
        a: 0.161,
        b: 7.5,
        c: 44.0,
    });
    approx(config.speed_factor(0.0), 1.0);
    approx(
        config.speed_factor(100.0 / 3.6),
        (0.161 + 7.5 / 144.0) / (0.161 + 7.5 / 44.0),
    );
}

#[test]
fn a_vehicle_without_wheelsets_or_a_step_of_no_time_passes_the_force_on() {
    let config = AdhesionConfig::default();
    for input in [
        AdhesionInput {
            wheelsets: 0,
            ..locomotive()
        },
        AdhesionInput {
            dt: 0.0,
            ..locomotive()
        },
        AdhesionInput {
            inertia: 0.0,
            ..locomotive()
        },
    ] {
        assert_eq!(WheelsetAdhesion::default().update(&config, &input), 300e3);
    }
    let mut many = WheelsetAdhesion::default();
    many.update(
        &config,
        &AdhesionInput {
            wheelsets: usize::MAX,
            ..locomotive()
        },
    );
    assert_eq!(many.wheelsets().len(), MAX_WHEELSETS);
}

proptest! {
    #[test]
    fn any_step_of_the_wheelsets_gives_a_force_the_rails_can(
        speed in -60.0_f64..60.0, tractive in -1e6_f64..1e6, brake in 0.0_f64..1e6, friction in 0.0_f64..0.3, sand: bool,
        dt in 0.001_f64..0.1,
    ) {
        let config = AdhesionConfig::default();
        let input = AdhesionInput {
            speed, tractive_force: tractive, brake_force: brake, rail: config.rail(friction, sand), dt, ..locomotive()
        };
        let mut adhesion = WheelsetAdhesion::default();
        for _ in 0..50 {
            let force = adhesion.update(&config, &input);
            prop_assert!(force.is_finite());
            // both terms of the law together don't come over mu0 by more than a part
            prop_assert!(force.abs() <= 1.3 * input.rail.mu0 * 2.0e6 + 1.0);
        }
    }
}
