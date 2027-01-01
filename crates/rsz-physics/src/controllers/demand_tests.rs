// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_uc_steps.cpp, tests/unit/test_6dg_power_steps.cpp, tests/unit/test_elf_controller.cpp, tests/unit/test_speed_control.cpp
//! The controllers with one lever and the speed control, on vehicles made up after the ones of the original's tests.

use rsz_vehicle_def::fiz::{Couplings, EimController};

use super::originals::{Bench, Original, assert_near};
use super::*;
use crate::commands::CommandError;
use crate::rig::Rig;
use crate::types::Side;

const STEP: f64 = 0.01;

/// The positions of a universal controller after that of the 214M: 0 to 2 the brake, 3 lowers the power to 0, 4 holds it, 5
/// raises it to 1, at 0.15 a second.
const LIST: [&str; 6] = [
    "0 0 -1 0 -1 0 0.3 0 0 0",
    "1 0 -1 0 0 0 0 1 1 0",
    "2 0 -1 0 0 0.3 0 2 3 0",
    "3 0 0 1 0 0 0.15 4 4 2",
    "4 0 0 1 0 0 0 4 5 2",
    "5 0 0 1 1 0.15 0 4 5 2",
];
const LOWER: i32 = 3;
const HOLD: i32 = 4;
const RAISE: i32 = 5;

/// Ready to drive: a direction, the line breaker closed, no brake.
fn going(definition: &Original) -> Bench {
    let mut bench = Bench::new(definition, 1);
    let state = bench.state();
    state.cab.active = 1;
    state.controllers.direction = 1;
    state.controllers.direction_absolute = 1;
    state.traction.main.line_breaker.closed = true;
    state.air.brake_pipe.pressure = 5.0;
    bench
}

fn listed(step: f64) -> Bench {
    let definition = Original::wagon()
        .keys("Cntrl", "EIMCtrlType=3 MCPN=5 IniCDelay=1")
        .rows("UCList", &LIST.map(str::to_owned))
        .set("UCList", "CtrlValStep", &step.to_string());
    going(&definition)
}

fn demand(bench: &mut Bench) -> f64 {
    bench.state().controllers.integrated.demand
}

/// The controller on a position for a number of steps, the demand passed on after each.
fn on(bench: &mut Bench, position: i32, steps: usize, mut look: impl FnMut(f64)) {
    bench.state().controllers.main = position;
    for _ in 0..steps {
        bench.turn(|turn| check_eimic(turn, STEP));
        look(demand(bench));
    }
}

#[test]
fn the_universal_controller_moves_its_demand_in_whole_steps() {
    let whole = |value: f64| assert!((value / 0.05 - (value / 0.05).round()).abs() < 1e-6, "{value}");
    let mut bench = listed(0.05);
    assert_eq!(bench.definition().fiz.control.universal.step, 0.05);
    assert_eq!(positions::no_power(bench.definition()), 2);
    on(&mut bench, HOLD, 200, |value| assert_eq!(value, 0.0));

    // a tap on the raising position: one step at once, kept by the holding one
    on(&mut bench, RAISE, 1, |value| assert_near(value, 0.05, 1e-9));
    on(&mut bench, HOLD, 200, |value| assert_near(value, 0.05, 1e-9));

    // held there: the first step at once, 1 s of the initial delay, then 2.1 s of 0.15 a second, 6 steps
    on(&mut bench, RAISE, 310, whole);
    assert_near(demand(&mut bench), 0.40, 1e-9);
    on(&mut bench, HOLD, 200, |value| assert_near(value, 0.40, 1e-9));

    // up to the full power, and not past it
    on(&mut bench, RAISE, 1000, whole);
    assert_near(demand(&mut bench), 1.0, 1e-9);

    // down the same way
    on(&mut bench, LOWER, 1, |value| assert_near(value, 0.95, 1e-9));
    on(&mut bench, HOLD, 100, |value| assert_near(value, 0.95, 1e-9));
    on(&mut bench, LOWER, 800, whole);
    assert_near(demand(&mut bench), 0.0, 1e-9);
}

#[test]
fn twenty_taps_of_the_universal_controller_reach_the_top_and_the_bottom() {
    let mut bench = listed(0.05);
    for (position, sign, end) in [(RAISE, 1.0, 1.0), (LOWER, -1.0, 0.0)] {
        let mut changed = 0;
        for _ in 0..23 {
            let before = demand(&mut bench);
            on(&mut bench, position, 1, |_| {});
            on(&mut bench, HOLD, 100, |_| {});
            let after = demand(&mut bench);
            assert_near(after, (before + sign * 0.05).clamp(0.0, 1.0), 1e-9);
            changed += i32::from((after - before).abs() > 1e-9);
        }
        assert_eq!(changed, 20);
        assert_near(demand(&mut bench), end, 1e-9);
    }
}

