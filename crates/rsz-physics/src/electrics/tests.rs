// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_mains_before_pantographs.cpp, tests/unit/test_pressure_switch.cpp, tests/unit/test_cntrl.cpp, tests/unit/test_pullee.cpp
//! The battery, the line breaker, the converter and the pantographs, each worked by hand on vehicles made up for it. The whole vehicles of the original's tests are in `tests/electrics.rs`.

use rsz_core::End;
use rsz_vehicle_def::fiz::{Couplings, Start};

use super::*;
use crate::controllers::originals::{Bench, Original, assert_near};
use crate::event::Event;
use crate::fleet::Turn;
use crate::rig::Rig;
use crate::types::{Damage, Faults, LampSet, Operation, Scope};

pub(super) const STEP: f64 = 0.01;
/// The voltage of the wire \[V\].
pub(super) const WIRE: f64 = 3000.0;
pub(super) const EVERYTHING: Couplings = Couplings::COUPLER
    .with(Couplings::CONTROL)
    .with(Couplings::HIGH_VOLTAGE)
    .with(Couplings::HEATING)
    .with(Couplings::PERMANENT)
    .with(Couplings::POWER_24V)
    .with(Couplings::POWER_110V);

/// A carriage which can be joined by any cable.
pub(super) fn carriage() -> Original {
    Original::wagon()
        .set("BuffCoupl", "AllowedFlag", "2047")
        .keys("Light", "LMaxVoltage=110")
}

/// An electric locomotive with two pantographs, which works from 2000 V up.
pub(super) fn electric() -> Original {
    carriage()
        .keys("Param", "PWR=2000")
        .keys(
            "Engine",
            "EngineType=ElectricSeriesMotor Volt=3000 nmax=1500 Trans=21:89 WindingRes=0.1",
        )
        .keys("Cntrl", "MCPN=4 SCPN=2 SCDelay=0.5 MainInitTime=1")
        .keys(
            "Power",
            "EnginePower=CurrentCollector CollectorsNo=2 MaxVoltage=3600 MinV=2000 MinPress=3.5 MaxPress=5",
        )
}

/// Under the wire with the pantographs up, everything ready for the line breaker to close.
pub(super) fn supplied(definition: &Original) -> Bench {
    let mut bench = Bench::new(definition, 1);
    let state = bench.state();
    state.cab.active = 1;
    state.air.brake_pipe.pressure = 5.0;
    state.body.since_switching = 1.0;
    state.electrics.pantograph_circuit.supply_voltage = WIRE;
    state.electrics.low_voltage.battery_on = true;
    set_supply(&mut state.electrics.low_voltage, 110.0, false);
    state.traction.main.line_breaker.init_countdown = 0.0;
    bench
}

fn closed(bench: &mut Bench) -> bool {
    bench.state().traction.main.line_breaker.closed
}

fn close(bench: &mut Bench) -> bool {
    bench.turn(|turn| main_switch(turn, true, Scope::Local)).unwrap()
}

pub(super) fn wait(bench: &mut Bench, seconds: f64, mut work: impl FnMut(&mut Turn<'_, '_>, f64)) {
    bench.turns((seconds / STEP).round() as usize, |turn| work(turn, STEP));
}

// The battery

fn battery(bench: &mut Bench) -> f64 {
    bench.state().electrics.low_voltage.battery_voltage
}

