// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_oil_pump.cpp, tests/unit/test_pumps.cpp, tests/unit/test_engine_shutdown.cpp
//! The start and the stop of an engine, its pumps, its fuel and its revolutions by the ramp.

use super::bench::{Bench, CAB_VEHICLE, DIESEL_ELECTRIC, DIESEL_SHUNTER, Fiz, SM31_BOOK, WAGON, near};
use crate::commands::VehicleCommand;
use crate::diesel::{pumps, revolutions, rows};
use crate::types::Scope;

const SCOPE: Scope = Scope::Local;

/// The vehicle of the tests of the cab, with a way of starting its oil pump and its battery on.
fn oil_vehicle(start: &str) -> Bench {
    let mut bench = Bench::new(&Fiz::of(CAB_VEHICLE).set("Cntrl", "OilStart", start), 0.0);
    bench.state_mut().electrics.low_voltage.power_24v = true;
    bench
}

/// The oil pump as a step of the engine checks it: whether it works after it.
fn oil_pump(bench: &mut Bench) -> bool {
    bench.turn(|turn| {
        let own = turn.own();
        pumps::check_oil_pump(own.definition, own.state, 0.01);
        own.state.diesel.oil_pump.active
    })
}

#[test]
fn the_oil_pump_works_before_the_start_and_stops_once_the_engine_runs() {
    let mut bench = oil_vehicle("Manual");
    assert!(!oil_pump(&mut bench));
    bench.state_mut().diesel.oil_pump.enabled = true;
    assert!(oil_pump(&mut bench));
    bench.state_mut().traction.main.line_breaker.closed = true;
    assert!(!oil_pump(&mut bench));
}

#[test]
fn the_oil_pump_started_with_the_engine_goes_on_until_it_runs() {
    let mut bench = oil_vehicle("Automatic");
    assert!(!oil_pump(&mut bench));
    bench.state_mut().diesel.engine.startup_requested = true;
    assert!(oil_pump(&mut bench));
    // the start done, the pump keeps working
    bench.state_mut().diesel.engine.startup_requested = false;
    assert!(oil_pump(&mut bench));
    bench.state_mut().traction.main.line_breaker.closed = true;
    assert!(!oil_pump(&mut bench));
}

#[test]
fn without_power_the_oil_pump_stays_off() {
    let mut bench = oil_vehicle("Manual");
    bench.state_mut().electrics.low_voltage.power_24v = false;
    bench.state_mut().electrics.low_voltage.power_110v = false;
    bench.state_mut().diesel.oil_pump.enabled = true;
    assert!(!oil_pump(&mut bench));
}

#[test]
fn the_oil_pump_makes_its_pressure_slowly_and_loses_it_at_half_the_speed() {
    let mut bench = oil_vehicle("Manual");
    bench.state_mut().diesel.oil_pump.enabled = true;
    for _ in 0..100 {
        oil_pump(&mut bench);
    }
    // 0.035 MPa/s
    near(f64::from(bench.state().diesel.oil_pump.pressure), 0.035, 1e-4);
    for _ in 0..2000 {
        oil_pump(&mut bench);
    }
    // the least pressure, 0.15 without one in the definition, and a margin to start the engine
    near(f64::from(bench.state().diesel.oil_pump.pressure), 0.25, 1e-6);
    bench.state_mut().diesel.oil_pump.disabled = true;
    for _ in 0..100 {
        oil_pump(&mut bench);
    }
    near(
        f64::from(bench.state().diesel.oil_pump.pressure),
        0.25 - 0.0175,
        1e-4,
    );
}

/// What the joint switch of the pumps of the fuel and of the oil does when it is pressed.
fn press_joint_switch(bench: &mut Bench) {
    let diesel = &bench.state().diesel;
    let starts = &bench.definition().fiz.control.starts;
    let manual = |start| start != rsz_vehicle_def::fiz::Start::Automatic;
    let enabled = (!manual(starts.fuel_pump) || diesel.fuel_pump.enabled)
        && (!manual(starts.oil_pump) || diesel.oil_pump.enabled);
    let (on, off) = (!enabled, enabled);
    for command in [
        VehicleCommand::FuelPumpSwitch { on, scope: SCOPE },
        VehicleCommand::FuelPumpSwitchOff {
            on: off,
            scope: SCOPE,
        },
        VehicleCommand::OilPumpSwitch { on, scope: SCOPE },
        VehicleCommand::OilPumpSwitchOff {
            on: off,
            scope: SCOPE,
        },
    ] {
        bench.command(command);
    }
}

