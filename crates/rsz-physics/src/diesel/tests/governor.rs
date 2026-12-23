// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_sm31.cpp, tests/unit/test_sm41.cpp
//! The engine by the balance of its moments, and its governor.

use rsz_vehicle_def::fiz::{FillStep, FullLoadPoint, Governor, PartLoadPoint};

use super::bench::{Fiz, SM31_BOOK, STEP, near, sm31_driven};
use crate::diesel::governor::{EngineMap, GovernorInput, has_fill_steps, step_of};
use crate::diesel::state::GovernorState;

/// The governor of the book with the top of the positions of the SM31.
fn sm31() -> (Governor, GovernorState) {
    let mut state = GovernorState::default();
    state.set_rating(1000.0, 811.0);
    (Governor::default(), state)
}

fn go(governor: &Governor, state: &mut GovernorState, rpm: f64, set: f64, load: f64, dt: f64) -> f64 {
    let input = GovernorInput {
        set_revolutions: set / 60.0,
        revolutions: rpm / 60.0,
        load,
        dt,
        rack_limit: 1.0,
    };
    60.0 * state.update(governor, &input)
}

#[test]
fn the_moment_at_full_load_is_that_of_the_top_position_and_the_own_needs_with_a_reserve() {
    let (governor, state) = sm31();
    let map = EngineMap::new(&governor, &state);
    let top = 1.1 * (811e3 / 0.94 + 0.15 * 811e3);
    near(map.full_load_power(1000.0), top, 1e-9);
    near(map.full_load_power(496.0), top * 0.496, 1e-9);
    near(map.auxiliary_power(496.0), 0.15 * 811e3 * 0.496, 1e-9);
    near(map.steady_rack(1000.0 / 60.0, 811.0), 1.0 / 1.1, 1e-9);
    near(map.steady_rack(1000.0 / 60.0, 0.0), 0.15 * 811e3 / top, 1e-9);
}

#[test]
fn a_load_of_600_kw_at_once_dips_the_engine_and_it_recovers() {
    let (governor, mut state) = sm31();
    state.engage(&governor, 1000.0 / 60.0, 0.0, None);
    let mut rpm = 1000.0;
    let (mut lowest, mut last_away) = (rpm, 0.0);
    for step in 0..2000 {
        let load = if f64::from(step) * STEP >= 1.0 { 600.0 } else { 0.0 };
        rpm = go(&governor, &mut state, rpm, 1000.0, load, STEP);
        lowest = f64::min(lowest, rpm);
        if (rpm - 1000.0).abs() > 5.0 {
            last_away = f64::from(step + 1) * STEP;
        }
        // within the 20 rpm of the book
        assert!(step < 1000 || (rpm - 1000.0).abs() < 20.0);
    }
    near(1000.0 - lowest, 157.0, 0.05);
    assert!(last_away - 1.0 < 12.0, "back after {last_away} s");
    assert!((rpm - 1000.0).abs() < 2.0, "{rpm}");
}

#[test]
fn the_length_of_the_step_does_not_change_the_answer() {
    let (governor, mut coarse) = sm31();
    let mut fine = coarse.clone();
    coarse.engage(&governor, 1000.0 / 60.0, 0.0, None);
    fine.engage(&governor, 1000.0 / 60.0, 0.0, None);
    let (mut one, mut other) = (1000.0, 1000.0);
    let (mut lowest, mut farthest) = (1000.0, 0.0);
    for _ in 0..300 {
        one = go(&governor, &mut coarse, one, 1000.0, 600.0, 0.033);
        for _ in 0..33 {
            other = go(&governor, &mut fine, other, 1000.0, 600.0, 0.001);
        }
        lowest = f64::min(lowest, other);
        farthest = f64::max(farthest, (one - other).abs());
    }
    assert!(1000.0 - lowest > 100.0);
    assert!(farthest < 1.0, "{farthest}");
    near(one, other, 1e-4);
}

#[test]
fn primed_without_time_passing_the_rack_stays_where_it_is() {
    let (mut governor, mut state) = sm31();
    governor.rack_time = 0.0;
    state.prime(&governor, 300.0 / 60.0, 100.0 / 60.0, 0.0);
    assert_eq!(state.rack, 0.0);
    state.prime(&governor, 300.0 / 60.0, 100.0 / 60.0, 0.01);
    assert!(state.rack.is_finite() && state.rack > 0.0);
}

