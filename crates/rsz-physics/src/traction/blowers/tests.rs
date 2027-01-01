// SPDX-License-Identifier: MPL-2.0
//! When the blowers start and stop, and how they turn.

use rsz_vehicle_def::fiz::{Couplings, FizDef};

use super::*;
use crate::rig::Rig;
use crate::traction::tests::bench::{Bench, series_motors};

/// Blowers of 1000 revolutions a minute which start by themselves with the main circuit, unless `change` says otherwise.
fn blown(change: impl FnOnce(&mut FizDef)) -> Bench {
    Bench::running(|fiz| {
        fiz.engine.motor_blowers.speed = -1000.0;
        fiz.control.starts.motor_blowers = Start::Automatic;
        change(fiz);
    })
}

/// Goes on in steps of a tenth of a second; returns whether each blower works.
fn steps(bench: &mut Bench, count: usize) -> [bool; 2] {
    for _ in 0..count {
        bench.turn(|turn| motor_blowers_check(turn, 0.1));
    }
    End::BOTH.map(|end| bench.state().traction.blowers[end].active)
}

#[test]
fn a_blower_spins_up_steadily_and_down_ever_slower() {
    let mut bench = blown(|_| {});
    assert_eq!(steps(&mut bench, 10), [true; 2]);
    let turns = |bench: &Bench| f64::from(bench.state().traction.blowers[End::Rear].revolutions);
    // a twentieth of its revolutions a second
    assert!((turns(&bench) - 50.0).abs() < 0.01);
    // and ever slower over the last fifty
    steps(&mut bench, 300);
    assert_eq!(turns(&bench), 1000.0);
    bench.state_mut().traction.main.line_breaker.closed = false;
    assert_eq!(steps(&mut bench, 1), [false; 2]);
    assert!((turns(&bench) - 900.0).abs() < 0.01);
    steps(&mut bench, 200);
    assert_eq!(turns(&bench), 0.0);
}

#[test]
fn one_driven_by_the_engine_follows_its_revolutions() {
    let mut bench = blown(|fiz| fiz.engine.motor_blowers.speed = 2.0);
    bench.state_mut().traction.revolutions = 10.0;
    steps(&mut bench, 400);
    let turns = |bench: &Bench| bench.state().traction.blowers[End::Front].revolutions;
    assert_eq!(turns(&bench), 1200.0);
    // down twice as fast as up
    bench.state_mut().traction.revolutions = 5.0;
    steps(&mut bench, 1);
    assert!((turns(&bench) - 1190.0).abs() < 0.01);
}

#[test]
fn each_kind_of_start_has_its_own_power() {
    for (start, by_24v, by_110v, by_breaker) in [
        (Start::Battery, true, false, false),
        (Start::Converter, false, true, false),
        (Start::Manual, false, false, true),
        (Start::Automatic, false, false, true),
    ] {
        let mut bench = blown(|fiz| fiz.control.starts.motor_blowers = start);
        let mut powered = |only: usize| {
            let state = bench.state_mut();
            state.electrics.low_voltage.power_24v = only == 0;
            state.electrics.low_voltage.power_110v = only == 1;
            state.traction.main.line_breaker.closed = only == 2;
            bench.turn(|turn| motor_blower_power_available(turn, End::Front))
        };
        assert_eq!(
            [powered(0), powered(1), powered(2)],
            [by_24v, by_110v, by_breaker],
            "{start:?}"
        );
    }
}

#[test]
fn one_which_starts_by_the_speed_runs_on_for_a_while_after_a_stop() {
    let mut bench = blown(|fiz| {
        fiz.engine.motor_blowers.min_start_velocity = 10.0;
        fiz.engine.motor_blowers.sustain_time = 0.95;
    });
    let mut at = |speed: f64, current: f64, count: usize| {
        bench.state_mut().body.speed = speed;
        bench.state_mut().traction.motor_current = -current;
        steps(&mut bench, count) == [true; 2]
    };
    assert!(!at(9.9, 100.0, 1));
    // the current alone starts it as little as the speed alone
    assert!(!at(50.0, 0.4, 1));
    assert!(at(10.0, 100.0, 1));
    // once it works it needs neither
    assert!(at(5.0, 100.0, 10) && at(50.0, 0.0, 10));
    assert!(at(0.0, 0.0, 9));
    assert!(!at(0.0, 0.0, 1));
    assert!(!at(5.0, 100.0, 1) && at(20.0, 100.0, 1));
}

#[test]
fn a_blower_worked_by_hand_needs_its_switch_and_stops_by_the_other_one() {
    let mut bench = blown(|fiz| fiz.control.starts.motor_blowers = Start::Manual);
    assert_eq!(steps(&mut bench, 1), [false; 2]);
    let mut switch = |on: bool, off: bool| {
        let end = End::Front;
        let done = [
            bench.turn(|turn| motor_blowers_switch(turn, on, end, Scope::Local)),
            bench.turn(|turn| motor_blowers_switch_off(turn, off, end, Scope::Local)),
        ];
        (done.map(|done| done == Ok(true)), steps(&mut bench, 1))
    };
    assert_eq!(switch(true, false), ([true, false], [true, false]));
    // a push is enough
    assert_eq!(switch(false, false), ([true, false], [true, false]));
    assert_eq!(switch(false, true), ([false, true], [false, false]));
    // automatic ones have no switches
    let mut bench = blown(|_| {});
    for on in [false, true] {
        assert_eq!(
            bench.turn(|turn| motor_blowers_switch(turn, on, End::Rear, Scope::Local)),
            Ok(false)
        );
        assert_eq!(
            bench.turn(|turn| motor_blowers_switch_off(turn, on, End::Rear, Scope::Local)),
            Ok(false)
        );
    }
    assert!(!bench.state().traction.blowers[End::Rear].disabled);
}

#[test]
fn the_switches_go_along_the_train_to_the_blowers_with_switches() {
    let mut rig = Rig::new();
    let starts = [Start::Manual, Start::Manual, Start::Converter];
    let ids = starts.map(|start| {
        rig.add_with("one of three", |fiz| {
            series_motors(fiz);
            fiz.control.starts.motor_blowers = start;
        })
    });
    rig.join_all(Couplings::COUPLER.with(Couplings::CONTROL));
    rig.vehicle_mut(ids[0]).state.cab.active = 1;
    rig.fleet.with_turn(ids[0], |turn| {
        motor_blowers_switch(turn, true, End::Front, Scope::Consist).expect("a switch");
        motor_blowers_switch_off(turn, true, End::Rear, Scope::Consist).expect("a switch");
    });
    // those which start by themselves take no notice of the switch of another vehicle (MaSzyna-EU07/maszyna#1371)
    for (id, listens) in ids.into_iter().zip([true, true, false]) {
        let blowers = &rig.state(id).traction.blowers;
        assert_eq!(
            [blowers[End::Front].enabled, blowers[End::Rear].enabled],
            [listens, false]
        );
        assert_eq!(
            [blowers[End::Front].disabled, blowers[End::Rear].disabled],
            [false, listens]
        );
    }
}