#[test]
fn the_joint_switch_works_the_pumps_which_do_not_start_by_themselves() {
    let pumps = |fuel: &str, oil: &str| {
        Bench::new(
            &Fiz::of(WAGON)
                .set("Cntrl", "FuelStart", fuel)
                .set("Cntrl", "OilStart", oil),
            0.0,
        )
    };
    let enabled = |bench: &Bench| {
        let diesel = &bench.state().diesel;
        (diesel.fuel_pump.enabled, diesel.oil_pump.enabled)
    };
    let mut both = pumps("Manual", "Manual");
    press_joint_switch(&mut both);
    assert_eq!(enabled(&both), (true, true));
    press_joint_switch(&mut both);
    assert_eq!(enabled(&both), (false, false));

    let mut one = pumps("Manual", "Automatic");
    press_joint_switch(&mut one);
    assert_eq!(enabled(&one), (true, false));
    press_joint_switch(&mut one);
    assert_eq!(enabled(&one), (false, false));

    // one on and the other off: both on
    let mut other = pumps("Manual", "Manual");
    assert!(other.command(VehicleCommand::FuelPumpSwitch {
        on: true,
        scope: SCOPE
    }));
    press_joint_switch(&mut other);
    assert_eq!(enabled(&other), (true, true));
}

#[test]
fn a_water_heater_works_with_water_flowing_only_or_burns_out() {
    let mut bench = Bench::new(
        &Fiz::of(SM31_BOOK).engine(&[("HeaterMinTemperature", "47"), ("HeaterMaxTemperature", "57")]),
        0.0,
    );
    let check = |bench: &mut Bench, water: f32| {
        bench.turn(|turn| {
            let own = turn.own();
            own.state.diesel.heat.gauge = water;
            pumps::check_water_pump(own.definition, own.state);
            pumps::check_water_heater(own.definition, own.state);
            own.state.diesel.water_heater.active
        })
    };
    let state = bench.state_mut();
    state.electrics.low_voltage.power_24v = true;
    state.diesel.water_pump_breaker = true;
    state.diesel.water_pump.enabled = true;
    state.diesel.water_heater.enabled = true;
    state.diesel.water_heater.breaker = true;
    assert!(!check(&mut bench, 50.0), "warm enough not to start");
    assert!(check(&mut bench, 40.0));
    assert!(
        check(&mut bench, 50.0),
        "it goes on up to its highest temperature"
    );
    assert!(!check(&mut bench, 58.0));
    assert!(!bench.state().diesel.water_heater.damaged);
    // without the pump the water stands
    bench.state_mut().diesel.water_pump_breaker = false;
    check(&mut bench, 40.0);
    assert!(bench.state().diesel.water_heater.damaged);
    bench.state_mut().diesel.water_pump_breaker = true;
    assert!(!check(&mut bench, 40.0));
}

/// The shunter with its engine started from the cab and idling.
fn running_shunter() -> Bench {
    let mut bench = Bench::new(&Fiz::of(DIESEL_SHUNTER), 0.0);
    bench.command(VehicleCommand::CabActivisation { enforce: false });
    bench.command(VehicleCommand::BatterySwitch {
        on: true,
        scope: Scope::Consist,
    });
    bench.command(VehicleCommand::OilPumpSwitch {
        on: true,
        scope: Scope::Consist,
    });
    bench.rig.run(20.0); // the pressure of the oil builds up
    bench.main_switch(true);
    bench.rig.run(15.0);
    bench
}

fn is_idling(bench: &Bench) -> bool {
    let least = bench.definition().fiz.diesel.min_revolutions;
    bench.is_running() && bench.state().traction.revolutions > 0.9 * least
}

