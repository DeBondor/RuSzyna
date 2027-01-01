// SPDX-License-Identifier: MPL-2.0
//! A section run without power ahead: shut off and lowered in time, and no power taken on it.

use rsz_core::{End, VehicleId};
use rsz_vehicle_def::fiz::{
    CurrentCollector, EngineKind, FizDef, GeneratorPosition, SourceDetails, SourceKind,
};

use super::surroundings::own;
use crate::hints::Hint;
use crate::orders::Orders;
use crate::powerless_section::Running;
use crate::testing::{Yard, track};

/// An engine which takes its power from the wire.
pub(super) fn motor(fiz: &mut FizDef) {
    fiz.engine.kind = EngineKind::Dumb;
    fiz.body.power = 2000.0;
    fiz.control.main_positions = 4;
    fiz.power.engine.kind = SourceKind::CurrentCollector;
    fiz.power.engine.details = SourceDetails::CurrentCollector(CurrentCollector {
        count: 2,
        min_voltage: 2000.0,
        max_voltage: 4000.0,
        ..CurrentCollector::default()
    });
}

/// An engine at 72 km/h, its head so far before a section of 200 m with this number in `overhead`.
fn before(overhead: f64, distance: f64, person: bool, change: fn(&mut FizDef)) -> (Yard, VehicleId) {
    let line = track("line", 0.0, 1000.0, "")
        + &track("section", 1000.0, 1200.0, &format!("overhead {overhead}"))
        + &track("on", 1200.0, 3000.0, "");
    let mut yard = Yard::new(&line);
    let id = yard.put("engine", "line", 1000.0 - distance, |fiz| {
        motor(fiz);
        change(fiz);
    });
    yard.man(id, person);
    let state = own(&mut yard, id);
    (state.body.velocity, state.body.speed) = (20.0, 72.0);
    state.traction.main.line_breaker.closed = true;
    for end in End::BOTH {
        state.electrics.pantographs[end].valve.active = true;
        state.electrics.pantographs[end].active = true;
        state.electrics.pantograph_circuit.voltage[end] = 3000.0;
    }
    state.electrics.pantograph_circuit.supply_voltage = 3000.0;
    yard.with(id, |driver, scene| {
        driver.take_controls(scene);
        driver.power.voltage = 3000.0;
        driver.train.ready = true;
        driver.train.motors_overloaded = false;
        driver.assignment.list.set_current(Orders::OBEY_TRAIN);
    });
    yard.look(id);
    (yard, id)
}

#[test]
fn he_sees_the_section_in_his_table() {
    for (overhead, distance, runs) in [
        (-1.0, 50.0, Running::Usual),
        (0.0, 115.0, Running::Usual),
        (0.0, 85.0, Running::Coasting),
        (1.0, 260.0, Running::Usual),
        (1.0, 200.0, Running::Lowered),
    ] {
        let (yard, id) = before(overhead, distance, false, |_| {});
        assert_eq!(
            yard.driver(id).power.powerless_ahead,
            runs,
            "{overhead} {distance}"
        );
    }
    // it asks nothing of an engine which takes nothing from the wire
    let (yard, id) = before(0.0, 50.0, false, |fiz| fiz.power.engine = Default::default());
    assert_eq!(yard.driver(id).power.powerless_ahead, Running::Usual);
}

#[test]
fn he_asks_for_what_the_sections_take_before_he_comes_to_them() {
    let asked = |overhead: f64, distance: f64, rule: bool| {
        let (mut yard, id) = before(overhead, distance, true, |_| {});
        yard.settings.powerless_ahead = rule;
        own(&mut yard, id).controllers.main = 1;
        yard.look(id);
        let hints =
            super::surroundings::hints(&mut yard, id, |driver, scene| driver.control_pantographs(scene));
        let has = |hint| hints.contains(&hint);
        (
            has(Hint::ControllerToZero),
            has(Hint::FrontPantographDown) && has(Hint::RearPantographDown),
        )
    };
    assert_eq!(asked(0.0, 85.0, true), (true, false));
    assert_eq!(asked(1.0, 200.0, true), (true, true));
    assert_eq!(asked(-1.0, 85.0, true), (false, false));
    // as in REF with the setting off
    assert_eq!(asked(0.0, 85.0, false), (false, false));
    assert_eq!(asked(1.0, 200.0, false), (false, false));
}

#[test]
fn he_takes_no_power_there_unless_he_goes_too_slowly_to_run_through() {
    let goes_up = |overhead: f64, speed: f64, rule: bool| {
        let (mut yard, id) = before(overhead, 85.0, false, |_| {});
        yard.settings.powerless_ahead = rule;
        let body = &mut own(&mut yard, id).body;
        (body.velocity, body.speed) = (speed / 3.6, speed);
        yard.look(id);
        yard.with(id, |driver, scene| driver.inc_speed(scene));
        own(&mut yard, id).controllers.main == 1
    };
    assert!(!goes_up(0.0, 72.0, true));
    assert!(goes_up(0.0, 15.0, true));
    assert!(goes_up(-1.0, 72.0, true));
    assert!(goes_up(0.0, 72.0, false));
}

/// Near the speed of the relay he takes positions off, one in some seconds.
#[test]
fn the_overspeed_relay_of_the_excitation_isnt_run_into() {
    let positions = |relay: f64, speed: f64, person: bool| {
        let mut yard = Yard::new(&track("line", 0.0, 2000.0, ""));
        let id = yard.put("engine", "line", 500.0, |fiz| {
            fiz.engine.kind = EngineKind::DieselElectric;
            fiz.body.power = 1000.0;
            fiz.control.main_positions = 15;
            fiz.diesel_electric.overspeed = relay;
            fiz.diesel_electric.positions = vec![GeneratorPosition::default(); 16];
        });
        yard.man(id, person);
        let state = own(&mut yard, id);
        state.controllers.main = 15;
        state.traction.main.contactors.closed = true;
        (state.body.velocity, state.body.speed) = (speed / 3.6, speed);
        yard.with(id, |driver, scene| {
            driver.speeds.desired = 120.0;
            driver.speeds.acceleration = 0.1;
            driver.train.ready = true;
            driver.train.motors_overloaded = false;
            driver.train.acceleration = 0.0;
            driver.control_tractive_and_braking_force(scene);
            // at once again: one position in its time
            driver.control_tractive_and_braking_force(scene);
        });
        own(&mut yard, id).controllers.main
    };
    assert_eq!(positions(103.0, 102.5, false), 14);
    assert_eq!(positions(103.0, 60.0, false), 15);
    assert_eq!(positions(0.0, 102.5, false), 15, "no such relay");
    assert_eq!(positions(103.0, 102.5, true), 15, "a person sees to it");
}