#[test]
fn the_battery_runs_down_and_is_charged() {
    let mut bench = supplied(&electric());
    let full = battery(&mut bench);
    assert_eq!(full, 110.0);
    // 2 V a second, and a little for the line breaker and the lamps of an end
    wait(&mut bench, 1.0, update_battery_voltage);
    assert_near(battery(&mut bench), 108.0, 1e-9);
    bench.state().traction.main.line_breaker.closed = true;
    bench.state().electrics.lights.lit[End::Front] = LampSet(1);
    bench.state().electrics.lights.lit[End::Rear] = LampSet(2);
    wait(&mut bench, 1.0, update_battery_voltage);
    assert_near(battery(&mut bench), 106.0 - 0.05 - 0.003 - 0.001, 1e-9);
    // the converter charges it no further than full
    bench.state().electrics.low_voltage.power_110v = true;
    wait(&mut bench, 1.0, update_battery_voltage);
    assert_near(battery(&mut bench), 108.0 - 2.0 * (0.05 + 0.003 + 0.001), 1e-9);
    wait(&mut bench, 5.0, update_battery_voltage);
    assert_near(battery(&mut bench), 110.0, 1e-4);

    // switched off its voltage drops at once to that of one run down, and hardly further
    bench.state().electrics.low_voltage.battery_on = false;
    wait(&mut bench, 1.0, update_battery_voltage);
    assert_near(battery(&mut bench), 110.0 / 1.22, 0.01);
    let before = battery(&mut bench);
    wait(&mut bench, 10.0, update_battery_voltage);
    assert_near(battery(&mut bench), before - 0.000_04, 1e-9);
}

#[test]
fn a_battery_too_low_opens_the_line_breaker() {
    let mut bench = supplied(&electric());
    bench.state().traction.main.line_breaker.closed = true;
    bench.state().electrics.low_voltage.battery_voltage = 110.0 / 1.56;
    wait(&mut bench, 1.0, update_battery_voltage);
    assert!(closed(&mut bench));
    bench.state().electrics.low_voltage.battery_voltage = 110.0 / 1.58;
    bench.state().outbox.take_events();
    wait(&mut bench, 1.0, update_battery_voltage);
    assert!(!closed(&mut bench));
    let events = bench.state().outbox.take_events();
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, Event::OutOfTheOrdinary))
            .count(),
        1
    );
}

#[test]
fn the_battery_of_a_diesel_stays_full() {
    let mut bench = Bench::new(&carriage().keys("Engine", "EngineType=DieselEngine"), 0);
    bench.state().electrics.low_voltage.battery_voltage = 50.0;
    wait(&mut bench, STEP, update_battery_voltage);
    assert_eq!(battery(&mut bench), 110.0);
}

#[test]
fn the_switch_of_the_battery_goes_both_ways_along_the_train() {
    let mut rig = Rig::new();
    let ids = [0, 1, 2].map(|at| electric().add_to(&mut rig, &format!("car{at}"), i32::from(at == 1)));
    rig.join_all(EVERYTHING);
    rig.vehicle_mut(ids[0]).state.cab.pullee_mode = true;
    let on = |rig: &Rig| ids.map(|id| rig.state(id).electrics.low_voltage.battery_on);
    let switch = |rig: &mut Rig, on, scope| {
        let switched = rig
            .fleet
            .with_turn(ids[1], |turn| battery_switch(turn, on, scope));
        switched.unwrap().unwrap()
    };
    // no cab is active yet; the battery of a vehicle prepared for hauling stays off
    assert!(switch(&mut rig, true, Scope::Consist));
    assert_eq!(on(&rig), [false, true, true]);
    assert!(!switch(&mut rig, true, Scope::Consist));
    assert!(switch(&mut rig, false, Scope::Local));
    assert_eq!(on(&rig), [false, false, true]);
    // one which is switched by itself isn't by hand
    let mut bench = Bench::new(&electric().set("Cntrl", "BatteryStart", "Automatic"), 1);
    assert_eq!(
        bench.turn(|turn| battery_switch(turn, true, Scope::Local)),
        Ok(false)
    );
}