#[test]
fn a_shunter_starts_with_the_button_and_its_pump_ignores_the_switches() {
    let mut bench = running_shunter();
    assert!(is_idling(&bench));
    assert!(bench.state().diesel.fuel_pump.active);
    assert!(!bench.command(VehicleCommand::FuelPumpSwitchOff {
        on: true,
        scope: SCOPE
    }));
    bench.rig.run(10.0);
    assert!(is_idling(&bench));
    // the converter run by the engine keeps feeding the fuel pump
    bench.command(VehicleCommand::BatterySwitch {
        on: false,
        scope: Scope::Consist,
    });
    bench.rig.run(10.0);
    assert!(bench.state().electrics.low_voltage.power_110v);
    assert!(is_idling(&bench));
}

#[test]
fn a_shunter_stopped_stays_stopped_and_starts_again() {
    let mut bench = running_shunter();
    assert!(bench.main_switch(false));
    bench.rig.run(20.0);
    assert!(!bench.is_running());
    assert!(!bench.state().diesel.fuel_pump.active);
    assert_eq!(bench.state().traction.revolutions, 0.0);
    bench.main_switch(true);
    bench.rig.run(15.0);
    assert!(is_idling(&bench));
}

#[test]
fn an_engine_stopped_before_the_pressure_of_the_oil_is_up_does_not_start() {
    for stopped in [false, true] {
        // the oil pump runs from the start of the engine on, and takes a while to the least pressure
        let fiz = Fiz::of(DIESEL_SHUNTER).set("Cntrl", "OilStart", "Automatic");
        let mut bench = Bench::new(&fiz, 0.0);
        bench.command(VehicleCommand::CabActivisation { enforce: false });
        bench.command(VehicleCommand::BatterySwitch {
            on: true,
            scope: Scope::Consist,
        });
        bench.rig.run(20.0);
        assert!(bench.main_switch(true));
        bench.rig.run(1.0);
        assert!(bench.state().diesel.engine.startup_requested && !bench.is_running());
        assert!(bench.state().diesel.oil_pump.active);
        if stopped {
            // the cab takes the answer for the engine stopped
            assert!(bench.main_switch(false));
            assert!(!bench.state().diesel.engine.startup_requested);
            bench.rig.run(1.0);
            assert!(!bench.state().diesel.oil_pump.active);
        }
        bench.rig.run(40.0);
        assert_eq!(bench.is_running(), !stopped);
        if stopped {
            // and it starts as usual the next time
            assert!(bench.main_switch(true));
            bench.rig.run(40.0);
            assert!(is_idling(&bench));
        }
    }
}

#[test]
fn an_engine_does_not_start_without_oil_fuel_or_with_a_fault() {
    let start = |spoil: &dyn Fn(&mut Bench)| {
        let mut bench = Bench::new(&Fiz::of(SM31_BOOK), 0.0);
        bench.prepare();
        bench.drive(20);
        spoil(&mut bench);
        bench.main_switch(true);
        bench.drive(5);
        (bench.is_running(), bench.state().diesel.engine.startup_requested)
    };
    assert_eq!(start(&|_| {}), (true, false));
    // one start is tried for a press of the button
    assert_eq!(
        start(&|bench| {
            bench.command(VehicleCommand::FuelPumpSwitchOff {
                on: true,
                scope: SCOPE,
            });
            bench.drive(1);
        }),
        (false, false)
    );
    assert_eq!(
        start(&|bench| {
            bench.command(VehicleCommand::OilPumpSwitchOff {
                on: true,
                scope: SCOPE,
            });
            bench.drive(20);
        }),
        (false, false)
    );
    assert_eq!(
        start(&|bench| {
            bench.command(VehicleCommand::DieselHeatSet { value: 5.0 });
            bench.drive(1);
        }),
        (false, false)
    );
}

#[test]
fn an_engine_without_its_fuel_pump_stops_at_once() {
    let mut bench = Bench::started(&Fiz::of(DIESEL_ELECTRIC), 0.0);
    near(bench.rpm(), 696.0, 1e-6);
    bench.command(VehicleCommand::FuelPumpSwitchOff {
        on: true,
        scope: SCOPE,
    });
    bench.rig.run(0.1);
    assert!(!bench.is_running());
    bench.rig.run(30.0);
    assert_eq!(bench.rpm(), 0.0);
}

