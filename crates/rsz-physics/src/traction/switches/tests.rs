// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_cab.cpp
//! When each switch does something, and to whom.

use rsz_core::VehicleId;
use rsz_vehicle_def::fiz::{FizDef, GeneratorPosition, Genset};

use super::*;
use crate::rig::Rig;
use crate::traction::tests::bench::{Bench, series_motors};

#[test]
fn the_current_switch_sets_both_thresholds_but_of_a_unit() {
    for (kind, low) in [(TrainKind::default(), 200), (TrainKind::Emu, 300)] {
        let mut bench = Bench::running(|fiz| fiz.body.kind = kind);
        bench.state_mut().traction.min_current = low;
        assert_eq!(bench.turn(|turn| current_switch(turn, true)), Ok(true));
        assert!(bench.state().traction.high_overload_threshold);
        assert_eq!(bench.state().traction.min_current, 300);
        assert_eq!(bench.turn(|turn| current_switch(turn, true)), Ok(false));
        assert_eq!(bench.turn(|turn| current_switch(turn, false)), Ok(true));
        assert_eq!(bench.state().traction.min_current, low);
    }
}

#[test]
fn of_a_diesel_with_a_shunt_mode_it_sets_that_mode_only() {
    let (electric, mechanical) = (EngineKind::DieselElectric, EngineKind::DieselEngine);
    // locked by the controller of the one, and by the reverser of the other
    for (kind, main, direction, done) in [
        (electric, 0, 1, true),
        (electric, 1, 1, false),
        (mechanical, 1, 0, true),
        (mechanical, 0, 1, false),
    ] {
        let mut bench = Bench::running(|fiz| fiz.engine.kind = kind);
        let controllers = &mut bench.state_mut().controllers;
        controllers.shunt_mode_allowed = true;
        controllers.main = main;
        controllers.direction = direction;
        assert_eq!(bench.turn(|turn| current_switch(turn, true)), Ok(done));
        assert_eq!(bench.state().controllers.shunt_mode, done);
        assert!(!bench.state().traction.high_overload_threshold);
    }
}

#[test]
fn the_current_of_the_automatic_start_has_two_settings() {
    let mut bench = Bench::running(|_| {});
    bench.state_mut().traction.min_current = 200;
    let mut switch = |on: bool| {
        let done = bench.turn(|turn| min_current_switch(turn, on)) == Ok(true);
        (done, bench.state().traction.min_current)
    };
    assert_eq!(
        [switch(false), switch(true), switch(true)],
        [(false, 200), (true, 300), (false, 300)]
    );
    assert_eq!(switch(false), (true, 200));
    // one setting alone, or no series motors
    let alone: fn(&mut FizDef) = |fiz| fiz.series.min_current_high = 200;
    let induction: fn(&mut FizDef) = |fiz| fiz.engine.kind = EngineKind::ElectricInductionMotor;
    for change in [alone, induction] {
        let mut bench = Bench::running(change);
        bench.state_mut().traction.min_current = 200;
        assert_eq!(bench.turn(|turn| min_current_switch(turn, true)), Ok(false));
    }
}

/// Vehicles joined with the control cable, the driver in the first one.
fn train(count: usize, change: impl Fn(&mut FizDef)) -> (Rig, Vec<VehicleId>) {
    let mut rig = Rig::new();
    let ids: Vec<_> = (0..count)
        .map(|_| {
            rig.add_with("engine", |fiz| {
                series_motors(fiz);
                change(fiz);
            })
        })
        .collect();
    assert_eq!(
        rig.join_all(Couplings::COUPLER.with(Couplings::CONTROL)),
        count - 1
    );
    rig.vehicle_mut(ids[0]).state.cab.active = 1;
    (rig, ids)
}