#[test]
fn the_ground_relay_drops_without_the_low_voltage() {
    for (kind, returns) in [("ep", false), ("ezt", true)] {
        let mut bench = Bench::new(&electric().set("Param", "Type", kind), 0);
        let starts = &bench.definition().fiz.control.starts;
        assert_eq!(
            starts.ground_relay,
            if returns { Start::Automatic } else { Start::Manual }
        );
        assert_eq!(
            starts.converter_overload_relay,
            if returns { Start::Converter } else { Start::Manual }
        );
        wait(&mut bench, STEP, low_voltage_power_check);
        assert!(!bench.state().traction.main.relays.ground_holds);
        set_supply(&mut bench.state().electrics.low_voltage, 0.0, true);
        wait(&mut bench, STEP, low_voltage_power_check);
        assert_eq!(bench.state().traction.main.relays.ground_holds, returns, "{kind}");
    }
}

// The line breaker

#[test]
fn the_line_breaker_closes_once_the_main_circuit_is_ready() {
    let mut bench = supplied(&electric());
    let state = bench.state();
    state.electrics.pantograph_circuit.supply_voltage = 0.0;
    state.traction.main.line_breaker.init_countdown = 0.0;
    wait(&mut bench, STEP, mains_check);
    assert_eq!(bench.state().traction.main.line_breaker.init_countdown, 1.0);
    assert!(!close(&mut bench));
    bench.state().electrics.pantograph_circuit.supply_voltage = WIRE;
    wait(&mut bench, 0.99, mains_check);
    assert!(!close(&mut bench));
    wait(&mut bench, 0.02, mains_check);
    assert!(close(&mut bench));
    assert!(closed(&mut bench));
    assert_eq!(bench.state().body.since_switching, 0.0);
    // closed already
    assert!(!close(&mut bench));
    assert_eq!(
        bench.turn(|turn| main_switch(turn, false, Scope::Local)),
        Ok(true)
    );
}

#[test]
fn a_line_breaker_which_starts_by_itself_closes_with_the_voltage() {
    let mut bench = supplied(&electric().set("Cntrl", "MainStart", "Automatic"));
    bench.state().electrics.pantograph_circuit.supply_voltage = 0.0;
    wait(&mut bench, 2.0, mains_check);
    assert!(!closed(&mut bench));
    bench.state().electrics.pantograph_circuit.supply_voltage = WIRE;
    wait(&mut bench, 0.9, mains_check);
    assert!(!closed(&mut bench));
    wait(&mut bench, 0.2, mains_check);
    assert!(closed(&mut bench));
}

#[test]
fn whatever_holds_the_line_breaker_open() {
    type Change = fn(&mut crate::state::VehicleState);
    let holds: [(&str, Change); 11] = [
        ("too low a voltage", |state| {
            state.electrics.pantograph_circuit.supply_voltage = 1800.0
        }),
        ("the second controller", |state| state.controllers.second = 1),
        ("the converter overloaded", |state| {
            state.electrics.converter.overloaded = true
        }),
        ("the ground relay", |state| {
            state.traction.main.relays.ground_holds = false
        }),
        ("the undervoltage relay", |state| {
            state.traction.main.relays.undervoltage_holds = false
        }),
        ("the overvoltage relay", |state| {
            state.traction.main.relays.overvoltage_holds = false
        }),
        ("switched a moment ago", |state| state.body.since_switching = 0.5),
        ("off the rails", |state| state.body.damage = Damage::DERAILED),
        ("the differential relay", |state| {
            state.body.faults = Faults::DIFFERENTIAL_RELAY
        }),
        ("not ready", |state| {
            state.traction.main.line_breaker.init_countdown = 0.1
        }),
        ("nothing wrong with the wire but cut off", |state| {
            state.electrics.pantograph_circuit.supply_voltage = 0.0;
        }),
    ];
    for (what, change) in holds {
        let mut bench = supplied(&electric());
        change(bench.state());
        assert!(!bench.turn(main_switch::main_switch_check), "{what}");
        assert!(!close(&mut bench), "{what}");
    }
    let mut bench = supplied(&electric());
    assert!(bench.turn(main_switch::main_switch_check));
    // a camshaft has to stand where it gives no power
    let mut bench = supplied(&electric().set("Cntrl", "Camshaft", "Yes"));
    bench.state().controllers.main_actual = 1;
    assert!(!close(&mut bench));
    bench.state().controllers.main_actual = 0;
    assert!(close(&mut bench));
    // a vehicle without a master controller has none to switch
    assert!(!close(&mut supplied(&electric().set("Cntrl", "MCPN", "0"))));
}

