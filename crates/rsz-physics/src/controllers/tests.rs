// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_camshaft.cpp, tests/unit/test_cntrl.cpp, tests/unit/test_line_contactors_interlock.cpp, tests/unit/test_equipment_faults.cpp
//! The controllers of series motors, on a locomotive made up after the Skoda 181.

use rsz_core::End;
use rsz_vehicle_def::fiz::{LineContactorsInterlock, Start};

use super::connectors::{
    held_by_local_converter_switch, is_under_line_contactors_position, line_contactors_lamp_lit,
    louvres_closed, main_circuit_lamps_enabled,
};
use super::originals::{Bench, Original};
use super::*;
use crate::state::VehicleState;
use crate::types::Faults;

/// The starting resistances of the Skoda 181 (cd/181_v2): 6 motors in series up to position 22, then two branches of 3 up to
/// 34, then three branches of 2 up to 43; columns: position, resistance, branches, motors in a branch, automatic switching.
fn skoda_resistors() -> Vec<String> {
    let series = [
        15.87, 12.32, 10.03, 8.54, 6.98, 5.84, 5.35, 4.87, 3.88, 2.92, 2.68, 2.43, 2.19, 1.95, 1.70, 1.46,
        1.22, 0.97, 0.49, 0.24, 0.00,
    ];
    let series_parallel = [
        4.50, 3.63, 3.11, 2.42, 2.08, 1.73, 1.38, 1.04, 0.69, 0.35, 0.17, 0.00,
    ];
    let parallel = [2.78, 2.29, 1.80, 1.41, 1.02, 0.73, 0.44, 0.24, 0.00];
    let mut rows = vec!["0 0 0 0 0".to_owned(), "1 999999 1 6 0".to_owned()];
    for (resistances, group) in [
        (&series[..], "1 6"),
        (&series_parallel, "2 3"),
        (&parallel, "3 2"),
    ] {
        for resistance in resistances {
            rows.push(format!("{} {resistance} {group} 0", rows.len()));
        }
    }
    rows
}

/// An electric locomotive with a camshaft, made after the Skoda 181.
fn skoda() -> Original {
    let motors = [
        "0 33.75 57 0.4 225.70 57 0.4",
        "1 31.66 69 0.4 217.10 69 0.4",
        "2 30.52 90 0.4 212.80 90 0.4",
        "3 28.74 107 0.4 199.55 107 0.4",
    ];
    Original::wagon()
        .keys("Param", "M=124200 Vmax=90")
        .keys("Dimensions", "L=18.8")
        .keys("Wheels", "D=1.25 Axle=Co'Co'")
        .keys(
            "Engine",
            "EngineType=ElectricSeriesMotor Volt=967 Trans=21:89 WindingRes=0.084 nmax=1870",
        )
        .keys(
            "Circuit",
            "CircuitRes=0.01 ImaxLo=550 ImaxHi=550 IminLo=307 IminHi=332",
        )
        .keys(
            "Cntrl",
            "MCPN=43 SCPN=3 CoupledCtrl=No IniCDelay=0.2 SCDelay=0.18 SCDDelay=0.18 Camshaft=Yes",
        )
        .rows("MotorParamTable0", &motors.map(str::to_owned))
        .rows("RList", &skoda_resistors())
        // the number of the positions, not that of the rows
        .set("RList", "Size", "43")
}

/// The locomotive running with the line contactors closed and the camshaft at a position, the master controller moved to
/// another one.
fn running(direction: i32, actual: i32, main: i32) -> Bench {
    let mut bench = Bench::new(&skoda(), 1);
    let state = bench.state();
    state.cab.active = 1;
    state.controllers.direction = direction;
    let circuit = &mut state.traction.main;
    circuit.line_breaker.closed = true;
    circuit.contactors.closed = true;
    circuit.contactors.since_switch = 10.0;
    // the pressure switch lets the line contactors close
    state.air.brake_pipe.pressure = 5.0;
    state.air.brakes.cylinder_pressure = 0.0;
    state.controllers.main_actual = actual;
    state.controllers.main = main;
    bench
}

