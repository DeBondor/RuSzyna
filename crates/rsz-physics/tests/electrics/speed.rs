// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_speed_control.cpp, tests/unit/test_6dg_power_steps.cpp
//! The speed control and the second controller of the vehicles of the installation which have one of them or both, and the
//! universal controller of the 6Dg.

use rsz_physics::VehicleCommand as C;
use rsz_physics::VehicleDefinition;
use rsz_physics::controllers::speed_control;
use rsz_physics::controllers::state::SpeedControlState;

use crate::common::{
    attend, circuit, full_power, get_going, move_to, speed, start_up, state, train_of, wait_for,
};
use crate::driven::Driven;
use crate::train::{assert_near, changed, real};

/// The positions of the controller of the 6Dg: no power, the demand down to 0, held, up to 1.
const NO_POWER: i32 = 3;
const LOWER: i32 = 4;
const HOLD: i32 = 5;
const RAISE: i32 = 6;

fn alone(path: &str) -> Option<Driven> {
    Some(train_of(vec![real(path)?]))
}

fn cruise(driven: &Driven) -> &SpeedControlState {
    &state(driven).controllers.speed_control
}

fn second(driven: &Driven) -> i32 {
    state(driven).controllers.second
}

fn demand(driven: &Driven) -> f64 {
    state(driven).controllers.integrated.demand
}

fn effective(driven: &Driven) -> f64 {
    state(driven).controllers.integrated.effective
}

fn is_engaged(driven: &Driven) -> bool {
    let vehicle = driven.train.vehicle(0);
    speed_control::is_engaged(vehicle.definition(), &vehicle.state)
}

fn shunt_up(driven: &mut Driven) -> bool {
    driven.cab(C::IncScndCtrl { speed: 1 })
}

fn shunt_off(driven: &mut Driven) -> bool {
    driven.cab(C::DecScndCtrl { speed: 2 })
}

fn switch(driven: &mut Driven, on: bool) -> bool {
    driven.cab(C::SpeedCtrlSwitch { on })
}

