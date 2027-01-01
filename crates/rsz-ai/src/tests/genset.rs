// SPDX-License-Identifier: MPL-2.0
//! The driver of a dual-mode vehicle where the wire gives nothing: he goes over to its generator set, and back.

use rsz_core::{End, VehicleId};
use rsz_physics::types::TractionMode;
use rsz_vehicle_def::fiz::{AiHints, Couplings, FizDef, Genset};

use super::surroundings::{dual, own};
use crate::orders::Orders;
use crate::testing::{Yard, track};

fn with_set(fiz: &mut FizDef) {
    fiz.power.genset = Some(Genset {
        power: 400.0,
        voltage: 3000.0,
        idle_revolutions: 10.0,
        max_revolutions: 25.0,
        ..Genset::default()
    });
}

/// A dual-mode engine which stands under a dead wire, its pantographs up.
fn stalled(takes: bool, person: bool) -> (Yard, VehicleId) {
    let ai = AiHints {
        genset_takeover: takes,
        ..AiHints::default()
    };
    let (mut yard, id) = dual(with_set, "", ai);
    yard.with(id, |driver, _| {
        driver.person = person;
        driver.assignment.list.set_current(Orders::PREPARE_ENGINE);
        driver.power.engine_active = false;
    });
    let state = own(&mut yard, id);
    (state.body.velocity, state.body.speed) = (0.0, 0.0);
    state.electrics.pantograph_air.pressure = 5.0;
    state.electrics.pantograph_circuit.supply_voltage = 0.0;
    state.electrics.pantograph_circuit.voltage = Default::default();
    (yard, id)
}

/// He gets the engine ready, looking so many seconds after he first did.
fn prepare(yard: &mut Yard, id: VehicleId, seconds: f64) {
    yard.with(id, |driver, scene| {
        driver.timers.elapsed = 100.0 + seconds;
        driver.timers.action = 1.0;
        driver.prepare_engine(scene);
    });
}

fn on_set(yard: &mut Yard, id: VehicleId) -> (bool, bool) {
    let electrics = &own(yard, id).electrics;
    (
        electrics.traction_mode == TractionMode::Genset,
        electrics.genset.enabled,
    )
}

#[test]
fn after_ten_seconds_without_voltage_he_takes_the_set() {
    let (mut yard, id) = stalled(true, false);
    prepare(&mut yard, id, 0.0);
    prepare(&mut yard, id, 9.5);
    assert_eq!(on_set(&mut yard, id), (false, false));
    prepare(&mut yard, id, 10.0);
    assert_eq!(on_set(&mut yard, id), (true, true));
    assert!(yard.driver(id).power.genset.has_taken());
    // the wire live again at a stop: back to it
    let state = own(&mut yard, id);
    state.electrics.pantograph_circuit.supply_voltage = 3000.0;
    prepare(&mut yard, id, 11.0);
    assert_eq!(on_set(&mut yard, id), (false, false));
    assert!(!yard.driver(id).power.genset.has_taken());
}

#[test]
fn he_leaves_it_where_he_may_not_and_a_person_does_it_themselves() {
    for (takes, person) in [(false, false), (true, true)] {
        let (mut yard, id) = stalled(takes, person);
        for seconds in [0.0, 10.0, 60.0] {
            prepare(&mut yard, id, seconds);
        }
        assert_eq!(on_set(&mut yard, id), (false, false), "{takes} {person}");
    }
    // an empty tank is no help
    let (mut yard, id) = stalled(true, false);
    own(&mut yard, id).electrics.genset.fault = rsz_physics::electrics::state::GensetFault::Fuel;
    for seconds in [0.0, 10.0, 60.0] {
        prepare(&mut yard, id, seconds);
    }
    assert_eq!(on_set(&mut yard, id), (false, false));
}