/// Steps the camshaft as the physics does, each step once the delay since the previous one passed; returns where it ended up.
fn run_camshaft(bench: &mut Bench, steps: usize) -> i32 {
    for _ in 0..steps {
        bench.state().traction.main.contactors.since_switch = 10.0;
        bench.turn(auto_relay_check);
    }
    bench.state().controllers.main_actual
}

#[test]
fn backwards_the_camshaft_goes_back_down_from_the_last_series_position() {
    // eu07/maszyna#393: it stayed there, whatever the driver did, the motors pulling
    let mut bench = running(-1, 22, 15);
    let definition = bench.definition();
    assert!(definition.fiz.control.camshaft);
    assert_eq!(definition.fiz.series.resistor_positions, 43);
    assert_eq!(rows::resistors(definition, 22).branches, 1);
    assert_eq!(rows::resistors(definition, 23).branches, 2);
    assert_eq!(run_camshaft(&mut bench, 1), 21);
    assert_eq!(run_camshaft(&mut bench, 10), 15);

    let mut bench = running(-1, 22, 0);
    assert_eq!(run_camshaft(&mut bench, 30), 0);
    assert!(!bench.state().traction.main.contactors.closed);
}

#[test]
fn backwards_the_camshaft_stays_in_the_series_connection() {
    let mut bench = running(-1, 20, 43);
    assert_eq!(run_camshaft(&mut bench, 10), 22);

    // unless more branches are allowed backwards
    let definition = skoda().set("Cntrl", "BackwardsBranchesAllowed", "2");
    let mut wider = Bench::new(&definition, 1);
    *wider.state() = bench.state().clone();
    assert_eq!(run_camshaft(&mut wider, 20), 34);
}

#[test]
fn forwards_the_camshaft_goes_through_all_the_connections_and_back() {
    let mut bench = running(1, 20, 43);
    assert_eq!(run_camshaft(&mut bench, 30), 43);
    bench.state().controllers.main = 10;
    assert_eq!(run_camshaft(&mut bench, 40), 10);
}

#[test]
fn a_step_of_the_camshaft_waits_for_its_delay() {
    let mut bench = running(1, 5, 8);
    bench.state().traction.main.contactors.since_switch = 0.17;
    assert!(!bench.turn(auto_relay_check));
    assert_eq!(bench.state().controllers.main_actual, 5);
    bench.state().traction.main.contactors.since_switch = 0.19;
    assert!(bench.turn(auto_relay_check));
    assert_eq!(bench.state().controllers.main_actual, 6);
    assert_eq!(bench.state().traction.main.contactors.since_switch, 0.0);
    // one of a broken camshaft for ever, and that of broken control circuits only at the first position
    bench.state().traction.main.contactors.since_switch = 1e6;
    bench.state().body.faults = Faults::CAMSHAFT;
    assert!(!bench.turn(auto_relay_check));
    bench.state().body.faults = Faults::CONTROL;
    assert!(bench.turn(auto_relay_check));
}

#[test]
fn the_automatic_start_waits_for_the_current_to_fall() {
    // the rows from 2 on are left by themselves once the current is under IminLo
    let rows: Vec<String> = skoda_resistors()
        .iter()
        .enumerate()
        .map(|(at, row)| {
            if at >= 2 {
                format!("{}1", &row[..row.len() - 1])
            } else {
                row.clone()
            }
        })
        .collect();
    let definition = skoda()
        .rows("RList", &rows)
        .set("RList", "Size", "43")
        .set("Cntrl", "AutoRelay", "Yes");
    let mut bench = Bench::new(&definition, 1);
    assert!(bench.state().controllers.auto_relay);
    *bench.state() = running(1, 5, 22).state().clone();
    bench.state().controllers.auto_relay = true;
    bench.state().traction.min_current = 307;
    bench.state().traction.motor_current = 400.0;
    assert_eq!(run_camshaft(&mut bench, 3), 5);
    bench.state().traction.motor_current = 300.0;
    assert_eq!(run_camshaft(&mut bench, 3), 8);
}

