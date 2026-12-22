// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_steam_detailed.cpp
//! The cases of the C++ with their numbers and tolerances. The figures of the engine and of the boiler come from the Python
//! model of the Pt31 which the C++ is a port of.

mod common;

use std::f64::consts::PI;

use common::*;
use rsz_steam::*;

/// The mean figures of one revolution of the engine on steam of a given state.
#[derive(Default)]
struct Revolution {
    torque: f64,
    regulator_flow: f64,
    indicated_power: f64,
    chest_pressure: f64,
}

fn run_engine(speed: f64, reverser: f64) -> Revolution {
    const STEPS: u32 = 24;
    const REVOLUTIONS: u32 = 3;
    let mut engine = new_engine();
    engine.warm_up(505.0);
    engine.fill_chests(14.5e5, 620.0);
    let omega = speed / 3.6 / (data().wheel_diameter / 2.0);
    let period = 2.0 * PI / omega.abs();
    let input = on_steam(
        15.72325e5,
        640.0,
        if reverser != 0.0 { 1.0 } else { 0.0 },
        reverser,
    );
    let mut mean = Revolution::default();
    for _ in 0..REVOLUTIONS {
        mean = Revolution::default();
        for _ in 0..STEPS {
            let output = engine.step(period / f64::from(STEPS), omega, &input);
            mean.torque += output.torque / f64::from(STEPS);
            mean.regulator_flow += output.regulator_flow / f64::from(STEPS);
            mean.indicated_power += output.indicated_power / f64::from(STEPS);
            mean.chest_pressure = output.chest_pressure;
        }
    }
    mean
}

#[test]
fn the_saturation_line_agrees_with_if97() {
    let tables = tables();
    assert_close(tables.saturation_temperature(1.0e5), 372.756, 1.0e-4);
    assert_close(tables.saturation_temperature(10.0e5), 453.03, 1.0e-4);
    // and the other way round
    let back = tables.saturation_pressure(tables.saturation_temperature(15.0e5));
    assert_close(back, 15.0e5, 1.0e-5);
    let line = tables.saturation(10.0e5);
    assert_close(line.liquid_volume, 0.0011273, 1.0e-3);
    assert_close(line.vapour_volume, 0.19444, 1.0e-3);
    assert_close(line.vapour_enthalpy - line.liquid_enthalpy, 2.0153e6, 2.0e-3);
}

#[test]
fn superheating_lifts_the_volume_and_the_enthalpy() {
    let line = tables().saturation(14.0e5);
    let hot = tables().superheated_steam(14.0e5, line.temperature + 100.0);
    assert!(hot.volume > 1.15 * line.vapour_volume);
    assert!(hot.enthalpy > line.vapour_enthalpy + 1.9e5);
}

fn cutoffs(cutoff: f64) {
    let data = data();
    let gear = ValveGear::new(&data.valve_gear, &data.cylinders);
    let forward = valve_timing(&gear, weighshaft_for_cutoff(&gear, cutoff, true), TIMING_STEPS);
    // the front end of the cylinder is the one the cutoff is asked for
    assert!(forward.forward);
    assert_close(forward.cutoff[0].unwrap(), cutoff, 0.005);
    assert!((forward.cutoff[1].unwrap() - cutoff).abs() < 4.0);
    // the steam is let out before it is shut in again for the compression, and admitted just before the dead centre
    assert!(forward.release[0] > forward.compression[0]);
    assert!(forward.admission[0].unwrap() > 95.0);
    let backward = valve_timing(&gear, weighshaft_for_cutoff(&gear, cutoff, false), TIMING_STEPS);
    assert!(!backward.forward);
    assert_close(backward.cutoff[0].unwrap(), cutoff, 0.005);
}

#[test]
fn the_cutoff_asked_for_is_the_one_found_30() {
    cutoffs(30.0);
}

#[test]
fn the_cutoff_asked_for_is_the_one_found_50() {
    cutoffs(50.0);
}

#[test]
fn the_cutoff_asked_for_is_the_one_found_80() {
    cutoffs(80.0);
}