#[test]
fn a_governor_primed_goes_on_with_its_rack_one_which_is_not_starts_where_it_holds_the_engine() {
    let (governor, mut state) = sm31();
    let mut primed = state.clone();
    primed.prime(&governor, 496.0 / 60.0, 300.0 / 60.0, 0.05);
    let rack = primed.rack;
    primed.engage(&governor, 300.0 / 60.0, 0.0, Some(496.0 / 60.0));
    assert_eq!(primed.rack, rack);
    near(primed.set_revolutions, 496.0 / 60.0, 1e-12);

    state.engage(&governor, 496.0 / 60.0, 0.0, None);
    let map = EngineMap::new(&governor, &state);
    near(state.rack, map.steady_rack(496.0 / 60.0, 0.0), 1e-12);
    near(state.set_revolutions, 496.0 / 60.0, 1e-12);
    state.disengage();
    assert!(!state.engaged && state.rack == 0.0 && state.has_rating());
}

#[test]
fn a_time_which_is_none_leaves_the_revolutions() {
    let (governor, mut state) = sm31();
    state.engage(&governor, 10.0, 0.0, None);
    for dt in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(go(&governor, &mut state, 600.0, 1000.0, 0.0, dt), 600.0);
    }
}

#[test]
fn a_governor_with_a_droop_lets_the_loaded_engine_run_slower_up_to_the_stop_of_its_rack() {
    let (mut governor, mut state) = sm31();
    governor.enabled = true;
    governor.droop = 0.1;
    let settle = |state: &mut GovernorState, load: f64, rack_limit: f64| {
        state.engage(&governor, 1000.0 / 60.0, 0.0, None);
        let mut revolutions = 1000.0 / 60.0;
        for _ in 0..6000 {
            revolutions = state.update(
                &governor,
                &GovernorInput {
                    set_revolutions: 1000.0 / 60.0,
                    revolutions,
                    load,
                    dt: STEP,
                    rack_limit,
                },
            );
        }
        (60.0 * revolutions, state.rack)
    };
    let (idle, _) = settle(&mut state.clone(), 0.0, 1.0);
    let (loaded, rack) = settle(&mut state.clone(), 600.0, 1.0);
    // 10 % slower at the full rack
    near(loaded, 1000.0 * (1.0 - 0.1 * rack), 1e-3);
    assert!(loaded < idle - 20.0, "{loaded} {idle}");
    let (_, held) = settle(&mut state, 300.0, 0.4);
    assert!(held <= 0.4 + 1e-9, "{held}");
}

#[test]
fn the_steps_of_the_fill_act_only_with_the_governor_itself() {
    let step = |no_load_rpm, rack_stop| FillStep {
        no_load_rpm,
        rack_stop,
    };
    let mut governor = Governor {
        enabled: true,
        droop: 0.05,
        fill_steps: vec![step(500.0, 0.3), step(800.0, 1.0)],
        ..Governor::default()
    };
    assert!(has_fill_steps(&governor));
    assert_eq!(step_of(&governor, 0).no_load_rpm, 500.0);
    assert_eq!(step_of(&governor, 1).no_load_rpm, 800.0);
    // past the last one that, under the first one that
    assert_eq!(step_of(&governor, 9).no_load_rpm, 800.0);
    assert_eq!(step_of(&governor, -3).no_load_rpm, 500.0);
    governor.enabled = false;
    assert!(!has_fill_steps(&governor));
}

/// An engine with a map of its half, three quarters and full fuel, as that of the SM41 is made of.
fn mapped() -> Governor {
    let full = |rpm, fuel_moment, friction| FullLoadPoint {
        rpm,
        fuel_moment,
        air_moment: fuel_moment,
        friction,
    };
    let part = |rpm, moments: [f64; 2], consumption: [f64; 3]| PartLoadPoint {
        rpm,
        moments: moments.to_vec(),
        consumption: consumption.to_vec(),
    };
    Governor {
        enabled: true,
        full_load: vec![full(500.0, 3000.0, 800.0), full(1100.0, 3900.0, 1300.0)],
        part_fills: vec![0.5, 0.75],
        part_load: vec![
            part(500.0, [1200.0, 2400.0], [290.0, 250.0, 255.0]),
            part(1100.0, [1700.0, 2900.0], [282.0, 242.0, 244.0]),
        ],
        ..Governor::default()
    }
}