#[test]
fn a_line_breaker_which_comes_before_the_pantographs_closes_on_the_battery() {
    let mut bench = supplied(&electric().set("Cntrl", "PantRequiresMain", "Yes"));
    let state = bench.state();
    state.electrics.pantograph_circuit.supply_voltage = 0.0;
    state.traction.main.relays.undervoltage_holds = false;
    wait(&mut bench, 1.1, mains_check);
    assert!(close(&mut bench));
    // it doesn't tell there is a voltage: what the main circuit feeds asks for it itself
    assert!(!bench.turn(|turn| main_circuit_powered(turn)));
    bench.state().electrics.pantograph_circuit.supply_voltage = 1000.0;
    assert!(!bench.turn(|turn| main_circuit_powered(turn)));
    bench.state().electrics.pantograph_circuit.supply_voltage = WIRE;
    assert!(bench.turn(|turn| main_circuit_powered(turn)));

    let mut bench = supplied(&electric().set("Cntrl", "PantRequiresMain", "Yes"));
    set_supply(&mut bench.state().electrics.low_voltage, 0.0, false);
    wait(&mut bench, 2.0, mains_check);
    assert!(!close(&mut bench));
}

#[test]
fn an_emergency_brake_under_power_opens_the_line_breaker() {
    let mut bench = supplied(&electric().set("Cntrl", "EmergencyBrakeMainOff", "2.5"));
    assert!(close(&mut bench));
    let mut goes = |main: i32, pipe: f64| {
        bench.state().controllers.main = main;
        bench.state().air.brake_pipe.pressure = pipe;
        wait(&mut bench, STEP, mains_check);
        closed(&mut bench)
    };
    assert!(goes(3, 2.8));
    assert!(goes(0, 0.5));
    assert!(!goes(1, 2.4));
    // and it doesn't close as long as the master controller is there
    bench.state().body.since_switching = 1.0;
    assert!(!close(&mut bench));
    bench.state().controllers.main = 0;
    assert!(close(&mut bench));
}

#[test]
fn the_line_breaker_of_a_diesel_is_its_engine() {
    let diesel =
        electric()
            .set("Engine", "EngineType", "DieselElectric")
            .set("Power", "EnginePower", "Internal");
    let mut bench = supplied(&diesel);
    assert!(close(&mut bench));
    assert!(!closed(&mut bench));
    assert!(bench.state().diesel.engine.startup_requested);
    // stopped, its pumps stop with it but for those switched on by themselves
    let state = bench.state();
    state.traction.main.line_breaker.closed = true;
    state.diesel.engine.startup_requested = false;
    (state.diesel.water_pump.active, state.diesel.water_pump.enabled) = (true, true);
    (state.diesel.fuel_pump.active, state.diesel.fuel_pump.enabled) = (true, false);
    assert_eq!(
        bench.turn(|turn| main_switch(turn, false, Scope::Local)),
        Ok(true)
    );
    assert!(!closed(&mut bench));
    assert!(bench.state().diesel.water_pump.active);
    assert!(!bench.state().diesel.fuel_pump.active);
}

// The converter

fn converter(bench: &mut Bench) -> bool {
    bench.state().electrics.converter.running
}