#[test]
fn marching_along_the_crank_gives_what_following_it_does() {
    let data = data();
    let gear = ValveGear::new(&data.valve_gear, &data.cylinders);
    let target = gear.follow(&mut GearSolution::default(), 4.0, -0.2);
    let mut last = GearSolution::default();
    let mut marched = ValvePosition::default();
    for step in 0..=400 {
        marched = gear.solve(&mut last, 4.0 * f64::from(step) / 400.0, -0.2);
    }
    assert_close(marched.valve, target.valve, 1.0e-6);
}

#[test]
fn the_engine_agrees_with_the_reference_at_60_kmh() {
    let mean = run_engine(60.0, 0.278);
    assert_close(mean.torque, 62352.7, 0.01);
    assert_close(mean.regulator_flow, 2.64389, 0.01);
    assert_close(mean.indicated_power, 1.228e6, 0.01);
    assert_close(mean.chest_pressure, 1.56126e6, 0.05);
}

#[test]
fn full_gear_at_a_crawl_gives_the_greatest_torque_and_reverse_gear_the_opposite_sign() {
    assert_close(run_engine(3.0, 1.0).torque, 175428.0, 0.01);
    assert_close(run_engine(-30.0, -0.5).torque, -118155.0, 0.01);
}

#[test]
fn with_the_regulator_shut_the_engine_brakes_the_wheels() {
    let idle = run_engine(50.0, 0.0);
    assert_eq!(idle.regulator_flow, 0.0);
    assert!(idle.torque < 0.0);
}

#[test]
fn the_boiler_agrees_with_the_steady_state_of_the_reference() {
    let data = data();
    let mut boiler = new_boiler();
    boiler.set_state(14.7124311480545 * BAR + data.ambient.pressure, 9.497719320178385);
    boiler.state.fuel_mass = 432.71918718087386;
    boiler.state.clinker_mass = 0.012287518053391552;
    boiler.state.air_flow = 4.554070177742238;
    boiler.state.superheater_temperature = 344.71654154353615 + KELVIN;
    let input = BoilerInput {
        regulator_flow: 2.2152576566626885,
        auxiliary_flow: 0.02,
        nozzle_flow: 2.209533762842864,
        nozzle_velocity: 247.0,
        nozzle_volume: 3.4,
        firing: 0.4477,
        ..BoilerInput::default()
    };
    // the reference point is the state after a step, so the figures agree to a fraction of a per cent
    let output = boiler.step(1.0e-6, &input);
    let fire = &output.fire;
    assert_close(fire.burnt, 0.44767, 0.002);
    assert_close(fire.adiabatic_temperature - KELVIN, 1670.76, 0.002);
    assert_close(fire.firebox_exit_temperature - KELVIN, 1044.15, 0.005);
    assert_close(fire.smokebox_temperature - KELVIN, 317.42, 0.005);
    assert_close(fire.gas_flow, 5.44244, 0.002);
    assert_close(fire.fire_heat / 1.0e3, 10332.4, 0.005);
    assert_close(fire.excess_air, 1.44984, 0.002);
    assert_close(output.heat_to_water / 1.0e3, 8065.0, 0.005);
    assert_close(output.smokebox_vacuum, 756.3, 0.02);
    // at the working pressure the safety valves are blowing
    assert!(output.safety_valve_flow > 1.0);
}

fn boiler_at(gauge: f64, water: f64) -> Boiler {
    let mut boiler = new_boiler();
    boiler.set_state(gauge + data().ambient.pressure, water);
    boiler
}

fn normal_water() -> f64 {
    data().boiler.water_volume_normal
}