#[test]
fn a_map_of_the_engine_gives_the_moment_and_the_fuel_between_its_fills_in_straight_lines() {
    let governor = mapped();
    let (_, state) = sm31();
    let map = EngineMap::new(&governor, &state);
    assert!(map.has_fuel_map());
    near(map.moment(1.0, 1100.0), 3900.0, 1e-9);
    near(map.moment(0.75, 1100.0), 2900.0, 1e-9);
    near(map.moment(0.5, 1100.0), 1700.0, 1e-9);
    near(map.moment(0.625, 1100.0), 2300.0, 1e-9);
    near(map.moment(0.75, 800.0), 2650.0, 1e-9);
    // no fuel, the friction alone
    near(map.moment(0.0, 1100.0), -1300.0, 1e-9);
    // the fuel for the work [g/kWh]
    let consumption = |rack: f64| {
        let power = map.moment(rack, 1100.0) * 1100.0 * std::f64::consts::PI / 30.0;
        1.0e6 * map.fuel_rate(rack, 1100.0) / power
    };
    near(consumption(1.0), 244.0, 1e-9);
    near(consumption(0.75), 242.0, 1e-9);
    near(consumption(0.625), 262.0, 1e-9);
    near(consumption(0.5), 282.0, 1e-9);
    // under the least fill the fuel goes with the indicated moment
    let least = map.fuel_rate(0.5, 1100.0);
    near(map.fuel_rate(0.25, 1100.0), 0.5 * least, 1e-9);
    // the rack for a moment is that giving it
    near(map.moment(map.rack_for(2500.0, 900.0), 900.0), 2500.0, 0.001);
}

#[test]
fn under_the_least_fill_of_a_map_giving_it_no_moment_the_fuel_is_none_not_a_nan() {
    let mut governor = mapped();
    governor.full_load.clear();
    let (_, state) = sm31();
    for moment in [0.0, -100.0] {
        for point in &mut governor.part_load {
            point.moments[0] = moment;
        }
        let rate = EngineMap::new(&governor, &state).fuel_rate(0.25, 1000.0);
        assert!(rate.is_finite());
        near(rate, 0.0, 1e-12);
    }
}

#[test]
fn a_definition_gives_the_governor_its_keys_and_without_them_there_is_none() {
    let plain = Fiz::of(SM31_BOOK).build();
    assert!(!plain.fiz.diesel_electric.governor.enabled);
    let governed = Fiz::of(SM31_BOOK)
        .engine(&[
            ("DieselTorqueModel", "Yes"),
            ("EngineInertia", "250"),
            ("GovernorGain", "2.5"),
            ("GovernorTi", "1.5"),
            ("RackTime", "0.2"),
            ("GeneratorEff", "0.95"),
        ])
        .build();
    let governor = &governed.fiz.diesel_electric.governor;
    assert!(governor.enabled);
    assert_eq!(
        (governor.inertia, governor.gain, governor.integral_time),
        (250.0, 2.5, 1.5)
    );
    assert_eq!((governor.rack_time, governor.generator_efficiency), (0.2, 0.95));
}

#[test]
fn keys_the_physics_divides_by_are_taken_only_over_0() {
    let bad = sm31_driven()
        .engine(&[
            ("DieselTorqueModel", "Yes"),
            ("EngineInertia", "0"),
            ("GovernorTi", "0"),
            ("GeneratorEff", "-1"),
            ("CrankingTime", "0"),
            ("GovernorGain", "0"),
        ])
        .build();
    let governor = &bad.fiz.diesel_electric.governor;
    assert_eq!((governor.inertia, governor.integral_time), (210.0, 1.2));
    assert_eq!(
        (governor.generator_efficiency, governor.cranking_time),
        (0.94, 1.5)
    );
    assert_eq!(governor.gain, 3.0);
}
