// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_sm31.cpp, tests/unit/test_diesel.cpp
//! The temperatures of the engine: the fans by the thermostats of the two water circuits, the fluids too cold and too hot,
//! and what they keep from starting.

use super::bench::{Bench, DIESEL_ELECTRIC, Fiz, SM31_BOOK, STEP, near};
use crate::commands::VehicleCommand;
use crate::settings::Settings;
use crate::types::CoolingSwitchKind;

/// The primary and the auxiliary circuit at these temperatures, then a step: the share of its full revolutions the fan of
/// each aims at.
fn fan_shares(bench: &mut Bench, primary: f32, auxiliary: f32) -> (f64, f64) {
    let heat = &mut bench.state_mut().diesel.heat;
    heat.water_temperature = primary;
    heat.radiator_temperature = primary;
    heat.gauge = primary;
    heat.auxiliary_water_temperature = auxiliary;
    heat.auxiliary_radiator_temperature = auxiliary;
    heat.auxiliary_gauge = auxiliary;
    bench.rig.run(STEP);
    let full = bench.rpm() * bench.definition().fiz.diesel.heat.fan_speed;
    let heat = &bench.state().diesel.heat;
    (
        f64::from(heat.fan_target) / full,
        f64::from(heat.auxiliary_fan_target) / full,
    )
}

#[test]
fn without_the_new_keys_each_circuit_has_its_fan_and_8_degrees_of_hysteresis() {
    let mut bench = Bench::started(&Fiz::of(SM31_BOOK), 0.0);
    let mut check = |primary, auxiliary, first: f64, second: f64| {
        let shares = fan_shares(&mut bench, primary, auxiliary);
        near(shares.0, first, 1e-5);
        near(shares.1, second, 1e-5);
    };
    // on at 85 and 65 degrees
    check(84.0, 50.0, 0.0, 0.0);
    check(90.0, 50.0, 1.0, 0.0);
    check(78.0, 66.0, 1.0, 1.0);
    check(76.0, 58.0, 0.0, 1.0);
    check(84.0, 56.0, 0.0, 0.0);
}

#[test]
fn one_fan_of_four_blade_angles_by_the_two_thermostats_with_the_hysteresis_of_the_book() {
    let fiz = Fiz::of(SM31_BOOK).engine(&[
        ("CoolingFanStages", "4"),
        ("WaterCoolingOffTemperature", "75"),
        ("WaterAuxCoolingOffTemperature", "54"),
    ]);
    let mut bench = Bench::started(&fiz, 0.0);
    // the angles of the book (p. 38): I, the primary circuit warm, 44 700 m3/h; II, the auxiliary one, 55 000; III, both,
    // 99 700. Both thermostats hold on above their points of switching off
    for (primary, auxiliary, share) in [
        (70.0, 50.0, 0.0),
        (70.0, 66.0, 55_000.0 / 99_700.0),
        (86.0, 66.0, 1.0),
        (76.0, 55.0, 1.0),
        (76.0, 53.0, 44_700.0 / 99_700.0),
        (74.0, 53.0, 0.0),
    ] {
        let shares = fan_shares(&mut bench, primary, auxiliary);
        near(shares.0, share, 1e-5);
        near(shares.1, share, 1e-5);
    }
}

#[test]
fn the_fans_come_up_to_their_speed_and_take_the_heat_away() {
    let fiz = Fiz::of(SM31_BOOK);
    let warm_for = |cooling: bool| {
        let mut bench = Bench::started(&fiz, 0.0);
        bench.command(VehicleCommand::DieselHeatSet { value: 80.0 });
        bench.state_mut().diesel.heat.cooling = cooling;
        bench.drive(120);
        bench.state().diesel.heat.clone()
    };
    let (still, blown) = (warm_for(false), warm_for(true));
    assert!(!still.shutters && blown.shutters && blown.auxiliary_shutters);
    assert_eq!(still.fan, 0.0);
    assert!(blown.fan > 0.0 && blown.auxiliary_fan > 0.0);
    assert!(blown.water_temperature < still.water_temperature - 3.0);
    assert!(blown.auxiliary_water_temperature < still.auxiliary_water_temperature - 3.0);
}