/// The first position of the master controller after another one without the starting resistors in the circuit, 0 for none.
fn resistance_free_position(definition: &VehicleDefinition, after: i32) -> i32 {
    (after + 1..=definition.fiz.control.main_positions)
        .find(|position| rows::resistors(definition, *position).resistance < 0.01)
        .unwrap_or(0)
}

fn controllers_at(definition: &Original, main: i32, second: i32) -> Bench {
    let mut bench = Bench::new(definition, 1);
    let state = bench.state();
    state.cab.active = 1;
    state.controllers.main = main;
    state.controllers.second = second;
    bench
}

fn main_ctrl(bench: &mut Bench, up: bool) -> bool {
    bench
        .turn(|turn| {
            if up {
                inc_main_ctrl(turn, 1)
            } else {
                dec_main_ctrl(turn, 1)
            }
        })
        .unwrap()
}

fn second_ctrl(bench: &mut Bench, up: bool, speed: i32) -> bool {
    bench
        .turn(|turn| {
            if up {
                inc_scnd_ctrl(turn, speed)
            } else {
                dec_scnd_ctrl(turn, speed)
            }
        })
        .unwrap()
}

#[test]
fn the_lock_keeps_the_shunting_off_at_zero_and_on_the_resistors() {
    // eu07/maszyna#402
    let locked = skoda().set("Cntrl", "ScndCtrlResistiveLock", "Yes");
    let definition = locked.definition();
    let free = resistance_free_position(&definition, 0);
    assert_eq!(free, 22);
    for position in 0..=43 {
        let mut bench = controllers_at(&locked, position, 0);
        let opens = [22, 34, 43].contains(&position);
        assert_eq!(second_ctrl(&mut bench, true, 1), opens, "position {position}");
        assert_eq!(
            bench.state().controllers.second,
            i32::from(opens),
            "position {position}"
        );
        // without the lock the field shunting engages on any position, as before
        assert!(second_ctrl(&mut controllers_at(&skoda(), position, 0), true, 1));
    }
    // down on a position without resistors
    let mut bench = controllers_at(&locked, free, 2);
    assert!(second_ctrl(&mut bench, false, 1));
    assert_eq!(bench.state().controllers.second, 1);
    assert!(second_ctrl(&mut bench, false, 2));
    assert_eq!(bench.state().controllers.second, 0);
    // but not on the resistors, a state the lock doesn't let arise
    let mut bench = controllers_at(&locked, free - 1, 1);
    assert!(!second_ctrl(&mut bench, false, 1));
    assert!(!second_ctrl(&mut bench, false, 2));
    assert_eq!(bench.state().controllers.second, 1);
}

#[test]
fn the_master_controller_taken_off_a_shunted_position_drops_the_shunting() {
    for (kind, turns) in [("ep09", true), ("et22", false)] {
        let locked = skoda()
            .set("Cntrl", "ScndCtrlResistiveLock", "Yes")
            .set("Param", "Type", kind);
        // back onto the last resistor
        let mut bench = controllers_at(&locked, 22, 1);
        if !turns {
            // the ET22's master controller doesn't turn with the shunt on: the shunt goes off first, as before
            assert!(!main_ctrl(&mut bench, false));
            assert_eq!(bench.state().controllers.main, 22);
            assert!(second_ctrl(&mut bench, false, 1));
        }
        assert!(main_ctrl(&mut bench, false));
        assert_eq!(
            (bench.state().controllers.main, bench.state().controllers.second),
            (21, 0)
        );
        // and the master controller goes on down to zero, nothing left locked
        while main_ctrl(&mut bench, false) {}
        assert_eq!(bench.state().controllers.main, 0);

        // up from the last series position onto the resistors of the parallel ones
        let mut bench = controllers_at(&locked, 22, 1);
        bench.state().controllers.direction = 1;
        assert_eq!(main_ctrl(&mut bench, true), turns);
        let controllers = &bench.state().controllers;
        assert_eq!(
            (controllers.main, controllers.second),
            if turns { (23, 0) } else { (22, 1) }
        );

        // set directly, as by the train or the program, in the next update
        let mut bench = controllers_at(&locked, 21, 1);
        bench.rig.run(0.01);
        assert_eq!(
            (bench.state().controllers.main, bench.state().controllers.second),
            (21, 0)
        );
    }
}

