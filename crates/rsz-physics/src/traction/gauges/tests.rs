// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_cab.cpp, tests/unit/test_queries.cpp
//! The gauges and the lamps, of the vehicle itself and of those it controls.

use rsz_vehicle_def::fiz::{DynamicBrakeKind, FizDef};

use super::*;
use crate::rig::Rig;
use crate::traction::tests::bench::{Bench, series_motors};

const CONTROLLED: Couplings = Couplings::COUPLER.with(Couplings::CONTROL);

/// Vehicles joined one behind another, each with a power \[kW\].
fn train(powers: &[f64], couplings: Couplings) -> (Rig, Vec<VehicleId>) {
    let mut rig = Rig::new();
    let mut ids = Vec::new();
    for power in powers {
        ids.push(rig.add_with("car", |fiz| {
            series_motors(fiz);
            fiz.body.power = *power;
        }));
    }
    assert_eq!(rig.join_all(couplings), powers.len() - 1);
    (rig, ids)
}

fn ask<R>(rig: &mut Rig, id: VehicleId, question: impl FnOnce(&Turn<'_, '_>) -> R) -> R {
    rig.fleet
        .with_turn(id, |turn| question(turn))
        .expect("the vehicle")
}

#[test]
fn the_tachometers_show_up_to_three_engines_in_multiple() {
    let (mut rig, ids) = train(&[400.0; 3], CONTROLLED);
    for (id, revolutions) in ids.iter().zip([-10.0, 20.0, 30.0]) {
        rig.vehicle_mut(*id).state.traction.revolutions = revolutions;
    }
    let mut shown = |vehicle: usize, tachometer: i32| {
        ask(&mut rig, ids[vehicle], |turn| {
            show_engine_rotation(turn, tachometer)
        })
    };
    assert_eq!(
        [1, 2, 3, 4].map(|tachometer| shown(0, tachometer)),
        [10.0, 20.0, 30.0, 0.0]
    );
    // the others look the same way along their couplers, front first
    assert_eq!(shown(1, 2), 10.0);
    assert_eq!((shown(2, 2), shown(2, 3)), (20.0, 10.0));
    // from the middle one there is nobody behind either neighbour
    assert_eq!(shown(1, 3), 0.0);
    // no control cable, no reading
    let (mut rig, ids) = train(&[400.0; 2], Couplings::COUPLER.with(Couplings::BRAKE_HOSE));
    rig.vehicle_mut(ids[1]).state.traction.revolutions = 20.0;
    assert_eq!(ask(&mut rig, ids[0], |turn| show_engine_rotation(turn, 2)), 0.0);
}

#[test]
fn the_lamps_of_a_car_without_motors_are_those_of_the_one_it_controls() {
    let (mut rig, ids) = train(&[0.0, 600.0], CONTROLLED);
    let lamps = |rig: &mut Rig| {
        let each = ids.iter().map(|id| {
            ask(rig, *id, |turn| {
                (fuse_flag_check(turn), resistors_flag_check(turn))
            })
        });
        each.collect::<Vec<_>>()
    };
    assert_eq!(lamps(&mut rig), [(false, false); 2]);
    rig.vehicle_mut(ids[1]).state.traction.fuse_blown = true;
    assert_eq!(lamps(&mut rig), [(true, false); 2]);
    rig.vehicle_mut(ids[1]).state.traction.resistors_on = true;
    assert_eq!(lamps(&mut rig), [(true, true); 2]);
}

#[test]
fn a_car_with_motors_at_both_ends_shows_those_at_its_rear() {
    let (mut rig, ids) = train(&[600.0, 0.0, 600.0], CONTROLLED);
    for (id, current) in [(ids[0], 100.0), (ids[2], 300.0)] {
        rig.vehicle_mut(id).state.traction.total_current = current;
    }
    assert_eq!(ask(&mut rig, ids[1], |turn| show_current(turn, 0)), 300.0);
}

#[test]
fn the_ammeters_of_a_car_without_power_show_whole_amperes_of_the_other_one() {
    for (power, shown) in [(600.0, 321.0), (0.0, 0.0)] {
        let (mut rig, ids) = train(&[0.0, power], CONTROLLED);
        rig.vehicle_mut(ids[1]).state.traction.total_current = 321.7;
        assert_eq!(ask(&mut rig, ids[0], |turn| show_current(turn, 0)), shown);
    }
}

/// What the first four ammeters show, 0 the whole current.
fn ammeters(bench: &mut Bench) -> [f64; 4] {
    bench.turn(|turn| [0, 1, 2, 3].map(|ammeter| show_current(turn, ammeter)))
}

fn with(change: impl FnOnce(&mut FizDef)) -> Bench {
    let mut bench = Bench::running(change);
    let state = bench.state_mut();
    state.controllers.main_actual = 3;
    state.traction.motor_current = -150.9;
    state.traction.total_current = -301.8;
    bench
}

#[test]
fn the_ammeters_show_the_branches_there_are() {
    let mut bench = with(|_| {});
    assert_eq!(ammeters(&mut bench), [301.0, 150.0, 150.0, 0.0]);
    bench.state_mut().controllers.main_actual = 1;
    assert_eq!(ammeters(&mut bench), [301.0, 150.0, 0.0, 0.0]);
    // the electrodynamic brake has its own number of them
    let mut bench = with(|fiz| {
        fiz.brakes.dynamic.kind = DynamicBrakeKind::Automatic;
        fiz.brakes.dynamic.ammeters = 1;
    });
    bench.state_mut().air.brakes.electrodynamic.on = true;
    assert_eq!(ammeters(&mut bench), [301.0, 150.0, 0.0, 0.0]);
    // an ET22 between two connections of its motors has the last but one out
    let mut bench = with(|fiz| fiz.body.kind = TrainKind::Et22);
    bench.state_mut().controllers.waits_on_first = true;
    assert_eq!(ammeters(&mut bench), [301.0, 0.0, 150.0, 0.0]);
}

#[test]
fn a_diesel_electric_shows_its_generator_on_every_ammeter() {
    let mut bench = with(|fiz| fiz.engine.kind = EngineKind::DieselElectric);
    assert_eq!(ammeters(&mut bench), [150.9; 4]);
}

#[test]
fn an_induction_drive_shows_its_force_on_the_first_two() {
    let mut bench = with(|fiz| {
        fiz.engine.kind = EngineKind::ElectricInductionMotor;
        fiz.series.winding_resistance = 0.5;
    });
    let traction = &mut bench.state_mut().traction;
    traction.motor_moment = 800.0;
    traction.resistor_share = 2.0;
    traction.induction.as_mut().expect("the motors").force_share = 0.25;
    assert_eq!(ammeters(&mut bench), [301.0, 200.0, 0.125, 0.0]);
}