/// Started up, its brakes off and its controller on the holding position, the line contactors closed.
fn get_6dg_going(loco: &mut Driven) {
    start_up(loco);
    get_going(loco);
    move_to(loco, NO_POWER);
    wait_for(loco, 180, |loco| loco.cylinder(0) <= 0.1);
    assert!(loco.cylinder(0) <= 0.1);
    move_to(loco, LOWER);
    loco.drive(1);
    move_to(loco, HOLD);
    loco.drive(5);
    assert!(circuit(loco).contactors.closed && circuit(loco).line_breaker.closed);
    assert_eq!(demand(loco), 0.0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn without_a_speed_control_the_driver_shunts_the_field() {
    for path in ["4e_v1/4e", "sm42_v1/6d1"] {
        let Some(mut loco) = alone(path) else { return };
        assert!(
            !loco
                .train
                .vehicle(0)
                .definition()
                .fiz
                .control
                .speed_control
                .present
        );
        assert!(!state(&loco).controllers.auto_relay);
        start_up(&mut loco);
        get_going(&mut loco);
        full_power(&mut loco, 60);
        let before = speed(&loco);
        assert!(shunt_up(&mut loco));
        assert_eq!(second(&loco), 1);
        loco.drive(10);
        println!("{path}: {before:.1} km/h, 10 s shunted {:.1} km/h", speed(&loco));
        assert!(speed(&loco) > before, "{path}");
        assert_eq!(second(&loco), 1);
        assert!(!cruise(&loco).active);
        assert_eq!(cruise(&loco).speed, 0.0);
        assert!(shunt_off(&mut loco));
        assert_eq!(second(&loco), 0);
        loco.drive(5);
        assert!(!cruise(&loco).active);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_relays_of_the_su45_shunt_it() {
    let Some(mut su45) = alone("su45_v2/301d") else {
        return;
    };
    assert!(state(&su45).controllers.auto_relay);
    start_up(&mut su45);
    get_going(&mut su45);
    full_power(&mut su45, 5);
    let mut most = 0;
    for _ in 0..18 {
        su45.drive(10);
        most = most.max(second(&su45));
    }
    assert_eq!(
        most,
        su45.train.vehicle(0).definition().fiz.control.second_positions
    );
    // the driver can't move it
    assert!(!shunt_off(&mut su45));
    assert!(!cruise(&su45).active);
    while su45.cab(C::DecMainCtrl { speed: 1 }) {
        su45.drive(1);
    }
    su45.drive(5);
    assert_eq!(second(&su45), 0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_second_controller_of_the_impuls_switches_its_speed_control() {
    let cars = ["a", "b", "c", "d"].map(|car| real(&format!("impuls_v1/31we-{car}_pr")));
    let Some(cars) = cars.into_iter().collect::<Option<Vec<_>>>() else {
        return;
    };
    let mut unit = train_of(cars);
    assert_eq!(unit.train.vehicle(0).definition().fiz.control.second_positions, 1);
    start_up(&mut unit);
    get_going(&mut unit);
    full_power(&mut unit, 40);
    assert!(shunt_up(&mut unit));
    assert_eq!(second(&unit), 1);
    assert!(cruise(&unit).active);
    let held = cruise(&unit).speed;
    assert_near(held, speed(&unit), 1e-5);
    unit.drive(60);
    println!(
        "Impuls: held at {held:.2} km/h, after 60 s {:.2} km/h",
        speed(&unit)
    );
    assert_near(speed(&unit), held, 0.05);
    assert!(shunt_off(&mut unit));
    assert_eq!(second(&unit), 0);
    assert!(!cruise(&unit).active);
    assert_eq!(cruise(&unit).speed, 0.0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_eu47_raises_its_speed_by_tens_while_the_controller_is_held() {
    let Some(mut loco) = alone("e186_v2/eu47") else {
        return;
    };
    let control = &loco.train.vehicle(0).definition().fiz.control;
    assert!(control.speed_control.present && control.speed_control.by_time);
    assert_eq!(control.second_positions, 4);
    start_up(&mut loco);
    get_going(&mut loco);
    while second(&loco) < 3 && shunt_up(&mut loco) {}
    assert_eq!(second(&loco), 3);
    loco.drive(10);
    let new = cruise(&loco).new_speed;
    assert!(new > 0.0);
    // let go, it is set
    assert!(loco.cab(C::DecScndCtrl { speed: 1 }));
    loco.drive(1);
    assert_near(cruise(&loco).speed, cruise(&loco).new_speed, 1e-5);
    assert!(cruise(&loco).active);
    full_power(&mut loco, 60);
    println!("EU47: set {new} km/h, runs {:.2} km/h", speed(&loco));
    assert_near(speed(&loco), cruise(&loco).speed, 0.1);
    assert!(shunt_off(&mut loco));
    loco.drive(1);
    assert!(!cruise(&loco).active);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn beside_the_speed_control_the_relays_shunt_the_6dg() {
    let Some(mut loco) = alone("6dg_v1/6dg") else {
        return;
    };
    assert!(state(&loco).controllers.auto_relay);
    get_6dg_going(&mut loco);
    move_to(&mut loco, RAISE);
    // the shunt goes in by itself at some 40 km/h, by the current of the motors
    loco.drive(10);
    assert!(speed(&loco) < 35.0);
    assert_eq!(second(&loco), 0);
    loco.drive(110);
    assert!(speed(&loco) > 100.0);
    assert_eq!(second(&loco), 1);
    assert!(!cruise(&loco).active);
    assert_near(effective(&loco), demand(&loco), 1e-5);
    assert!(!shunt_up(&mut loco) && !shunt_off(&mut loco));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn beside_the_speed_control_the_relays_leave_the_field_of_the_st45_alone() {
    let Some(mut loco) = alone("st45_v2/301dd") else {
        return;
    };
    start_up(&mut loco);
    get_going(&mut loco);
    full_power(&mut loco, 5);
    // its relays shunt from position 11 on, which its controller of 4 positions never gets to
    for _ in 0..9 {
        loco.drive(10);
        assert_eq!(second(&loco), 0);
    }
    println!("ST45: {:.1} km/h", speed(&loco));
    assert!(speed(&loco) > 130.0);
    assert!(!cruise(&loco).active);
    assert_near(effective(&loco), demand(&loco), 1e-5);
    // switched off, its buttons do nothing
    loco.cab(C::SpeedCtrlButton { button: 4 });
    loco.cab(C::SpeedCtrlInc);
    assert_eq!(cruise(&loco).speed, 0.0);
    assert!(!shunt_up(&mut loco));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn whose_speed_control_has_a_switch_of_its_own() {
    let own = |definition: &VehicleDefinition| speed_control::is_separate(definition);
    let kinds = [
        // the second controller shunts the field
        ("6dg_v1/6dg", true),
        ("st45_v2/301dd", true),
        ("br285_v1/br285", true),
        // it switches the speed control, sets its speed, or works an automatic gearbox
        ("21xm_v1/214ma", false),
        ("21xm_v1/218ma_a_kd", false),
        ("sa134_v1/218mc_a", false),
        ("impuls_v1/31we-a_pr", false),
        ("elf_v1/21we-a", false),
        ("e186_v2/eu47", false),
        ("e6act_v2/e6acta", false),
        ("en57akl_v1/akl_ra", false),
        // there is none
        ("4e_v1/4e", false),
        ("sm42_v1/6d1", false),
        ("su45_v2/301d", false),
        ("ep09_v2/104e", false),
    ];
    for (path, separate) in kinds {
        let Some(vehicle) = alone(path) else { return };
        assert_eq!(own(vehicle.train.vehicle(0).definition()), separate, "{path}");
        assert!(!is_engaged(&vehicle), "{path}");
    }
    // and so it is where there is no second controller
    let mut fiz = real("4e_v1/4e").unwrap().fiz.clone();
    fiz.control.second_positions = 0;
    fiz.control.speed_control.present = true;
    assert!(own(&VehicleDefinition::new("4e", fiz).unwrap()));
}

/// Goes on for so many seconds. Returns how many of them with the field shunted.
fn shunted(driven: &mut Driven, seconds: u32) -> u32 {
    let mut shunted = 0;
    for _ in 0..seconds {
        driven.drive(1);
        shunted += u32::from(second(driven) > 0);
    }
    shunted
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_6dg_holds_its_speed_while_the_relays_go_on_shunting() {
    let Some(mut loco) = alone("6dg_v1/6dg") else {
        return;
    };
    get_6dg_going(&mut loco);
    move_to(&mut loco, RAISE);
    loco.drive(30);
    assert!(speed(&loco) > 50.0);
    assert_eq!(second(&loco), 1);
    // a shunted field is no speed control: the buttons do nothing yet, and the second controller can't switch it on
    assert!(!is_engaged(&loco));
    loco.cab(C::SpeedCtrlButton { button: 2 });
    assert_eq!(cruise(&loco).speed, 0.0);
    assert!(!shunt_up(&mut loco));
    assert!(!cruise(&loco).active);

    assert!(switch(&mut loco, true));
    assert!(!switch(&mut loco, true));
    assert!(cruise(&loco).active && is_engaged(&loco));
    let held = cruise(&loco).speed;
    assert_near(held, speed(&loco).round(), 0.02);
    assert_eq!(second(&loco), 1);
    let mut with_shunt = shunted(&mut loco, 60);
    println!("6Dg: held at {held} km/h, runs {:.2} km/h", speed(&loco));
    assert_near(speed(&loco), held, 0.03);
    assert!(!cruise(&loco).standby);
    assert!(effective(&loco) < demand(&loco));

    loco.cab(C::SpeedCtrlInc);
    loco.cab(C::SpeedCtrlInc);
    let higher = cruise(&loco).speed;
    assert_near(higher, held + 10.0, 0.1);
    with_shunt += shunted(&mut loco, 60);
    println!(
        "6Dg: two steps up {higher} km/h, runs {:.2} km/h, {with_shunt} s of 120 shunted",
        speed(&loco)
    );
    assert_near(speed(&loco), higher, 0.03);
    assert!(circuit(&loco).contactors.closed);
    assert!(with_shunt > 0 && with_shunt < 120);
    assert!(!shunt_up(&mut loco));

    loco.cab(C::SpeedCtrlButton { button: 0 });
    assert_near(cruise(&loco).speed, 30.0, 1e-9);
    loco.drive(60);
    // it brakes with the air, which opens the contactors by the pressure switch; they close only from the first position
    println!("6Dg: button of 30 km/h, runs {:.2} km/h", speed(&loco));
    assert!(speed(&loco) < 35.0);
    assert!(!circuit(&loco).contactors.closed);
    move_to(&mut loco, LOWER);
    loco.drive(2);
    move_to(&mut loco, RAISE);
    loco.drive(60);
    println!("6Dg: and then {:.2} km/h", speed(&loco));
    assert!(circuit(&loco).contactors.closed);
    assert_near(speed(&loco), 30.0, 0.05);
    assert_eq!(second(&loco), 0);

    assert!(switch(&mut loco, false));
    assert!(!switch(&mut loco, false));
    assert!(!cruise(&loco).active);
    assert_eq!(cruise(&loco).speed, 0.0);
    loco.drive(5);
    assert_near(effective(&loco), demand(&loco), 1e-5);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_st45_holds_its_speed_with_its_buttons_and_the_limit_of_its_power() {
    let Some(mut loco) = alone("st45_v2/301dd") else {
        return;
    };
    start_up(&mut loco);
    get_going(&mut loco);
    full_power(&mut loco, 0);
    assert!(speed(&loco) < 50.0);
    assert!(switch(&mut loco, true));
    assert!(cruise(&loco).active);
    loco.cab(C::SpeedCtrlButton { button: 4 });
    assert_near(cruise(&loco).speed, 60.0, 1e-9);
    loco.drive(90);
    println!("ST45: button of 60 km/h, runs {:.2} km/h", speed(&loco));
    assert_near(speed(&loco), 60.0, 0.03);
    assert!(circuit(&loco).contactors.closed);
    loco.cab(C::SpeedCtrlInc);
    assert_near(cruise(&loco).speed, 65.0, 1e-9);
    assert!(loco.cab(C::SpeedCtrlPowerDec));
    assert_near(cruise(&loco).desired_power, 0.9, 1e-9);
    loco.drive(60);
    println!("ST45: a step up, runs {:.2} km/h", speed(&loco));
    assert_near(speed(&loco), 65.0, 0.03);
    assert!(effective(&loco) <= 0.9 + 1e-9);
    assert!(switch(&mut loco, false));
    // off, nothing of it works
    loco.cab(C::SpeedCtrlButton { button: 6 });
    loco.cab(C::SpeedCtrlInc);
    assert!(!loco.cab(C::SpeedCtrlPowerInc));
    assert_eq!(cruise(&loco).speed, 0.0);
    loco.drive(5);
    assert_eq!(second(&loco), 0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_switch_of_the_railbus_moves_its_second_controller() {
    let Some(mut railbus) = alone("21xm_v1/214ma") else {
        return;
    };
    start_up(&mut railbus);
    get_going(&mut railbus);
    full_power(&mut railbus, 20);
    for on in [true, false] {
        assert!(switch(&mut railbus, on));
        assert_eq!(second(&railbus), i32::from(on));
        assert_eq!(cruise(&railbus).active, on);
        assert_eq!(is_engaged(&railbus), on);
        railbus.drive(10);
    }
}

/// The 6Dg ready to run, its demand in steps of a size, 0 for none.
fn stepped_6dg(step: &str) -> Option<Driven> {
    let mut loco = train_of(vec![changed(
        "pkp/6dg_v1/6dg",
        &[("UCList:", "CtrlValStep", step)],
    )?]);
    get_6dg_going(&mut loco);
    Some(loco)
}

/// Onto a position for one step, then holding for a second.
fn tap(loco: &mut Driven, position: i32) {
    move_to(loco, position);
    loco.train.step();
    move_to(loco, HOLD);
    loco.drive(1);
}

/// What the demand changes by, a step of the physics after another, with the controller on a position for some seconds.
fn changes(loco: &mut Driven, position: i32, seconds: u32) -> Vec<f64> {
    move_to(loco, position);
    let mut changes = Vec::new();
    let mut before = demand(loco);
    for _ in 0..seconds * 100 {
        attend(loco);
        loco.train.step();
        if (demand(loco) - before).abs() > 1e-9 {
            changes.push(demand(loco) - before);
            before = demand(loco);
        }
    }
    changes
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_demand_of_the_6dg_goes_by_steps_of_5_percent() {
    let Some(mut loco) = stepped_6dg("0.05") else {
        return;
    };
    let universal = &loco.train.vehicle(0).definition().fiz.control.universal;
    let row = |position: i32| &universal.positions[usize::try_from(position).unwrap()];
    assert_eq!((row(RAISE).target, row(RAISE).max), (1.0, 1.0));
    assert_eq!((row(LOWER).target, row(LOWER).min), (0.0, 0.0));
    // tapped, a step at a time, 20 of them from end to end
    for (position, sign, end) in [(RAISE, 1.0, 1.0), (LOWER, -1.0, 0.0)] {
        let mut moved = 0;
        for _ in 0..23 {
            let before = demand(&loco);
            tap(&mut loco, position);
            assert_near(demand(&loco), f64::clamp(before + sign * 0.05, 0.0, 1.0), 1e-5);
            assert_near(effective(&loco), demand(&loco), 1e-5);
            moved += u32::from((demand(&loco) - before).abs() > 1e-9);
        }
        assert_eq!(moved, 20);
        assert_near(demand(&loco), end, 1e-5);
    }
    // and held
    for (position, change, end) in [(RAISE, 0.05, 1.0), (LOWER, -0.05, 0.0)] {
        let changes = changes(&mut loco, position, 12);
        assert_eq!(changes.len(), 20);
        for value in changes {
            assert_near(value, change, 1e-5);
        }
        assert_near(demand(&loco), end, 1e-5);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn without_steps_the_demand_of_the_6dg_moves_smoothly() {
    let Some(mut loco) = stepped_6dg("0") else { return };
    tap(&mut loco, RAISE);
    assert_near(demand(&loco), 0.01, 1e-5);
    let up = changes(&mut loco, RAISE, 12);
    assert!(up.len() > 100);
    assert!(up.iter().all(|&change| change > 0.0 && change < 0.05 - 1e-6));
    assert_near(demand(&loco), 1.0, 1e-5);
    assert!(changes(&mut loco, LOWER, 12).len() > 100);
    assert_near(demand(&loco), 0.0, 1e-5);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_drive_of_the_6dg_follows_its_demand() {
    let mut before = [0.0; 5];
    for taps in [5, 10, 15, 20] {
        let Some(mut loco) = stepped_6dg("0.05") else {
            return;
        };
        for _ in 0..taps {
            for position in [RAISE, HOLD] {
                move_to(&mut loco, position);
                loco.train.step();
            }
        }
        assert_near(demand(&loco), 0.05 * f64::from(taps), 1e-5);
        assert_near(effective(&loco), 0.05 * f64::from(taps), 1e-5);
        loco.drive(10);
        let state = state(&loco);
        let now = [
            effective(&loco),
            state.traction.revolutions * 60.0,
            state.traction.force.abs(),
            state.traction.engine_power,
            speed(&loco),
        ];
        println!(
            "6Dg: {:.2}, {:.0} rpm, {:.0} N, {:.0} kW, {:.1} km/h",
            now[0], now[1], now[2], now[3], now[4]
        );
        assert!(
            before.iter().zip(&now).all(|(before, now)| now > before),
            "{now:?} after {before:?}"
        );
        before = now;
    }
}