#[test]
fn the_converter_starts_after_its_delay_and_goes_with_the_main_circuit() {
    let mut bench = supplied(&electric().set("Cntrl", "ConverterStartDelay", "1"));
    wait(&mut bench, STEP, converter_check);
    assert!(
        bench
            .turn(|turn| converter_switch(turn, true, Scope::Local))
            .unwrap()
    );
    wait(&mut bench, 2.0, converter_check);
    assert!(!converter(&mut bench));
    assert!(close(&mut bench));
    wait(&mut bench, 0.99, converter_check);
    assert!(!converter(&mut bench));
    wait(&mut bench, 0.03, converter_check);
    assert!(converter(&mut bench));
    // the switch on the vehicle itself, the overload relay and the pressure lock stop it, and its delay begins anew
    type Change = fn(&mut ElectricState, bool);
    let stops: [Change; 3] = [
        |electrics, on| electrics.converter.allowed_locally = !on,
        |electrics, on| electrics.converter.overloaded = on,
        |electrics, on| electrics.pantograph_air.pressure_lock = on,
    ];
    for stop in stops {
        stop(&mut bench.state().electrics, true);
        wait(&mut bench, STEP, converter_check);
        assert!(!converter(&mut bench));
        stop(&mut bench.state().electrics, false);
        wait(&mut bench, 0.99, converter_check);
        assert!(!converter(&mut bench));
        wait(&mut bench, 0.03, converter_check);
        assert!(converter(&mut bench));
    }
}

#[test]
fn how_a_converter_starts() {
    let running = |start: &str| {
        let mut bench = supplied(&electric().set("Cntrl", "ConverterStart", start));
        assert!(close(&mut bench));
        // only one started by hand has the switch
        let switched = bench
            .turn(|turn| converter_switch(turn, true, Scope::Local))
            .unwrap();
        assert_eq!(switched, start == "Manual", "{start}");
        wait(&mut bench, 0.1, converter_check);
        let standing = converter(&mut bench);
        bench.state().controllers.direction = 1;
        wait(&mut bench, 0.1, converter_check);
        (standing, converter(&mut bench))
    };
    assert_eq!(running("Manual"), (true, true));
    assert_eq!(running("Automatic"), (true, true));
    assert_eq!(running("Direction"), (false, true));
    assert_eq!(running("Disabled"), (false, false));
}

#[test]
fn the_overload_relay_of_the_converter() {
    // that of a multiple unit drops with the line breaker open, and comes back as the converter is switched off
    let mut bench = supplied(&electric().set("Param", "Type", "ezt"));
    bench.state().electrics.converter.allowed = true;
    wait(&mut bench, STEP, converter_check);
    assert!(bench.state().electrics.converter.overloaded);
    // it doesn't hold the breaker open there
    assert!(close(&mut bench));
    wait(&mut bench, STEP, converter_check);
    assert!(!converter(&mut bench));
    bench.state().electrics.converter.allowed = false;
    bench.state().body.faults = Faults::CONVERTER;
    wait(&mut bench, STEP, converter_check);
    assert!(bench.state().electrics.converter.overloaded);
    bench.state().body.faults = Faults::NONE;
    wait(&mut bench, STEP, converter_check);
    assert!(!bench.state().electrics.converter.overloaded);

    // one reset by hand needs the low voltage for it
    let converter = &mut bench.state().electrics.converter;
    converter.overloaded = true;
    assert!(!converter.reset_overload_relay(false));
    assert!(converter.overloaded);
    assert!(converter.reset_overload_relay(true));
    assert!(!converter.overloaded);
    assert!(!converter.reset_overload_relay(true));
}

// The pantographs

fn raised(bench: &mut Bench) -> [bool; 2] {
    End::BOTH.map(|end| bench.state().electrics.pantographs[end].active)
}

fn operate(bench: &mut Bench, end: End, operation: Operation) {
    let done = bench.turn(|turn| operate_pantograph_valve(turn, end, operation, Scope::Local));
    assert_eq!(done, Ok(true));
    bench.turn(|turn| pantographs_check(turn, STEP));
}