#[test]
fn without_a_step_the_universal_controller_moves_its_demand_smoothly() {
    let mut bench = listed(0.0);
    on(&mut bench, HOLD, 200, |_| {});
    on(&mut bench, RAISE, 1, |value| assert_near(value, 0.01, 1e-9));
    on(&mut bench, RAISE, 199, |_| {});
    assert_near(demand(&mut bench), 0.01 + 0.15, 0.05);
}

/// A car with the controller of the Elf: 0 and 1 brake, 2 lowers the power to 0, 3 is neutral and lets the brake go, 4 drives.
fn elf(emergency: bool) -> Original {
    let car = Original::wagon()
        .keys(
            "Cntrl",
            "EIMCtrlType=2 MCPN=4 DirChangeMaxPos=3 IniCDelay=1 SCDelay=0.25",
        )
        .set("BuffCoupl", "AllowedFlag", "255");
    if emergency {
        car.set("Cntrl", "EIMCtrlMainEmergency", "Yes")
    } else {
        car
    }
}

#[test]
fn without_the_emergency_position_the_controller_of_the_elf_stays_as_it_was() {
    let mut bench = going(&elf(false));
    let definition = bench.definition();
    assert_eq!(definition.fiz.control.eim_controller, EimController::Elf);
    assert_eq!(positions::emergency_positions(definition), 0);
    assert_eq!(definition.fiz.control.main_positions, 4);
    assert_eq!(positions::no_power(definition), 3);
    assert_eq!(bench.state().controllers.main, 3);
    // the lowest position brakes fully
    on(&mut bench, 0, 1000, |_| {});
    assert_near(demand(&mut bench), -1.0, 1e-9);
}

#[test]
fn the_emergency_position_shifts_the_others_up() {
    let mut bench = going(&elf(true));
    // with the MCPN and the DirChangeMaxPos of the files without it
    let control = &bench.definition().fiz.control;
    assert_eq!(
        (control.main_positions, control.max_direction_change_position),
        (5, 4)
    );
    assert_eq!(positions::no_power(bench.definition()), 4);
    assert_eq!(bench.state().controllers.main, 4);
    on(&mut bench, 4, 500, |value| assert_eq!(value, 0.0));

    // a hundredth at once on coming onto a position, the rest after the initial delay at 0.25 a second
    on(&mut bench, 5, 1, |value| assert_near(value, 0.01, 1e-9));
    on(&mut bench, 5, 100, |value| assert_near(value, 0.01, 0.003));
    on(&mut bench, 5, 200, |_| {});
    assert_near(demand(&mut bench), 0.51, 0.01);
    on(&mut bench, 5, 300, |_| {});
    assert_eq!(demand(&mut bench), 1.0);

    // from the drive to the braking position, and to the full one, which brakes in full at once (eu07/maszyna#1540)
    on(&mut bench, 2, 1, |value| assert_eq!(value, 0.0));
    on(&mut bench, 2, 100, |value| assert_eq!(value, 0.0));
    on(&mut bench, 2, 101, |_| {});
    assert_near(demand(&mut bench), -0.25, 0.01);
    on(&mut bench, 1, 1000, |value| assert_eq!(value, -1.0));
    on(&mut bench, 3, 200, |value| assert_eq!(value, -1.0));
    on(&mut bench, 4, 200, |_| {});
    assert_near(demand(&mut bench), -0.74, 0.01);

    // the emergency brake is full at once
    bench.state().controllers.integrated.demand = 0.5;
    on(&mut bench, 0, 1, |value| assert_eq!(value, -1.0));
}