#[test]
fn the_boiler_keeps_its_mass_and_energy() {
    let mut boiler = boiler_at(10.0 * BAR, normal_water());
    let before = boiler.state.clone();
    // a second of taking a kilogram of steam out of a boiler with no feed
    let output = boiler.step(
        1.0,
        &BoilerInput {
            regulator_flow: 1.0,
            ..BoilerInput::default()
        },
    );
    assert_close(boiler.state.mass, before.mass - 1.0, 1.0e-6);
    assert!(boiler.state.pressure < before.pressure);
    // the heat of the fire comes in, the steam taken carries its enthalpy out, the lagging loses the rest
    assert_eq!(output.safety_valve_flow, 0.0);
    assert_eq!(output.blower_flow, 0.0);
    assert!(output.heat_lost > 0.0);
    let balance = before.energy + output.heat_to_water - output.enthalpy_taken - output.heat_lost;
    assert_close(boiler.state.energy, balance, 1.0e-12);
    // the steam leaves with some 2.78 MJ a kilogram at this pressure, so the boiler has that much less
    let taken = before.energy - boiler.state.energy + output.heat_to_water - output.heat_lost;
    assert_close(taken, 2.78e6, 0.01);
}

#[test]
fn the_feed_brings_its_mass_and_heat_and_none_under_the_pressure_the_injectors_need() {
    let input = BoilerInput {
        feed_flow: 4.0,
        ..BoilerInput::default()
    };
    let mut fed = boiler_at(10.0 * BAR, normal_water());
    assert!(fed.takes_feed());
    let before = fed.state.clone();
    let output = fed.step(1.0, &input);
    assert_close(fed.state.mass, before.mass + 4.0, 1.0e-9);
    // four kilograms of water at 12 degrees: some 50 kJ each over the freezing point
    let brought = fed.state.energy - before.energy - output.heat_to_water + output.heat_lost;
    assert_close(brought, 4.0 * 4186.0 * 12.0, 1.0e-6);
    // under 3 bar the injectors don't work: the boiler takes nothing of the feed it is given
    let mut low = boiler_at(2.0 * BAR, normal_water());
    assert!(!low.takes_feed());
    let mass = low.state.mass;
    low.step(1.0, &input);
    assert_close(low.state.mass, mass, 1.0e-12);
}

#[test]
fn the_safety_valves_open_at_the_working_pressure_and_shut_a_little_under_it() {
    let data = data();
    let mut valves = new_boiler();
    let mut blowing = |gauge: f64| {
        valves.set_state(gauge + data.ambient.pressure, normal_water());
        let flow = valves.step(1.0e-6, &BoilerInput::default()).safety_valve_flow;
        assert_eq!(flow > 0.0, valves.state.safety_valves_open);
        flow > 0.0
    };
    let working = data.boiler.working_pressure;
    let shut = working - data.boiler.safety_valve_blowdown;
    // under the working pressure they stay shut, at it they pop
    assert!(!blowing(working - 0.2e5));
    assert!(blowing(working + 0.05e5));
    // and go on blowing as the pressure falls, until it is under the working pressure by their blowdown
    assert!(blowing(shut + 0.1e5));
    assert!(!blowing(shut - 0.1e5));
    // shut, they stay shut on the way back up to the working pressure
    assert!(!blowing(shut + 0.1e5));
}

#[test]
fn the_blower_and_the_blowdown_take_nothing_without_a_pressure() {
    let working = data().boiler.working_pressure;
    // a boiler gone cold, under the pressure of the air: the blower blows no steam, the valve lets no water out
    let mut cold = new_boiler();
    cold.set_state(0.8 * BAR, normal_water());
    let mass = cold.state.mass;
    let none = cold.step(
        1.0,
        &BoilerInput {
            blower: 1.0,
            blowdown: 5.0,
            ..BoilerInput::default()
        },
    );
    assert_eq!(none.blower_flow, 0.0);
    assert_close(cold.state.mass, mass, 1.0e-12);
    // at the working pressure the blowdown is the flow asked for, at a quarter of it half of that
    let blown = |gauge: f64| {
        let mut boiler = boiler_at(gauge, normal_water());
        let mass = boiler.state.mass;
        boiler.step(
            1.0,
            &BoilerInput {
                blowdown: 5.0,
                ..BoilerInput::default()
            },
        );
        mass - boiler.state.mass
    };
    assert_close(
        blown(working - 0.1e5),
        5.0 * ((working - 0.1e5) / working).sqrt(),
        1.0e-6,
    );
    assert_close(blown(working / 4.0), 2.5, 1.0e-6);
    // the valve held open can't let out more water than the boiler holds
    let mut drained = boiler_at(10.0 * BAR, 0.5);
    for _ in 0..20 {
        drained.step(
            1.0,
            &BoilerInput {
                blowdown: 1.0e6,
                ..BoilerInput::default()
            },
        );
    }
    assert!(drained.state.mass > 0.0);
    assert!(drained.state.pressure.is_finite());
    assert!(drained.state.energy.is_finite());
}