/// A vehicle whose line contactors could close, but for the interlock.
fn ready(interlock: &str) -> Bench {
    let definition = if interlock.is_empty() {
        Original::wagon()
    } else {
        Original::wagon().set("Cntrl", "LineContactorsInterlock", interlock)
    };
    ready_of(&definition)
}

fn ready_of(definition: &Original) -> Bench {
    let mut bench = Bench::new(definition, 0);
    let state = bench.state();
    state.traction.main.line_breaker.closed = true;
    state.controllers.direction = 1;
    state.air.brake_pipe.pressure = 5.0;
    state.air.brakes.cylinder_pressure = 0.0;
    bench
}

fn may_close(bench: &mut Bench) -> bool {
    bench.turn(motor_connectors_check)
}

#[test]
fn the_line_contactors_need_the_breaker_a_direction_and_the_brakes_off() {
    let mut bench = ready_of(&Original::wagon().keys("Engine", "PressureSwitch=Yes"));
    assert!(may_close(&mut bench));
    bench.state().controllers.direction = 0;
    assert!(!may_close(&mut bench));
    bench.state().controllers.direction = -1;
    assert!(may_close(&mut bench));
    bench.state().traction.fuse_blown = true;
    assert!(!may_close(&mut bench));
    bench.state().traction.fuse_blown = false;
    bench.state().air.brakes.cylinder_pressure = 2.1;
    assert!(!may_close(&mut bench));
    bench.state().air.brakes.cylinder_pressure = 1.9;
    assert!(may_close(&mut bench));
    bench.state().traction.main.line_breaker.closed = false;
    assert!(!may_close(&mut bench));
}

#[test]
fn the_pressure_switch_looks_at_the_pipe_with_or_without_the_cylinders() {
    let keys = "PressureSwitch=Yes PressureSwitchOff=3.0 PressureSwitchOn=4.0";
    for watches in [true, false] {
        let mut definition = Original::wagon().keys("Engine", keys);
        if !watches {
            definition = definition.set("Engine", "PressureSwitchBrakeCylinder", "No");
        }
        let mut bench = ready_of(&definition);
        bench.state().air.brakes.cylinder_pressure = 3.8;
        assert_eq!(may_close(&mut bench), !watches);
        bench.state().air.brakes.cylinder_pressure = 0.0;
        bench.state().air.brake_pipe.pressure = 2.9;
        assert!(!may_close(&mut bench));
        // it holds up to the higher pressure
        bench.state().air.brake_pipe.pressure = 3.9;
        assert!(!may_close(&mut bench));
        assert!(bench.state().traction.main.relays.pressure_switch);
        bench.state().air.brake_pipe.pressure = 4.0;
        assert!(may_close(&mut bench));
        bench.state().air.brake_pipe.pressure = 3.1;
        assert!(may_close(&mut bench));
    }
}