#[test]
fn an_engine_warms_itself_and_its_oil_and_cools_down_once_stopped() {
    let mut bench = Bench::started(&Fiz::of(SM31_BOOK), 0.0);
    bench.command(VehicleCommand::DieselHeatSet { value: 20.0 });
    let before = bench.state().diesel.heat.clone();
    bench.drive(300);
    let running = bench.state().diesel.heat.clone();
    assert!(running.engine_temperature > before.engine_temperature + 3.0);
    assert!(running.oil_temperature > before.oil_temperature);
    assert!(running.water_temperature > before.water_temperature);
    assert_eq!(running.ambient, bench.rig.fleet.settings().air_temperature);
    bench.main_switch(false);
    bench.command(VehicleCommand::DieselHeatSet { value: 60.0 });
    bench.drive(300);
    let stopped = &bench.state().diesel.heat;
    assert!(stopped.engine_temperature < 60.0 && stopped.water_temperature < 60.0);
}

#[test]
fn a_fluid_too_cold_or_too_hot_keeps_the_engine_from_starting() {
    let fiz = Fiz::of(DIESEL_ELECTRIC).engine(&[
        ("WaterMinTemperature", "40"),
        ("WaterMaxTemperature", "95"),
        ("OilMaxTemperature", "90"),
    ]);
    let start_at = |value: f32| {
        let mut bench = Bench::new(&fiz, 0.0);
        bench.command(VehicleCommand::DieselHeatSet { value });
        // without the heater, which would help the cold one
        bench.prepare();
        bench.drive(5);
        bench.main_switch(true);
        bench.drive(1);
        (bench.is_running(), bench.state().diesel.heat.clone())
    };
    let (runs, cold) = start_at(10.0);
    assert!(!runs && cold.fault && cold.water.cold && !cold.water.hot);
    let (runs, warm) = start_at(60.0);
    assert!(runs && !warm.fault);
    let (runs, hot) = start_at(97.0);
    assert!(!runs && hot.fault && hot.water.hot && hot.oil.hot);
}

#[test]
fn a_running_engine_may_cool_5_degrees_more_and_a_hot_one_has_to_cool_8() {
    let fiz = Fiz::of(DIESEL_ELECTRIC).engine(&[
        ("WaterMinTemperature", "40"),
        ("WaterMaxTemperature", "95"),
        ("EngineMaxTemperature", "100"),
    ]);
    let mut bench = Bench::started(&fiz, 0.0);
    let mut at = |value: f32| {
        bench.command(VehicleCommand::DieselHeatSet { value });
        bench.rig.run(STEP);
        let heat = &bench.state().diesel.heat;
        (heat.water.cold, heat.water.hot, heat.engine_is_hot, heat.fault)
    };
    assert_eq!(at(60.0), (false, false, false, false));
    assert_eq!(at(36.0), (false, false, false, false));
    assert_eq!(at(34.0), (true, false, false, true));
    assert_eq!(at(96.0), (false, true, false, true));
    assert_eq!(at(101.0), (false, true, true, true));
    // both have been over their limits
    assert_eq!(at(93.0), (false, true, true, true));
    assert_eq!(at(88.0), (false, true, false, true));
    assert_eq!(at(86.0), (false, false, false, false));
}

#[test]
fn the_water_heater_warms_both_circuits_through_the_cock_between_them() {
    let fiz = Fiz::of(SM31_BOOK);
    let warmed = |linked: bool| {
        let settings = Settings {
            air_temperature: -10.0,
            ..Settings::default()
        };
        let mut bench = Bench::with(settings, &fiz, 0.0);
        bench.command(VehicleCommand::DieselHeatSet { value: -10.0 });
        bench.prepare();
        bench.water_heater();
        bench.state_mut().diesel.water_circuits_link = linked;
        bench.drive(600);
        assert!(bench.state().diesel.water_heater.active);
        let heat = &bench.state().diesel.heat;
        (heat.gauge, heat.auxiliary_gauge)
    };
    let (apart, joined) = (warmed(false), warmed(true));
    assert!(apart.0 > 0.0, "{apart:?}");
    assert!(joined.1 > apart.1 + 5.0, "{joined:?} and {apart:?}");
    // the large circuit doesn't feel it, as in the original
    assert_eq!(joined.0, apart.0);
}

#[test]
fn only_a_heat_balance_has_switches_of_the_cooling() {
    let mut bench = Bench::new(&Fiz::of(SM31_BOOK), 0.0);
    assert!(!bench.command(VehicleCommand::CoolingSwitch {
        which: CoolingSwitchKind::Automatic,
        on: false,
    }));
    assert!(bench.state().diesel.cooling_switches.automatic);
}