#[test]
fn the_source_of_a_dual_mode_vehicle_changes_with_the_breaker_open_in_the_whole_train() {
    let (mut rig, ids) = train(2, |fiz| fiz.power.genset = Some(Genset::default()));
    let switch = |rig: &mut Rig, mode: TractionMode| {
        let done = rig
            .fleet
            .with_turn(ids[0], |turn| traction_mode_switch(turn, mode, Scope::Consist));
        (
            done,
            [ids[0], ids[1]].map(|id| rig.state(id).electrics.traction_mode),
        )
    };
    let (wire, genset) = (TractionMode::default(), TractionMode::Genset);
    rig.vehicle_mut(ids[0]).state.traction.main.line_breaker.closed = true;
    assert_eq!(switch(&mut rig, genset), (Some(Ok(false)), [wire; 2]));
    rig.vehicle_mut(ids[0]).state.traction.main.line_breaker.closed = false;
    assert_eq!(switch(&mut rig, genset), (Some(Ok(true)), [genset; 2]));
    assert_eq!(switch(&mut rig, genset), (Some(Ok(false)), [genset; 2]));
    // without a generator set there is nothing to choose
    let mut bench = Bench::new(series_motors);
    let done = bench.turn(|turn| traction_mode_switch(turn, genset, Scope::Local));
    assert_eq!((done, bench.state().electrics.traction_mode), (Ok(false), wire));
}

#[test]
fn the_lever_of_the_electrodynamic_brake_goes_by_its_positions() {
    let split = |positions: i32| {
        Bench::running(|fiz| {
            fiz.brakes.dynamic.split_from_pneumatic = true;
            fiz.brakes.dynamic.controller_positions = positions;
        })
    };
    let mut bench = split(10);
    for _ in 0..5 {
        assert_eq!(bench.turn(|turn| inc_dynamic_brake_level(turn, 1.0)), Ok(true));
    }
    assert!((bench.turn(dynamic_brake_ratio) - 0.5).abs() < 1e-12);
    assert_eq!(bench.turn(|turn| dynamic_brake_level_set(turn, 2.0)), Ok(true));
    assert_eq!(bench.turn(dynamic_brake_ratio), 1.0);
    assert_eq!(bench.turn(|turn| inc_dynamic_brake_level(turn, 1.0)), Ok(false));
    let notches = (0..20)
        .take_while(|_| bench.turn(|turn| dec_dynamic_brake_level(turn, 1.0)) == Ok(true))
        .count();
    // a tenth isn't a whole number of bits: a last little step is left
    assert!((10..=11).contains(&notches), "{notches}");
    assert_eq!(bench.turn(dynamic_brake_ratio), 0.0);
    // without positions it is only set
    let mut bench = split(0);
    assert_eq!(bench.turn(|turn| inc_dynamic_brake_level(turn, 1.0)), Ok(false));
    assert_eq!(bench.turn(|turn| dynamic_brake_level_set(turn, 0.3)), Ok(true));
    assert_eq!(bench.turn(dynamic_brake_ratio), 0.3);
    // and a brake which goes with the pneumatic one has no lever
    let mut bench = Bench::running(|_| {});
    assert_eq!(bench.turn(|turn| inc_dynamic_brake_level(turn, 1.0)), Ok(false));
    assert_eq!(bench.turn(|turn| dynamic_brake_level_set(turn, 0.3)), Ok(false));
    bench.state_mut().air.brakes.electrodynamic.controller = 0.7;
    assert_eq!(bench.turn(dynamic_brake_ratio), 0.0);
}

#[test]
fn the_brake_of_induction_motors_works_over_a_speed() {
    let available = |full_speed: f64, speed: f64| {
        let mut bench = Bench::running(|fiz| {
            fiz.induction.braking.off_speed = 10.0;
            fiz.induction.braking.full_speed = full_speed;
        });
        bench.state_mut().body.speed = speed;
        dynamic_brake_available(bench.definition(), bench.state())
    };
    assert_eq!(
        (available(20.0, 9.9), available(20.0, 10.0), available(0.0, 0.0)),
        (false, true, true)
    );
}

