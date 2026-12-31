// SPDX-License-Identifier: MPL-2.0
//! Nothing comes from nowhere: the mass and the energy of the steam, the coal and the water.

mod common;

use std::sync::Arc;

use common::*;
use rsz_steam::*;

/// The mass and the energy of all the steam in an engine, and the volume it fills.
fn contents(engine: &Engine) -> (f64, f64, f64) {
    let state = &engine.state;
    state
        .chambers
        .iter()
        .chain([&state.chest, &state.exhaust])
        .fold((0.0, 0.0, 0.0), |(mass, energy, volume), space| {
            (mass + space.mass, energy + space.energy, volume + space.volume)
        })
}

fn engine_balance(omega: f64, regulator: f64, reverser: f64) {
    let mut engine = new_engine();
    engine.warm_up(480.0);
    let input = on_steam(14.0e5, 610.0, regulator, reverser);
    let (mut mass, mut energy, mut volume) = contents(&engine);
    let mut through = 0.0;
    for _ in 0..200 {
        let o = engine.step(0.01, omega, &input);
        let (new_mass, new_energy, new_volume) = contents(&engine);
        let entered = (o.regulator_flow + o.snifting_flow) * 0.01;
        let left = o.nozzle_flow * 0.01;
        assert!(
            (new_mass - mass - (entered - left)).abs() < 1.0e-12,
            "{new_mass} after {mass}, {entered} in and {left} out"
        );
        // the indicated work is that against the atmosphere on the other side of the pistons
        let work = o.indicated_power * 0.01 + 1.01325e5 * (new_volume - volume);
        let gained =
            (o.regulator_flow * input.steam_enthalpy + o.snifting_flow * 2676.0e3 + o.superheater_heat
                - o.wall_heat
                - o.nozzle_enthalpy_flow)
                * 0.01
                - work;
        // the work is counted by the rate of the piston at the start of a substep, the volume by where it gets to
        let turnover = (o.regulator_flow + o.nozzle_flow + 0.1) * 3.0e6 * 0.01;
        assert!(
            (new_energy - energy - gained).abs() < 2.0e-3 * turnover,
            "{} J gained, {gained} J by the flows, {turnover} J turned over",
            new_energy - energy
        );
        (mass, energy, volume) = (new_mass, new_energy, new_volume);
        through += left;
    }
    assert!(through > 0.0);
}

#[test]
fn the_engine_keeps_its_steam_pulling() {
    engine_balance(8.0, 0.6, 0.7);
}

#[test]
fn the_engine_keeps_its_steam_at_speed() {
    engine_balance(28.0, 1.0, 0.25);
}

#[test]
fn the_engine_keeps_its_steam_drifting_backwards() {
    engine_balance(-15.0, 0.0, 0.5);
}

#[test]
fn the_water_and_the_coal_go_where_they_are_said_to() {
    let mut locomotive = new_locomotive();
    let before = locomotive.state();
    let controls = Controls {
        regulator: 0.5,
        reverser: 0.4,
        blower: 0.3,
        air_pump: 1.0,
        generator: true,
        train_heating: 0.05,
        live_steam_injector: 0.6,
        blowdown: 0.5,
        firing: 0.5,
        clinkering: 0.0,
        ..Controls::default()
    };
    const STEP: f64 = 0.02;
    let (mut steam, mut fed, mut burnt, mut heat, mut taken) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let mut pressure = before.boiler.pressure;
    for _ in 0..1000 {
        let o = locomotive.step(STEP, 10.0, &controls, &Environment::default());
        let used = o.regulator_flow + o.auxiliary_flow + o.safety_valve_flow;
        steam += used * STEP;
        let blown = 0.5 * ((pressure - 1.01325e5) / 14.71e5).sqrt();
        steam += blown * STEP;
        fed += o.feed_flow * STEP;
        burnt += o.burn_rate * STEP;
        heat += (o.evaporation_power - o.lagging_loss) * 1.0e3 * STEP;
        let last = &locomotive.boiler.state.last;
        // the blowdown takes the water as it was before the step
        taken +=
            used * last.enthalpy_taken * STEP + blown * tables().saturation(pressure).liquid_enthalpy * STEP;
        pressure = locomotive.boiler.state.pressure;
    }
    let after = locomotive.state();
    let feed_heat = fed * 4186.0 * 12.0;
    assert_close(after.boiler.mass, before.boiler.mass + fed - steam, 1.0e-9);
    assert_close(
        after.boiler.energy,
        before.boiler.energy + heat + feed_heat - taken,
        1.0e-9,
    );
    assert_close(before.stores.water - after.stores.water, fed, 1.0e-9);
    let shovelled = before.stores.coal - after.stores.coal;
    assert_close(shovelled, 0.5 * 20.0, 1.0e-9);
    assert_close(
        after.boiler.fuel_mass,
        before.boiler.fuel_mass + shovelled - burnt,
        1.0e-9,
    );
    assert!(steam > 10.0 && burnt > 1.0);
}

/// The heat of the coal is in the water, in the superheater and in the gases up the chimney.
#[test]
fn the_heat_of_the_fire_is_accounted_for() {
    for air in [1.0, 3.0, 6.0] {
        let mut boiler = new_boiler();
        boiler.state.fuel_mass = 430.0;
        let fire = boiler.fire(air, 0.0);
        let to_metal = fire.firebox_heat + fire.tube_heat + fire.flue_heat + fire.superheater_heat;
        // the heat capacity of the gases between the air outside and the smokebox
        let mean = 0.5 * (fire.smokebox_temperature + 288.15) - KELVIN;
        let up_the_chimney = fire.gas_flow * (1005.0 + 0.17 * mean) * (fire.smokebox_temperature - 288.15);
        assert_close(to_metal + up_the_chimney, fire.fire_heat, 0.02);
        // the most a boiler makes of its coal is some 85%
        assert!(to_metal / fire.fire_heat < 0.9 && to_metal / fire.fire_heat > 0.7);
    }
}

/// With the dampers shut hardly any gas flows, and what flows can't give more heat than the fire has made.
#[test]
fn a_fire_without_air_heats_no_more_than_it_burns() {
    let mut locomotive =
        Locomotive::new(Arc::new(Parameters::default()), Arc::new(SteamTables::new())).unwrap();
    for dampers in [1.0, 0.3, 0.1, 0.03, 0.0] {
        let controls = Controls {
            ashpan_dampers: dampers,
            ..Controls::default()
        };
        for _ in 0..120 {
            locomotive.step(0.5, 0.0, &controls, &Environment { relative_speed: 0.0 });
        }
        let last = &locomotive.boiler.state.last;
        let (given, made) = (last.heat_to_water, last.fire.fire_heat);
        assert!(
            (0.0..=made).contains(&given),
            "dampers {dampers}: {given} W of {made} W"
        );
    }
    // with the dampers shut the boiler loses more through its lagging than it is given, so it cools
    let last = &locomotive.boiler.state.last;
    assert!(last.heat_to_water < last.heat_lost, "{last:?}");
}