#[test]
fn a_pantograph_goes_up_and_down_with_its_valve() {
    let mut bench = supplied(&electric());
    operate(&mut bench, End::Rear, Operation::EnableOn);
    assert_eq!(raised(&mut bench), [false, true]);
    // the button let go, it stays up
    operate(&mut bench, End::Rear, Operation::EnableOff);
    assert_eq!(raised(&mut bench), [false, true]);
    operate(&mut bench, End::Front, Operation::Enable);
    assert_eq!(raised(&mut bench), [true, true]);
    operate(&mut bench, End::Rear, Operation::Disable);
    assert_eq!(raised(&mut bench), [true, false]);
    assert_eq!(
        bench.turn(|turn| drop_all_pantographs(turn, true, Scope::Local)),
        Ok(true)
    );
    wait(&mut bench, STEP, pantographs_check);
    assert_eq!(raised(&mut bench), [false, false]);
    assert_eq!(
        bench.turn(|turn| drop_all_pantographs(turn, false, Scope::Local)),
        Ok(true)
    );
    wait(&mut bench, STEP, pantographs_check);
    // the switch of the front one is still on
    assert_eq!(raised(&mut bench), [true, false]);
    // without the low voltage the spring closes the valve
    set_supply(&mut bench.state().electrics.low_voltage, 0.0, false);
    wait(&mut bench, STEP, pantographs_check);
    assert_eq!(raised(&mut bench), [false, false]);
}

#[test]
fn only_the_pantographs_there_are_go_up() {
    for (layout, wanted) in [("1", [true, false]), ("2", [false, true]), ("3", [true, true])] {
        let mut bench = supplied(&electric().set("Power", "PhysicalLayout", layout));
        operate(&mut bench, End::Front, Operation::Enable);
        operate(&mut bench, End::Rear, Operation::Enable);
        assert_eq!(raised(&mut bench), wanted);
    }
}

#[test]
fn the_valve_of_all_the_pantographs_lets_the_air_to_them() {
    let mut bench = supplied(&electric().set("Cntrl", "PantEPValveStart", "Manual"));
    operate(&mut bench, End::Rear, Operation::Enable);
    assert_eq!(raised(&mut bench), [false, false]);
    let air = |bench: &mut Bench, operation| {
        let done = bench.turn(|turn| operate_pantographs_valve(turn, operation, Scope::Local));
        assert_eq!(done, Ok(true));
        bench.turn(|turn| pantographs_check(turn, STEP));
    };
    air(&mut bench, Operation::Enable);
    assert_eq!(raised(&mut bench), [false, true]);
    air(&mut bench, Operation::Disable);
    assert_eq!(raised(&mut bench), [false, false]);
}

#[test]
fn pantographs_behind_the_line_breaker_drop_as_it_opens() {
    let mut bench = supplied(&electric().set("Cntrl", "PantRequiresMain", "Yes"));
    operate(&mut bench, End::Rear, Operation::Enable);
    assert_eq!(raised(&mut bench), [false, false]);
    bench.state().traction.main.line_breaker.closed = true;
    wait(&mut bench, STEP, pantographs_check);
    assert_eq!(raised(&mut bench), [false, true]);
    bench.state().traction.main.line_breaker.closed = false;
    wait(&mut bench, STEP, pantographs_check);
    assert_eq!(raised(&mut bench), [false, false]);
}