#[test]
fn the_switched_brake_goes_to_the_neighbours_on_the_control_cable() {
    let (mut rig, ids) = train(3, |fiz| fiz.brakes.dynamic.kind = DynamicBrakeKind::Switch);
    let switch = |rig: &mut Rig, on: bool| {
        let done = rig.fleet.with_turn(ids[0], |turn| dynamic_brake_switch(turn, on));
        let brakes = ids.iter().map(|id| rig.state(*id).air.brakes.electrodynamic.on);
        (done, brakes.collect::<Vec<_>>())
    };
    // only the next one: the original goes no further
    assert_eq!(switch(&mut rig, true), (Some(Ok(true)), vec![true, true, false]));
    rig.vehicle_mut(ids[0]).state.controllers.main = 1;
    assert_eq!(
        switch(&mut rig, false),
        (Some(Ok(false)), vec![true, true, false])
    );
    let mut bench = Bench::running(|fiz| fiz.brakes.dynamic.kind = DynamicBrakeKind::Automatic);
    assert_eq!(bench.turn(|turn| dynamic_brake_switch(turn, true)), Ok(false));
}

#[test]
fn the_damaged_motors_are_cut_off_in_a_vehicle_not_driven_from() {
    let mut bench = Bench::running(|_| {});
    // nothing damaged
    assert_eq!(bench.turn(cut_off_engine), Ok(false));
    bench.state_mut().body.damage.insert(Damage::ENGINE);
    bench.state_mut().cab.active = 1;
    assert_eq!(bench.turn(cut_off_engine), Ok(false));
    bench.state_mut().cab.active = 0;
    assert_eq!(bench.turn(cut_off_engine), Ok(true));
    assert_eq!(bench.state().controllers.disconnector.powered_axles, 2);
    assert!(!bench.state().body.damage.has(Damage::ENGINE));
    // of a wagon the same bit is a load destroyed
    let mut bench = Bench::new(|_| {});
    bench.state_mut().body.damage.insert(Damage::ENGINE);
    assert_eq!(bench.turn(cut_off_engine), Ok(false));
}

#[test]
fn a_diesel_electric_goes_on_a_part_of_its_motors_from_zero_only() {
    let row = |rpm: f64, power: f64| GeneratorPosition {
        rpm,
        power,
        ..GeneratorPosition::default()
    };
    let mut bench = Bench::running(|fiz| {
        fiz.engine.kind = EngineKind::DieselElectric;
        let electric = &mut fiz.diesel_electric;
        electric.positions = vec![
            row(500.0, 0.0),
            row(500.0, 100.0),
            row(600.0, 200.0),
            row(750.0, 400.0),
        ];
        electric.emergency_axles = 2;
        electric.emergency_positions = vec![
            row(500.0, 0.0),
            row(500.0, 100.0),
            row(500.0, 100.0),
            row(600.0, 200.0),
        ];
    });
    let mut switch = |main: i32, on: bool| {
        bench.state_mut().controllers.main = main;
        let done = bench.turn(|turn| emergency_motors_switch(turn, on));
        bench.state_mut().controllers.main = 3;
        let position = bench.turn(generator_position);
        (
            done,
            bench.state().controllers.disconnector.powered_axles,
            position,
        )
    };
    assert_eq!(switch(0, false), (Ok(false), 4, 3));
    assert_eq!(switch(1, true), (Ok(false), 4, 3));
    // the third row of a part of the motors is the second one of all
    assert_eq!(switch(0, true), (Ok(true), 2, 2));
    assert_eq!(switch(1, false), (Ok(false), 2, 2));
    assert_eq!(switch(0, false), (Ok(true), 4, 3));
    let mut bench = Bench::running(|fiz| fiz.engine.kind = EngineKind::DieselElectric);
    assert_eq!(bench.turn(|turn| emergency_motors_switch(turn, true)), Ok(false));
}

#[test]
fn an_inverter_is_switched_by_its_number() {
    let mut bench = Bench::running(|fiz| {
        fiz.engine.kind = EngineKind::ElectricInductionMotor;
        fiz.induction.inverter.count = 2;
    });
    let mut switch = |index: usize, on: bool| bench.turn(|turn| switch_inverter(turn, index, on));
    assert_eq!(
        [switch(1, false), switch(1, false), switch(2, false)],
        [Ok(true), Ok(false), Ok(false)]
    );
    let motor = bench.state().traction.induction.as_ref().expect("the motors");
    let on: Vec<_> = motor
        .inverters
        .iter()
        .map(|inverter| inverter.switched_on)
        .collect();
    assert_eq!(on, [true, false]);
    let mut bench = Bench::running(|_| {});
    assert_eq!(bench.turn(|turn| switch_inverter(turn, 0, false)), Ok(false));
}