#[test]
fn an_interlock_on_the_converter_asks_for_the_vehicles_own() {
    for (word, interlock) in [
        ("", LineContactorsInterlock::None),
        ("Converter", LineContactorsInterlock::Converter),
        ("MotorBlowers", LineContactorsInterlock::MotorBlowers),
        ("Something", LineContactorsInterlock::None),
    ] {
        assert_eq!(
            ready(word)
                .definition()
                .fiz
                .control
                .starts
                .line_contactors_interlock,
            interlock
        );
    }
    // without one the converter and the blowers don't matter
    assert!(may_close(&mut ready("")));

    let mut bench = ready("Converter");
    // the 110 V from the other section doesn't run this one's fans
    bench.state().electrics.low_voltage.power_110v = true;
    assert!(!may_close(&mut bench));
    bench.state().electrics.converter.running = true;
    assert!(may_close(&mut bench));
    bench.state().traction.main.line_breaker.closed = false;
    assert!(!may_close(&mut bench));
}

#[test]
fn the_lamps_and_the_louvres_tell_what_holds_the_start() {
    let ask = |bench: &mut Bench, what: fn(&VehicleDefinition, &VehicleState) -> bool| {
        let definition = bench.definition().clone();
        what(&definition, bench.state())
    };
    // held by the local switch of the converter only where they wait for that converter
    for (interlock, held) in [("Converter", true), ("MotorBlowers", false), ("", false)] {
        let mut bench = ready(interlock);
        assert!(!ask(&mut bench, held_by_local_converter_switch));
        bench.state().electrics.converter.allowed_locally = false;
        assert_eq!(ask(&mut bench, held_by_local_converter_switch), held);
    }
    // the lamps go out with the start cut off: by the pressure switch, or by the brakes without one
    for (present, cylinder, switch, lit) in [
        ("No", 0.9, false, true),
        ("No", 1.0, false, false),
        ("Yes", 3.8, false, true),
        ("Yes", 0.0, true, false),
    ] {
        let mut bench = ready_of(&Original::wagon().set("Engine", "PressureSwitch", present));
        bench.state().air.brakes.cylinder_pressure = cylinder;
        bench.state().traction.main.relays.pressure_switch = switch;
        assert_eq!(
            ask(&mut bench, main_circuit_lamps_enabled),
            lit,
            "{present} {cylinder} {switch}"
        );
        assert_eq!(ask(&mut bench, line_contactors_lamp_lit), lit);
        bench.state().traction.main.contactors.closed = true;
        assert!(!ask(&mut bench, line_contactors_lamp_lit));
    }
    // of a diesel-electric it tells only that they are open
    let diesel = Original::wagon().keys("Engine", "EngineType=DieselElectric PressureSwitch=Yes");
    let mut bench = ready_of(&diesel);
    bench.state().traction.main.relays.pressure_switch = true;
    assert!(ask(&mut bench, line_contactors_lamp_lit));
    assert!(!ask(&mut bench, main_circuit_lamps_enabled));
    // the louvres open at 5 bar unless the definition says otherwise
    for (key, closed, open) in [("", 4.9, 5.0), ("LouvresOpenPressure=4", 3.9, 4.5)] {
        let definition = match key {
            "" => Original::wagon(),
            key => Original::wagon().keys("Cntrl", key),
        };
        let mut bench = Bench::new(&definition, 0);
        for (pressure, wanted) in [(closed, true), (open, false)] {
            bench.state().air.supply.main_reservoir_pressure = pressure;
            assert_eq!(ask(&mut bench, louvres_closed), wanted, "{pressure}");
        }
    }
    // the contactors of any but a few diesels are asked for from the first position on
    let mut bench = Bench::new(&skoda(), 1);
    assert!(ask(&mut bench, is_under_line_contactors_position));
    bench.state().controllers.main = 1;
    assert!(!ask(&mut bench, is_under_line_contactors_position));
}

#[test]
fn an_interlock_on_the_blowers_asks_for_all_of_them() {
    let mut bench = ready("MotorBlowers");
    bench.state().traction.blowers[End::Front].active = true;
    assert!(!may_close(&mut bench));
    bench.state().traction.blowers[End::Rear].active = true;
    assert!(may_close(&mut bench));
}