#[test]
fn units_with_and_without_the_emergency_position_drive_each_other() {
    for (lead_has, other_has) in [(true, false), (false, true), (true, true)] {
        let mut rig = Rig::new();
        let lead = elf(lead_has).add_to(&mut rig, "lead", 1);
        let other = elf(other_has).add_to(&mut rig, "other", 0);
        assert!(rig.join_last(Couplings::COUPLER.with(Couplings::CONTROL)));
        rig.vehicle_mut(lead).state.cab.active = 1;
        rig.vehicle_mut(lead).state.controllers.direction = 1;
        // a position of the lead and the one of the other, both counted from their neutral ones
        let neutral = |has: bool| if has { 4 } else { 3 };
        let mut goes = |up: bool, wanted: i32| {
            let moved = rig.fleet.with_turn(lead, |turn| {
                if up {
                    inc_main_ctrl(turn, 1)
                } else {
                    dec_main_ctrl(turn, 1)
                }
            });
            assert_eq!(moved, Some(Ok(true)));
            assert_eq!(
                rig.state(other).controllers.main,
                wanted,
                "{lead_has} {other_has}"
            );
        };
        goes(true, neutral(other_has) + 1);
        for below in 0..=3 {
            goes(false, neutral(other_has) - below);
        }
        if lead_has {
            // the emergency brake empties the pipe, and is the full brake for the other one
            goes(false, neutral(other_has) - 3);
        }
    }
}

#[test]
fn the_demand_is_held_back_without_power_and_with_the_doors_open() {
    let mut bench = listed(0.0);
    on(&mut bench, RAISE, 1000, |_| {});
    assert_eq!(demand(&mut bench), 1.0);
    bench.state().doors.sides[Side::Left].open_permit = true;
    on(&mut bench, RAISE, 1, |value| assert_eq!(value, 0.0));
    bench.state().doors.sides[Side::Left].open_permit = false;
    on(&mut bench, RAISE, 1000, |_| {});
    bench.state().controllers.direction_absolute = 0;
    on(&mut bench, RAISE, 1, |value| assert_eq!(value, 0.0));
}

/// A diesel-electric shunts its field with the second controller, so its speed control has a switch of its own; that of a
/// railbus is the second controller.
fn with_speed_control(engine: &str, second: &str) -> Original {
    Original::wagon()
        .keys("Engine", &format!("EngineType={engine}"))
        .keys("Cntrl", "MCPN=5 IniCDelay=1 EIMCtrlType=3")
        .set("Cntrl", "SCPN", second)
        .rows("UCList", &LIST.map(str::to_owned))
        .keys(
            "SpeedControl",
            "SpeedCtrl=Yes VelStep=5 MaxVel=70 MinVel=20 PwrStep=0.1 MinPwr=0.2 OverrideManual=No kPpos=0.1 kPneg=0.1 \
             kIpos=0.01 kIneg=0.01 PowerUpSpeed=0.2 PowerDownSpeed=0.4 SpeedButtons=30|40|50",
        )
}

#[test]
fn who_has_a_switch_of_the_speed_control_of_its_own() {
    for (engine, second, separate) in [
        ("DieselElectric", "1", true),
        ("DieselEngine", "1", false),
        ("DieselEngine", "0", true),
        ("ElectricInductionMotor", "4", false),
        ("ElectricSeriesMotor", "0", true),
    ] {
        let mut bench = Bench::new(&with_speed_control(engine, second), 1);
        assert_eq!(
            speed_control::is_separate(bench.definition()),
            separate,
            "{engine} {second}"
        );
        let state = bench.state().clone();
        assert!(!speed_control::is_engaged(bench.definition(), &state));
        // without a speed control there is nothing to switch
        let none = with_speed_control(engine, second).set("SpeedControl", "SpeedCtrl", "No");
        let separate = speed_control::is_separate(Bench::new(&none, 1).definition());
        assert!(!separate, "{engine} {second}");
    }
}