#[test]
fn the_small_compressor_fills_the_pantographs_until_the_switch_stops_it() {
    let mut bench = supplied(&electric());
    bench.state().electrics.pantograph_air.connected_to_main = false;
    wait(&mut bench, 1.0, update_pantograph_volume);
    let air = &bench.state().electrics.pantograph_air;
    // it leaks: 0.0003 a second, times half the pressure over 2 bar
    assert_near(air.volume, 0.48 - 0.000_3 * 0.5 * 3.8, 1e-5);
    assert_near(air.pressure, 10.0 * air.volume - 1.0, 1e-4);
    assert!(!air.pressure_switch);
    bench.state().electrics.pantograph_air.compressor_running = true;
    let mut seconds = 0.0;
    while bench.state().electrics.pantograph_air.compressor_running && seconds < 300.0 {
        wait(&mut bench, 0.1, update_pantograph_volume);
        seconds += 0.1;
    }
    let air = &bench.state().electrics.pantograph_air;
    assert_near(air.pressure, 4.8, 0.001);
    assert!(air.pressure_switch);
    assert!(seconds > 10.0 && seconds < 300.0, "{seconds}");
    // it needs the low voltage
    set_supply(&mut bench.state().electrics.low_voltage, 0.0, false);
    bench.state().electrics.pantograph_air.compressor_running = true;
    wait(&mut bench, STEP, update_pantograph_volume);
    assert!(!bench.state().electrics.pantograph_air.compressor_running);
}

#[test]
fn the_cock_gives_the_pantographs_the_air_of_the_main_pipe() {
    let mut bench = supplied(&electric());
    bench.state().air.main_pipe.pressure = 7.5;
    wait(&mut bench, STEP, update_pantograph_volume);
    let air = &bench.state().electrics.pantograph_air;
    // no more than they stand, and it is kept as the cock is closed
    assert_eq!(air.pressure, 5.0);
    assert_near(air.volume, 0.6, 1e-5);
    // a valve which turns by itself takes it only while there is more
    let mut bench = supplied(&electric().set("Cntrl", "PantAutoValve", "Yes"));
    bench.state().electrics.pantograph_air.connected_to_main = false;
    bench.state().air.main_pipe.pressure = 4.5;
    wait(&mut bench, 2.0 * STEP, update_pantograph_volume);
    assert_near(bench.state().electrics.pantograph_air.pressure, 4.5, 1e-3);
    bench.state().air.main_pipe.pressure = 1.0;
    wait(&mut bench, 1.0, update_pantograph_volume);
    // but for the leak
    assert_near(
        bench.state().electrics.pantograph_air.pressure,
        4.5 - 10.0 * 0.000_3 * 2.25,
        1e-4,
    );
    // the gauge of a vehicle without pantographs shows the control reservoir
    let mut bench = Bench::new(&carriage(), 0);
    bench.state().air.brakes.control_reservoir_pressure = 4.3;
    wait(&mut bench, STEP, update_pantograph_volume);
    assert_eq!(bench.state().electrics.pantograph_air.pressure, 4.3);
}

#[test]
fn too_little_air_in_the_pantographs_opens_the_line_breaker_once() {
    for unit in [false, true] {
        let definition = if unit {
            electric().set("Param", "Type", "ezt")
        } else {
            electric()
        };
        let mut bench = supplied(&definition);
        assert!(close(&mut bench));
        let electrics = &mut bench.state().electrics;
        electrics.converter.allowed = true;
        electrics.pantograph_air.pressure = 3.4;
        // not armed yet: the vehicle only stands there
        bench.turn(pantograph_air::pantograph_pressure_switch_check);
        assert!(closed(&mut bench));
        bench.state().electrics.pantograph_air.pressure_switch = true;
        bench.turn(pantograph_air::pantograph_pressure_switch_check);
        // a multiple unit has its converters switched off instead, and its lock is set
        assert_eq!(closed(&mut bench), unit);
        let electrics = &bench.state().electrics;
        assert_eq!(electrics.converter.allowed, !unit);
        assert_eq!(electrics.pantograph_air.pressure_lock, unit);
        assert!(!electrics.pantograph_air.pressure_switch);
        // the air back, the lock lets go
        bench.state().electrics.pantograph_air.pressure = 4.6;
        bench.turn(pantograph_air::pantograph_pressure_switch_check);
        let air = &bench.state().electrics.pantograph_air;
        assert!(air.pressure_switch && !air.pressure_lock);
    }
}