#[test]
fn the_set_counts_as_his_power() {
    let (mut yard, id) = stalled(true, false);
    let voltages = |yard: &mut Yard| yard.with(id, |driver, scene| driver.traction_voltage(scene));
    assert_eq!(voltages(&mut yard), (0.0, 2000.0));
    let state = own(&mut yard, id);
    state.electrics.traction_mode = TractionMode::Genset;
    state.electrics.genset.voltage = 2900.0;
    // half of what the set holds is enough
    assert_eq!(voltages(&mut yard), (2900.0, 1500.0));
}

/// An engine and coaches with heaters, coupled by these; whether the engine heats, and the coaches.
fn heated(engines: u32, couplings: &[Couplings], heating_off: bool) -> (bool, Vec<bool>) {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let mut train = vec![yard.put("engine", "line", 500.0, |fiz| fiz.body.power = 2000.0)];
    for number in 0..couplings.len() {
        let offset = 486.0 - 14.0 * number as f64;
        train.push(yard.put(&format!("coach{number}"), "line", offset, |fiz| {
            fiz.heating.power = 40.0;
        }));
    }
    for (pair, couplings) in train.windows(2).zip(couplings) {
        yard.vehicles.fleet_mut().join_line(pair, *couplings);
    }
    yard.man(train[0], false);
    yard.with(train[0], |driver, scene| {
        driver.assignment.list.set_current(Orders::OBEY_TRAIN);
        driver.train.passenger = true;
        driver.train.engines = engines;
        driver.power.genset.heating_off = heating_off;
        driver.control_train_heating(scene);
    });
    let allowed: Vec<bool> = (train.iter())
        .map(|id| own(&mut yard, *id).electrics.heating.allowed)
        .collect();
    (allowed[0], allowed[1..].to_vec())
}

#[test]
fn a_coach_without_the_line_leaves_those_before_it_heated() {
    let plain = Couplings::COUPLER;
    let line = plain.with(Couplings::HEATING);
    assert_eq!(heated(1, &[line, line], false), (true, vec![true, true]));
    // REF heated none of them
    assert_eq!(heated(1, &[line, plain], false), (true, vec![true, true]));
    assert!(!heated(1, &[plain, plain], false).0);
    assert!(!heated(1, &[plain, line], false).0, "not joined to the engine");
}

#[test]
fn the_heating_he_switched_off_for_the_set_stays_off() {
    let line = Couplings::COUPLER.with(Couplings::HEATING);
    assert_eq!(heated(1, &[line, line], true), (false, vec![false, false]));
}

#[test]
fn heating_which_takes_more_than_half_of_the_set_is_switched_off_and_on_again_on_the_wire() {
    let (mut yard, id) = stalled(true, false);
    let coach = yard.put("coach", "line", 186.0, |fiz| fiz.heating.power = 300.0);
    let line = Couplings::COUPLER.with(Couplings::HEATING);
    yard.vehicles.fleet_mut().join_line(&[id, coach], line);
    own(&mut yard, coach).electrics.heating.on = true;
    let state = own(&mut yard, id);
    state.electrics.traction_mode = TractionMode::Genset;
    state.electrics.genset.enabled = true;
    state.electrics.genset.auxiliary_load = 190.0;
    let look = |yard: &mut Yard| {
        yard.with(id, |driver, scene| {
            driver.train.ends[End::Rear] = coach;
            driver.look_at_genset(scene);
            driver.power.genset.heating_off
        })
    };
    assert!(!look(&mut yard), "190 of 400 kW");
    own(&mut yard, id).electrics.genset.auxiliary_load = 210.0;
    assert!(look(&mut yard));
    assert!(!own(&mut yard, coach).electrics.heating.allowed);
    // he remembers it while the set feeds the train
    own(&mut yard, id).electrics.genset.auxiliary_load = 0.0;
    assert!(look(&mut yard));
    own(&mut yard, id).electrics.traction_mode = TractionMode::Catenary;
    assert!(!look(&mut yard));
}