#[test]
fn the_crown_bared_to_a_hot_fire_melts_the_plug_which_empties_the_boiler() {
    let data = data();
    let input = BoilerInput {
        nozzle_flow: 2.209533762842864,
        nozzle_velocity: 247.0,
        nozzle_volume: 3.4,
        ..BoilerInput::default()
    };
    // the fire of the steady state of the reference model
    let fired = |water: f64| {
        let mut boiler = boiler_at(12.0 * BAR, water);
        boiler.state.fuel_mass = 432.71918718087386;
        boiler.state.air_flow = 4.554070177742238;
        boiler.state.superheater_temperature = 344.71654154353615 + KELVIN;
        boiler.step(1.0e-3, &input);
        boiler
    };
    let mut bared = fired(data.boiler.water_volume_min - 0.2 * data.boiler.water_surface);
    assert!(bared.state.fusible_plug_melted);
    // melted, it lets the steam out, with nothing else taken
    let mass = bared.state.mass;
    bared.step(1.0, &input);
    assert!(bared.state.mass < mass - 0.1);
    // with the water over the crown the same fire leaves the plug whole
    assert!(!fired(normal_water()).state.fusible_plug_melted);
}

#[test]
fn the_cylinder_cocks_let_steam_out_only_when_open() {
    let cocks_flow = |open: bool| {
        let mut engine = new_engine();
        engine.warm_up(480.0);
        engine.fill_chests(9.0e5, 600.0);
        let input = EngineInput {
            cylinder_cocks: open,
            ..on_steam(10.0e5, 600.0, 0.3, 0.7)
        };
        (0..40)
            .map(|_| engine.step(0.05, 2.0, &input).cocks_flow)
            .sum::<f64>()
            / 40.0
    };
    assert!(cocks_flow(true) > 0.01);
    assert_eq!(cocks_flow(false), 0.0);
}

#[test]
fn the_air_sets_the_gauge_pressure_and_the_heat_lost() {
    let controls = Controls::default();
    let environment = Environment::default();
    let at_sea = new_locomotive().step(0.05, 0.0, &controls, &environment);
    let mut mountain = new_locomotive();
    mountain
        .set_ambient(Ambient {
            pressure: 0.8e5,
            temperature: 253.15,
        })
        .unwrap();
    let up_high = mountain.step(0.05, 0.0, &controls, &environment);
    // the same boiler shows the more on its gauge the thinner the air about it, by the difference of the two
    // (the tolerance of doctest is 1.0e-3 of the figure and one more)
    let difference = up_high.boiler_pressure - at_sea.boiler_pressure;
    assert!((difference - (1.01325e5 - 0.8e5) / BAR).abs() < 1.2e-3);
    assert!(up_high.lagging_loss > at_sea.lagging_loss);
}

#[test]
fn a_few_seconds_under_steam_keep_the_stores_and_the_pressure_sane() {
    let mut locomotive = new_locomotive();
    let controls = Controls {
        regulator: 0.5,
        reverser: 0.5,
        live_steam_injector: 1.0,
        firing: 0.4,
        ..Controls::default()
    };
    let water = locomotive.stores.water;
    let mut output = locomotive.step(0.05, 3.0, &controls, &Environment::default());
    for _ in 1..200 {
        output = locomotive.step(0.05, 3.0, &controls, &Environment::default());
    }
    assert!(output.rim_force.is_finite());
    assert!(output.boiler_pressure > 0.0 && output.boiler_pressure < 20.0);
    assert!(output.stores.water < water);
    assert!(output.locomotive_mass > 90000.0);
    assert!(output.tender_mass > 0.0);
}