#[test]
fn a_blower_starting_with_the_speed_needs_to_be_switched_on_and_powered() {
    // it can't be running before the line contactors close, nor after a stop longer than it keeps running for
    let blowers = |start: &str| {
        let definition = Original::wagon()
            .keys("Engine", "MotorBlowersStartVelocity=5")
            .set("Cntrl", "MotorBlowersStart", start)
            .set("Cntrl", "LineContactorsInterlock", "MotorBlowers");
        let mut bench = ready_of(&definition);
        for end in End::BOTH {
            bench.state().traction.blowers[end].enabled = true;
        }
        bench
    };
    let mut bench = blowers("Manual");
    assert_eq!(bench.definition().fiz.control.starts.motor_blowers, Start::Manual);
    assert!(may_close(&mut bench));
    bench.state().traction.blowers[End::Rear].disabled = true;
    assert!(!may_close(&mut bench));
    bench.state().traction.blowers[End::Rear].disabled = false;
    bench.state().traction.blowers[End::Rear].enabled = false;
    assert!(!may_close(&mut bench));

    let mut bench = blowers("Converter");
    for end in End::BOTH {
        // nothing for the driver to switch on
        bench.state().traction.blowers[end].enabled = false;
    }
    assert!(!may_close(&mut bench));
    bench.state().electrics.low_voltage.power_110v = true;
    assert!(may_close(&mut bench));

    let mut bench = blowers("Battery");
    assert!(!may_close(&mut bench));
    bench.state().electrics.low_voltage.power_24v = true;
    assert!(may_close(&mut bench));
}

#[test]
fn where_the_breaker_holds_without_voltage_the_undervoltage_relay_opens_the_contactors() {
    for first in [false, true] {
        let mut definition = Original::wagon();
        if first {
            definition = definition.set("Cntrl", "PantRequiresMain", "Yes");
        }
        let mut bench = ready_of(&definition);
        bench.state().traction.main.relays.undervoltage_holds = false;
        assert_eq!(may_close(&mut bench), !first);
    }
}

#[test]
fn the_controllers_go_from_end_to_end_with_somebody_in_the_cab() {
    let mut bench = controllers_at(&skoda(), 0, 0);
    bench.state().controllers.direction = 1;
    for position in 1..=43 {
        assert!(main_ctrl(&mut bench, true));
        assert_eq!(bench.state().controllers.main, position);
    }
    assert!(!main_ctrl(&mut bench, true));
    assert!(second_ctrl(&mut bench, true, 2));
    assert_eq!(bench.state().controllers.second, 3);
    assert!(!second_ctrl(&mut bench, true, 1));
    assert!(second_ctrl(&mut bench, false, 1));
    assert_eq!(bench.state().controllers.second, 2);
    assert!(second_ctrl(&mut bench, false, 2));
    while main_ctrl(&mut bench, false) {}
    assert_eq!(
        (bench.state().controllers.main, bench.state().controllers.second),
        (0, 0)
    );

    bench.state().cab.active = 0;
    assert!(!main_ctrl(&mut bench, true));
    assert!(!second_ctrl(&mut bench, true, 1));
}

#[test]
fn only_an_optional_automatic_start_has_a_switch() {
    let switch = |bench: &mut Bench, on| bench.turn(|turn| auto_relay_switch(turn, on)).unwrap();
    for (kind, starts_on, has_switch) in [
        ("No", false, false),
        ("Yes", true, false),
        ("Optional", false, true),
    ] {
        let mut bench = Bench::new(&skoda().set("Cntrl", "AutoRelay", kind), 1);
        assert_eq!(bench.state().controllers.auto_relay, starts_on);
        assert_eq!(switch(&mut bench, true), has_switch);
        assert_eq!(bench.state().controllers.auto_relay, starts_on || has_switch);
        assert!(!switch(&mut bench, true));
        assert_eq!(switch(&mut bench, false), has_switch);
    }
}