#[test]
fn an_engine_fires_once_the_starter_has_turned_it_for_its_time() {
    let mut bench = Bench::new(&Fiz::of(SM31_BOOK).set("Engine", "SmokeDelay", 3), 0.0);
    bench.prepare();
    bench.drive(20);
    bench.main_switch(true);
    while !bench.is_running() {
        bench.step();
    }
    near(bench.state().diesel.engine.firing_countdown, 3.0, 0.01);
    bench.rig.run(1.0);
    near(bench.state().diesel.engine.firing_countdown, 2.0, 0.01);
    // stopped meanwhile it starts over
    bench.main_switch(false);
    bench.rig.run(0.05);
    assert_eq!(bench.state().diesel.engine.firing_countdown, 0.0);
}

#[test]
fn the_revolutions_go_to_their_target_at_the_speed_of_the_definition() {
    let bench = Bench::new(
        &Fiz::of(SM31_BOOK).engine(&[("AIM", "0.8"), ("RPMDecRate", "2")]),
        0.0,
    );
    let ramp = |from, to, dt| revolutions::ramp(bench.definition(), from, to, dt);
    near(ramp(10.0, 20.0, 0.1), 10.125, 1e-12);
    near(ramp(10.0, 5.0, 0.1), 9.75, 1e-12);
    // never past it, and at it when it is near enough
    assert_eq!(ramp(10.0, 10.05, 0.1), 10.05);
    assert_eq!(ramp(10.0, 9.9995, 0.0001), 9.9995);
    assert_eq!(ramp(0.05, 0.0, 0.1), 0.0);
}

#[test]
fn the_heating_of_the_train_raises_the_idling_revolutions_while_it_is_on() {
    let fiz = Fiz::of(DIESEL_ELECTRIC).set("Engine", "HeatingRPM", 1000);
    let mut bench = Bench::new(&fiz, 0.0);
    let raised = |bench: &Bench| revolutions::heating_revolutions(bench.definition(), bench.state());
    bench.state_mut().electrics.heating.allowed = true;
    // no power of it in the definition: it raises nothing
    assert_eq!(raised(&bench), 0.0);
    let mut definition = bench.definition().clone();
    definition.fiz.heating.power = 300.0;
    let mut state = bench.state().clone();
    assert_eq!(revolutions::heating_revolutions(&definition, &state), 1000.0);
    // no more than the engine can
    definition.fiz.heating.engine_rpm = 5000.0;
    assert_eq!(revolutions::heating_revolutions(&definition, &state), 1500.0);
    state.electrics.heating.allowed = false;
    assert_eq!(revolutions::heating_revolutions(&definition, &state), 0.0);
}

#[test]
fn the_range_of_the_revolutions_is_that_of_the_positions() {
    let mut bench = Bench::new(&Fiz::of(DIESEL_ELECTRIC), 0.0);
    let (definition, state) = (bench.definition(), bench.state());
    assert_eq!(rows::engine_idle_rpm(definition, state), 696.0);
    assert_eq!(rows::engine_max_rpm(definition, state), 1500.0);
    bench.state_mut().traction.revolutions = 12.5;
    near(
        rows::engine_rpm_ratio(bench.definition(), bench.state()),
        0.5,
        1e-12,
    );
    // of no vehicle without a diesel
    let wagon = Bench::new(&Fiz::of(WAGON), 0.0);
    assert_eq!(rows::engine_rpm_ratio(wagon.definition(), wagon.state()), 1.0);
    assert_eq!(rows::engine_idle_rpm(wagon.definition(), wagon.state()), f64::MAX);
}

#[test]
fn an_engine_idling_burns_the_fuel_of_the_definition() {
    let plain = Fiz::of(SM31_BOOK).build();
    assert_eq!(plain.fiz.diesel.specific_fuel_consumption, 210.0);
    assert_eq!(plain.fiz.diesel.idle_fuel_consumption, 12.0);
    let mut bench = Bench::started(
        &super::bench::sm31_regulated().engine(&[("FuelSFC", "225"), ("FuelIdle", "14.5")]),
        0.0,
    );
    let before = bench.state().diesel.engine.fuel_used;
    bench.drive(120);
    let burnt = (bench.state().diesel.engine.fuel_used - before) * 0.85;
    // 14.5 kg in an hour, as the book has it
    near(burnt * 30.0, 14.5, 0.5 / 14.5);
    near(bench.state().diesel.engine.fuel_flow, 14.5 / 0.85, 0.01);
}
