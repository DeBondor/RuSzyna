// SPDX-License-Identifier: MPL-2.0
//! The field of a diesel-electric shunted by the button of its driver, and the vigilance device held pressed: the SM42.

use rsz_core::VehicleId;
use rsz_physics::VehicleState;
use rsz_physics::controllers::field_shunting::Attempt;
use rsz_vehicle_def::fiz::{EngineKind, FizDef, GeneratorPosition, ShuntRelay};

use crate::testing::{Yard, track};

/// Eleven positions, the button on 6 and 7, the field shunted from 33 km/h.
fn sm42(fiz: &mut FizDef) {
    fiz.engine.kind = EngineKind::DieselElectric;
    fiz.body.power = 590.0;
    fiz.control.main_positions = 11;
    fiz.control.second_positions = 1;
    (fiz.control.shunt_button_first, fiz.control.shunt_button_last) = (6, 7);
    fiz.series.shunt_relays = vec![ShuntRelay { up: 33.0, down: 0.0 }];
    fiz.diesel_electric.positions = (0..=11)
        .map(|position| GeneratorPosition {
            rpm: if position == 11 { 1000.0 } else { 712.0 },
            ..GeneratorPosition::default()
        })
        .collect();
}

fn state(yard: &mut Yard, id: VehicleId) -> &mut VehicleState {
    &mut (yard.vehicles.fleet_mut().vehicle_mut(id).expect("there")).state
}

/// An engine at 40 km/h on a position of the controller, the engine of it turning so fast.
fn engine(change: fn(&mut FizDef), main: i32, rpm: f64) -> (Yard, VehicleId) {
    let mut yard = Yard::new(&track("line", 0.0, 2000.0, ""));
    let id = yard.put("engine", "line", 500.0, |fiz| {
        sm42(fiz);
        change(fiz);
    });
    yard.man(id, false);
    let state = state(&mut yard, id);
    state.controllers.main = main;
    (state.body.velocity, state.body.speed) = (40.0 / 3.6, 40.0);
    state.traction.revolutions = rpm / 60.0;
    let main = &mut state.traction.main;
    (main.contactors.closed, main.line_breaker.closed) = (true, true);
    main.contactors.since_switch = 100.0;
    yard.with(id, |driver, _| {
        driver.train.ready = true;
        driver.train.motors_overloaded = false;
    });
    (yard, id)
}

fn more(yard: &mut Yard, id: VehicleId) -> (bool, i32, i32) {
    let went = yard.with(id, |driver, scene| driver.inc_speed(scene));
    let controllers = &state(yard, id).controllers;
    (went, controllers.main, controllers.second)
}

#[test]
fn he_goes_back_to_the_button_waits_for_the_engine_and_presses_it() {
    let (mut yard, id) = engine(|_| {}, 11, 1000.0);
    assert_eq!(more(&mut yard, id), (true, 7, 0));
    assert!(yard.driver(id).power.shunt_button.begun);
    // the engine still at the revolutions of 11
    assert_eq!(more(&mut yard, id), (true, 7, 0));
    state(&mut yard, id).traction.revolutions = 712.0 / 60.0;
    assert_eq!(more(&mut yard, id), (true, 7, 1));
    assert!(!yard.driver(id).power.shunt_button.begun);
    // and up again from there
    assert_eq!(more(&mut yard, id), (true, 8, 1));
}

#[test]
fn without_the_button_he_shunts_from_the_last_position_as_before() {
    let (mut yard, id) = engine(|fiz| fiz.control.shunt_button_first = 0, 11, 1000.0);
    assert_eq!(more(&mut yard, id), (true, 11, 1));
}

#[test]
fn a_field_the_relay_took_back_is_a_refusal_he_remembers() {
    let (mut yard, id) = engine(|_| {}, 11, 1000.0);
    state(&mut yard, id).controllers.second = 1;
    yard.with(id, |driver, scene| driver.leave_shunt_button(scene));
    state(&mut yard, id).controllers.second = 0;
    yard.with(id, |driver, scene| driver.look_at_shunt_button(scene));
    assert!(yard.driver(id).power.shunt_button.refused);
    // 35 km/h is over the 33 of the shunting, and under the 36.3 he now waits for
    state(&mut yard, id).body.speed = 35.0;
    assert_eq!(more(&mut yard, id).1, 11);
    state(&mut yard, id).controllers.second = 0;
    state(&mut yard, id).body.speed = 37.0;
    assert_eq!(more(&mut yard, id), (true, 7, 0));
    // a person keeps nothing of it
    yard.with(id, |driver, scene| {
        driver.person = true;
        driver.look_at_shunt_button(scene);
    });
    assert_eq!(yard.driver(id).power.shunt_button, Attempt::default());
}

/// Whether the vigilance button of the vehicle is down: held too long it alarms.
fn held(yard: &mut Yard, id: VehicleId) -> bool {
    let security = &mut state(yard, id).security.protection.security;
    security.snapshot()[5] != 0.0
}

#[test]
fn a_passive_vigilance_device_is_held_by_the_computer_until_a_person_takes_over() {
    for (passive, holds) in [(true, true), (false, false)] {
        let mut yard = Yard::new(&track("line", 0.0, 2000.0, ""));
        let id = yard.put("engine", "line", 500.0, |fiz| {
            fiz.control.security.given = true;
            fiz.control.security.vigilance = true;
            fiz.control.security.passive = passive;
        });
        yard.man(id, false);
        // before the reverser leaves neutral, too
        state(&mut yard, id).controllers.direction = 0;
        yard.with(id, |driver, scene| driver.control_security_system(scene, 0.1));
        assert_eq!(held(&mut yard, id), holds);
        yard.with(id, |driver, scene| driver.take_control(scene, false, true));
        assert!(!held(&mut yard, id), "let go for the person");
        yard.with(id, |driver, scene| driver.control_security_system(scene, 0.1));
        assert!(!held(&mut yard, id), "a person holds it themselves");
    }
}
