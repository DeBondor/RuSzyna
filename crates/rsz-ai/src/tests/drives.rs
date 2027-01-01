// SPDX-License-Identifier: MPL-2.0
//! What the driver asks the vehicle for before he acts: whether its drives wait for the controller at zero, whether it is done
//! with a command, what voltage it needs, and what he tells the world of his engine.

use rsz_core::VehicleId;
use rsz_physics::commands::relay::put_command;
use rsz_physics::types::LoadExchange;
use rsz_vehicle_def::fiz::{AcceptedLoad, EngineKind, FizDef, SupplySystem};

use super::powerless::motor;
use super::surroundings::own;
use crate::testing::{Yard, track};

fn engine(change: fn(&mut FizDef)) -> (Yard, VehicleId) {
    let mut yard = Yard::new(&track("line", 0.0, 2000.0, ""));
    let id = yard.put("engine", "line", 500.0, |fiz| {
        motor(fiz);
        change(fiz);
    });
    yard.man(id, false);
    (yard, id)
}

/// A drive cut off over 80 km/h, which comes back under 50 km/h and with the controller at zero; the shunting mode goes to 10 km/h.
fn cut_drive(fiz: &mut FizDef) {
    fiz.engine.kind = EngineKind::ElectricInductionMotor;
    fiz.power.engine = Default::default();
    let cut = &mut fiz.induction.traction_cut;
    (cut.speed, cut.reset_speed, cut.reset_at_zero) = (80.0, 50.0, true);
    cut.shunt_speed = 10.0;
}

#[test]
fn a_drive_cut_off_by_its_speed_gets_the_controller_at_zero() {
    // the position from 3, and whether the shunting mode is still on
    let goes = |speed: f64, cut_off: bool| {
        let (mut yard, id) = engine(cut_drive);
        let state = own(&mut yard, id);
        state.controllers.main = 3;
        state.traction.cut_by_speed = cut_off;
        state.traction.high_overload_threshold = true;
        state.traction.main.line_breaker.closed = true;
        (state.body.velocity, state.body.speed) = (speed / 3.6, speed);
        yard.with(id, |driver, scene| {
            driver.train.ready = true;
            driver.train.motors_overloaded = false;
            driver.inc_speed(scene);
        });
        let state = own(&mut yard, id);
        (state.controllers.main, state.traction.high_overload_threshold)
    };
    assert_eq!(goes(40.0, true), (0, false));
    assert_eq!(goes(60.0, true), (4, false), "too fast for it to come back");
    assert_eq!(goes(40.0, false), (4, false));
}

#[test]
fn he_leaves_a_command_of_the_load_until_its_end() {
    let after = |text: &str, away: f64| {
        let (mut yard, id) = engine(|fiz| {
            fiz.load.accepted = vec![AcceptedLoad {
                name: "coal".into(),
                ..AcceptedLoad::default()
            }];
            (fiz.load.max, fiz.load.loading_speed) = (50.0, 5.0);
        });
        own(&mut yard, id).load.capacity = 50.0;
        let fleet = yard.vehicles.fleet_mut();
        fleet.with_turn(id, |turn| {
            let place = turn.state().body.location + rsz_core::glam::DVec3::X * away;
            put_command(turn, text, 20.0, 5.0, place);
        });
        yard.with(id, |driver, scene| driver.take_vehicle_command(scene));
        let state = own(&mut yard, id);
        let waits = state.pending_command.command.is_some() || !state.pending_command.text.is_empty();
        (waits, state.load.exchange.has(LoadExchange::LOADING))
    };
    assert_eq!(after("Load=coal", 0.0), (true, true));
    // one it can't do he reads, and it is gone
    assert_eq!(after("Load=passengers", 0.0), (false, false));
    assert_eq!(after("Load=coal", 100.0), (false, false));
    assert_eq!(after("SetVelocity", 0.0), (false, false));
}

#[test]
fn the_least_voltage_is_that_of_the_supply_system() {
    let (mut yard, id) = engine(|fiz| {
        fiz.engine.kind = EngineKind::ElectricInductionMotor;
        fiz.induction.supply_systems = vec![SupplySystem {
            number: 2,
            nominal_voltage: 15_000.0,
            min_voltage: 11_000.0,
            max_voltage: 18_000.0,
            ..SupplySystem::default()
        }];
    });
    let least = |yard: &mut Yard| yard.with(id, |driver, scene| driver.traction_voltage(scene)).1;
    assert_eq!(least(&mut yard), 2000.0);
    own(&mut yard, id).traction.supply_system = 2;
    assert_eq!(least(&mut yard), 11_000.0);
}

#[test]
fn the_world_knows_whether_his_engine_works() {
    let (mut yard, id) = engine(|_| {});
    for works in [false, true, false] {
        yard.with(id, |driver, _| driver.power.engine_active = works);
        // it has no other way to be read
        let world = format!("{:?}", yard.vehicles.vehicle(id).expect("there").state);
        assert_eq!(world.contains("engineless: true"), !works, "{works}");
    }
}