#[test]
fn a_step_that_is_no_time_leaves_the_engine_as_it_was() {
    let mut engine = new_engine();
    engine.warm_up(505.0);
    engine.fill_chests(14.5e5, 620.0);
    let input = on_steam(15.72325e5, 640.0, 1.0, 0.6);
    for _ in 0..20 {
        engine.step(0.01, 8.0, &input);
    }
    let before = engine.state.clone();
    for bad in [0.0, -0.01, f64::NAN, f64::NEG_INFINITY] {
        let output = engine.step(bad, 8.0, &input);
        assert_eq!(output.torque, 0.0);
        assert_eq!(output.rim_force, 0.0);
        assert_eq!(output.regulator_flow, 0.0);
        assert_eq!(output.nozzle_velocity, 0.0);
        assert!(output.chest_pressure.is_finite());
    }
    // the wheels at a velocity that isn't a number: the same
    assert_eq!(engine.step(0.01, f64::NAN, &input).torque, 0.0);
    assert_eq!(engine.step(0.01, f64::INFINITY, &input).torque, 0.0);
    assert_eq!(engine.state, before);
    // and it goes on from there as if nothing happened
    assert!(engine.step(0.01, 8.0, &input).torque > 0.0);
    assert_ne!(engine.state.crank, before.crank);
}

#[test]
fn a_step_far_too_long_or_wheels_far_too_fast_are_cut() {
    let mut engine = new_engine();
    engine.warm_up(505.0);
    engine.fill_chests(14.5e5, 620.0);
    let input = on_steam(15.72325e5, 640.0, 0.3, 0.4);
    // an hour in one step: a second of it is taken, the same as a step of a second
    let mut other = engine.clone();
    let hour = engine.step(3600.0, 5.0, &input);
    let second = other.step(1.0, 5.0, &input);
    assert!(hour.torque.is_finite());
    assert_eq!(hour, second);
    assert_eq!(engine.state, other.state);
    let fast = engine.step(0.001, 1.0e9, &input);
    assert!(fast.torque.is_finite());
    assert!(fast.chest_pressure.is_finite());
}

#[test]
fn a_step_that_is_no_time_leaves_the_boiler_as_it_was() {
    let mut boiler = new_boiler();
    let input = BoilerInput {
        regulator_flow: 1.0,
        firing: 0.5,
        ..BoilerInput::default()
    };
    let first = boiler.step(0.5, &input);
    let before = boiler.state.clone();
    for bad in [0.0, -1.0, f64::NAN] {
        assert_eq!(boiler.step(bad, &input), first);
    }
    assert_eq!(boiler.state, before);
}

/// So many steps of 0.05 s, the last of which is given back.
fn run(
    locomotive: &mut Locomotive,
    steps: u32,
    omega: f64,
    controls: impl Fn(u32) -> Controls,
) -> LocomotiveOutput {
    (0..steps)
        .map(|step| locomotive.step(0.05, omega, &controls(step), &Environment::default()))
        .last()
        .unwrap()
}

#[test]
fn with_the_tender_empty_the_firing_puts_no_coal_on_the_grate() {
    let firing = Controls {
        regulator: 0.3,
        reverser: 0.5,
        firing: 0.4,
        ..Controls::default()
    };
    let idle = Controls {
        firing: 0.0,
        ..firing
    };
    // an empty tender with the fireman shovelling, and a full one with him standing by: the same fire
    let mut empty = new_locomotive();
    empty.stores.coal = 0.0;
    let with_none = run(&mut empty, 100, 3.0, |_| firing);
    let with_rest = run(&mut new_locomotive(), 100, 3.0, |_| idle);
    assert_eq!(with_none.stores.coal, 0.0);
    assert_eq!(with_none.fuel_on_grate, with_rest.fuel_on_grate);
    assert_eq!(with_none.boiler_pressure, with_rest.boiler_pressure);
    // the last of the coal: a kilogram in the tender is a kilogram on the grate, whatever the shovel asks for
    let mut last = new_locomotive();
    last.stores.coal = 1.0;
    let with_none = run(&mut last, 100, 3.0, |_| firing);
    // 0.4 kg/s for the 2.5 s the kilogram lasts
    let with_rest = run(&mut new_locomotive(), 100, 3.0, |step| {
        if step < 50 { firing } else { idle }
    });
    assert_eq!(with_none.stores.coal, 0.0);
    assert_close(with_none.fuel_on_grate, with_rest.fuel_on_grate, 1.0e-9);
    // taking coal off the grate back into the tender isn't firing
    let mut back = new_locomotive();
    let (grate, coal) = (back.boiler.state.fuel_mass, back.stores.coal);
    run(&mut back, 1, 0.0, |_| Controls { firing: -5.0, ..idle });
    assert_eq!(back.stores.coal, coal);
    assert!(back.boiler.state.fuel_mass <= grate);
}