#[test]
fn the_buttons_of_the_speed_control_work_while_it_is_on() {
    let mut bench = going(&with_speed_control("DieselElectric", "1"));
    bench.state().body.speed = 53.4;
    let speed = |bench: &mut Bench| bench.state().controllers.speed_control.speed;
    let button = |bench: &mut Bench, number| bench.turn(|turn| speed_ctrl_button(turn, number));
    assert_eq!(button(&mut bench, 2), Ok(false));
    assert_eq!(speed(&mut bench), 0.0);

    assert_eq!(bench.turn(|turn| speed_ctrl_switch(turn, true)), Ok(true));
    assert_eq!(bench.turn(|turn| speed_ctrl_switch(turn, true)), Ok(false));
    assert!(bench.state().controllers.speed_control.active);
    assert_eq!(speed(&mut bench), 53.0);
    // up to the next step, twice, and no more than the highest
    for wanted in [55.0, 60.0, 65.0, 70.0, 70.0] {
        let changes = speed(&mut bench) != wanted;
        assert_eq!(bench.turn(speed_ctrl_inc), Ok(changes));
        assert_eq!(speed(&mut bench), wanted);
    }
    assert_eq!(button(&mut bench, 0), Ok(true));
    assert_eq!(speed(&mut bench), 30.0);
    assert!(matches!(button(&mut bench, 10), Err(CommandError::OutOfRange(_))));
    for wanted in [25.0, 20.0, 20.0] {
        let changes = speed(&mut bench) != wanted;
        assert_eq!(bench.turn(speed_ctrl_dec), Ok(changes));
        assert_eq!(speed(&mut bench), wanted);
    }
    let power = |bench: &mut Bench| bench.state().controllers.speed_control.desired_power;
    assert_eq!(bench.turn(speed_ctrl_power_inc), Ok(false));
    assert_eq!(bench.turn(speed_ctrl_power_dec), Ok(true));
    assert_near(power(&mut bench), 0.9, 1e-9);
    while bench.turn(speed_ctrl_power_dec) == Ok(true) {}
    assert_eq!(power(&mut bench), 0.2);

    assert_eq!(bench.turn(|turn| speed_ctrl_switch(turn, false)), Ok(true));
    assert_eq!(bench.turn(|turn| speed_ctrl_switch(turn, false)), Ok(false));
    assert_eq!(speed(&mut bench), 0.0);
    assert_eq!(bench.turn(speed_ctrl_inc), Ok(false));
    assert_eq!(bench.turn(speed_ctrl_power_inc), Ok(false));
}

#[test]
fn the_second_controller_of_a_railbus_is_the_switch_of_its_speed_control() {
    let mut bench = going(&with_speed_control("DieselEngine", "1"));
    bench.state().body.speed = 41.6;
    assert_eq!(bench.turn(|turn| speed_ctrl_switch(turn, true)), Ok(true));
    let controllers = &bench.state().controllers;
    assert_eq!((controllers.second, controllers.speed_control.speed), (1, 42.0));
    assert!(controllers.speed_control.active);
    let state = bench.state().clone();
    assert!(speed_control::is_engaged(bench.definition(), &state));
    assert_eq!(bench.turn(|turn| speed_ctrl_switch(turn, false)), Ok(true));
    let controllers = &bench.state().controllers;
    assert_eq!((controllers.second, controllers.speed_control.speed), (0, 0.0));
    assert!(!controllers.speed_control.active);
}

#[test]
fn the_speed_control_lets_the_power_up_and_down_at_its_pace() {
    let mut bench = going(&with_speed_control("DieselElectric", "1"));
    let check = |bench: &mut Bench, steps| {
        bench.turns(steps, |turn| check_speed_ctrl(turn, STEP));
        bench.state().controllers.speed_control.limit
    };
    // off it lets everything through
    assert_eq!(check(&mut bench, 1), 1.0);
    let speed = &mut bench.state().controllers.speed_control;
    (speed.active, speed.speed, speed.limit) = (true, 60.0, 0.0);
    bench.state().controllers.main = RAISE;
    // far below the speed: up to the full power at 0.2 a second
    bench.state().body.speed = 40.0;
    assert_near(check(&mut bench, 100), 0.2, 1e-6);
    assert_near(check(&mut bench, 500), 1.0, 1e-6);
    // 3.5 km/h below what it holds, which is half a km/h less than chosen
    bench.state().body.speed = 56.0;
    assert_near(check(&mut bench, 200), 0.35 + 0.35 * 0.01 * 2.0, 1e-3);
    // over it, it brakes, and calls for the air brake once the drive does all it can
    bench.state().body.speed = 75.0;
    let state = &mut bench.state().controllers.speed_control;
    state.limit = 0.0;
    assert_near(check(&mut bench, 100), -0.4, 1e-6);
    assert!(!bench.state().controllers.speed_control.intervention_braking);
    assert_near(check(&mut bench, 200), -1.0, 1e-6);
    assert!(bench.state().controllers.speed_control.intervention_braking);
    // with the controller lowered it waits, and with the brakes on, which it may not work itself
    bench.state().controllers.main = 2;
    assert_eq!(check(&mut bench, 1), 0.0);
    assert!(bench.state().controllers.speed_control.standby);
    bench.state().controllers.main = RAISE;
    assert!(check(&mut bench, 1) < 0.0);
    bench.state().air.brake_pipe.pressure = 4.0;
    assert_eq!(check(&mut bench, 1), 0.0);
}