#[test]
fn the_injectors_feed_what_the_tender_holds_and_what_the_boiler_takes() {
    let feeding = Controls {
        live_steam_injector: 1.0,
        ..Controls::default()
    };
    // an empty tender with the injector on, and a full one with it off: the same boiler
    let mut empty = new_locomotive();
    empty.stores.water = 0.0;
    let with_none = run(&mut empty, 40, 0.0, |_| feeding);
    let with_rest = run(&mut new_locomotive(), 40, 0.0, |_| Controls::default());
    assert_eq!(with_none.stores.water, 0.0);
    assert_eq!(with_none.feed_flow, 0.0);
    assert_eq!(with_none.water_mass, with_rest.water_mass);
    // the last of the water: two kilograms in the tender are two kilograms in the boiler
    let mut last = new_locomotive();
    last.stores.water = 2.0;
    let mut fed = 0.0;
    let mut mass = 0.0;
    for _ in 0..40 {
        let output = run(&mut last, 1, 0.0, |_| feeding);
        fed += output.feed_flow * 0.05;
        mass = output.water_mass;
    }
    assert_eq!(last.stores.water, 0.0);
    assert_close(fed, 2.0, 1.0e-9);
    // (the boiler fed runs a little cooler, so it also blows a little less off)
    assert_close(mass - with_rest.water_mass, 2.0, 0.05);
    // a boiler under the pressure the injectors need: the tender keeps its water, and no feeding is shown
    let mut low = new_locomotive();
    low.boiler
        .set_state(2.0 * BAR + data().ambient.pressure, normal_water());
    let (water, mass) = (low.stores.water, low.boiler.state.mass);
    assert_eq!(run(&mut low, 1, 0.0, |_| feeding).feed_flow, 0.0);
    assert_eq!(low.stores.water, water);
    assert_close(low.boiler.state.mass, mass, 1.0e-9);
}

#[test]
fn a_time_step_that_is_not_a_number_changes_nothing_and_gives_numbers() {
    let mut locomotive = new_locomotive();
    let environment = Environment::default();
    let controls = Controls {
        regulator: 0.5,
        reverser: 0.5,
        live_steam_injector: 1.0,
        firing: 0.4,
        sanding: true,
        ..Controls::default()
    };
    locomotive.step(0.05, 3.0, &controls, &environment);
    let before = locomotive.state();
    for bad in [0.0, -0.05, f64::NAN] {
        let output = locomotive.step(bad, 3.0, &controls, &environment);
        assert_eq!(output.rim_force, 0.0);
        assert!(output.rim_power.is_finite());
        assert!(output.boiler_pressure.is_finite());
    }
    assert_eq!(locomotive.state(), before);
    let output = locomotive.step(0.05, f64::NAN, &controls, &environment);
    assert!(output.rim_power.is_finite());
    // the step with the wheels at no number still took its time: the injector fed
    assert!(locomotive.stores.water < before.stores.water);
    assert!(locomotive.stores.coal < before.stores.coal);
    assert!(locomotive.stores.sand < before.stores.sand);
    assert!(locomotive.boiler.state.superheater_temperature.is_finite());
}
