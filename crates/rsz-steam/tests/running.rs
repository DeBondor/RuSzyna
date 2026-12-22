// SPDX-License-Identifier: MPL-2.0
//! The locomotive at work: raising steam, starting, running, and what goes wrong with the water.

mod common;

use std::f64::consts::{PI, TAU};

use common::*;
use rsz_steam::*;

const AIR: f64 = 1.01325e5;

/// The figures of `data/reference_states.txt`: the locomotive is put into the steady state and turned round six times, and
/// the means of the last turn are held against those of the reference.
#[test]
fn the_steady_states_of_the_reference_model_hold() {
    let data = data();
    for line in include_str!("data/reference_states.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
    {
        let r: Vec<f64> = line.split(' ').map(|value| value.parse().unwrap()).collect();
        let mut locomotive = new_locomotive();
        locomotive.boiler.set_state(r[2] * BAR + AIR, r[3]);
        let boiler = &mut locomotive.boiler.state;
        boiler.fuel_mass = r[4];
        boiler.clinker_mass = r[5];
        boiler.air_flow = r[6];
        boiler.superheater_temperature = r[7] + KELVIN;
        boiler.last.smokebox_vacuum = r[8];
        locomotive.engine.warm_up(500.0);
        locomotive.engine.fill_chests(r[9] * BAR + AIR, r[10] + KELVIN);
        let controls = Controls {
            regulator: 1.0,
            reverser: reverser_position(&data.valve_gear, locomotive.engine.mid_gear(), r[1]),
            generator: true,
            firing: r[11],
            ..Controls::default()
        };
        const STEPS: u32 = 24;
        let omega = r[0] / 3.6 / (data.wheel_diameter / 2.0);
        let environment = Environment {
            relative_speed: r[0] / 3.6,
        };
        let mut means = [0.0; 7];
        for _ in 0..6 {
            means = [0.0; 7];
            for _ in 0..STEPS {
                let o = locomotive.step(TAU / omega / f64::from(STEPS), omega, &controls, &environment);
                let figures = [
                    o.torque,
                    o.indicated_power,
                    o.friction_torque,
                    o.regulator_flow,
                    o.evaporation_power,
                    o.burn_rate,
                    o.smokebox_vacuum,
                ];
                for (mean, figure) in means.iter_mut().zip(figures) {
                    *mean += figure / f64::from(STEPS);
                }
            }
        }
        for (mean, reference) in means[..5].iter().zip(&r[12..]) {
            assert_close(*mean, *reference, 0.01);
        }
        assert_close(means[5], r[11], 0.01);
        assert_close(means[6], r[8], 0.03);
    }
}

#[test]
fn steam_is_raised_under_the_blower_until_the_valves_lift() {
    let mut boiler = new_boiler();
    boiler.set_state(1.5 * BAR + AIR, 9.0);
    boiler.state.fuel_mass = 300.0;
    let mut quiet = boiler.clone();
    let mut pressures = Vec::new();
    let mut coal = 0.0;
    for _ in 0..1800 {
        // a fireman who keeps some 400 kg on the grate
        let firing = |boiler: &Boiler| {
            if boiler.state.fuel_mass < 400.0 { 0.5 } else { 0.0 }
        };
        let shovelled = firing(&boiler);
        coal += shovelled;
        boiler.step(
            1.0,
            &BoilerInput {
                blower: 1.0,
                firing: shovelled,
                ..BoilerInput::default()
            },
        );
        let shovelled = firing(&quiet);
        quiet.step(
            1.0,
            &BoilerInput {
                firing: shovelled,
                ..BoilerInput::default()
            },
        );
        pressures.push((boiler.state.pressure - AIR) / BAR);
    }
    // up all the way, half an hour to the working pressure and never over it by more than the valves let it
    assert!(
        pressures[1199] > 5.0 && pressures[1199] < 12.0,
        "{}",
        pressures[1199]
    );
    assert!(pressures.windows(2).take(1200).all(|pair| pair[1] > pair[0]));
    assert!(boiler.state.safety_valves_open);
    let highest = pressures.iter().copied().fold(0.0, f64::max);
    assert!(highest > 14.71 && highest < 15.2, "{highest}");
    // 3 to 4 MW of fire for half an hour are some 250 kg of coal
    assert!(coal > 200.0 && coal < 500.0, "{coal}");
    // by the draught of the chimney alone it goes far slower, but it goes
    let slow = (quiet.state.pressure - AIR) / BAR;
    assert!(slow > 3.0 && slow < 7.0, "{slow}");
    // a shut ashpan holds the fire back
    let mut shut = quiet.clone();
    let open = quiet.step(1.0, &BoilerInput::default()).fire.fire_heat;
    let input = BoilerInput {
        dampers: 0.0,
        ..BoilerInput::default()
    };
    shut.step(1.0, &input);
    assert!(shut.step(1.0, &input).fire.fire_heat < 0.2 * open);
}

#[test]
fn it_pulls_from_any_place_of_the_cranks_either_way() {
    for place in 0..12 {
        for reverser in [1.0, -1.0] {
            let mut locomotive = new_locomotive();
            locomotive.engine.state.crank = f64::from(place) * TAU / 12.0;
            let controls = Controls {
                regulator: 0.3,
                reverser,
                ..Controls::default()
            };
            let environment = Environment::default();
            let mut force = 0.0;
            for _ in 0..200 {
                force = locomotive.step(0.01, 0.0, &controls, &environment).rim_force;
            }
            // two cylinders at right angles: never less than 100 kN, never more than 260
            let pull = force * reverser;
            assert!(
                (100.0e3..260.0e3).contains(&pull),
                "{pull} N at {place}/12, reverser {reverser}"
            );
        }
    }
}

/// A train of 500 t started from a stand.
#[test]
fn a_train_is_started() {
    const MASS: f64 = 500.0e3;
    const RADIUS: f64 = 0.925;
    let mut locomotive = new_locomotive();
    let (mut speed, mut way, mut beats) = (0.0, 0.0, 0);
    let (mut used, mut cocks, mut greatest) = (0.0, 0.0, 0.0_f64);
    for step in 0..3000 {
        let time = 0.01 * f64::from(step);
        let controls = Controls {
            regulator: (0.1 + 0.05 * time).min(0.5),
            reverser: if speed < 5.0 { 1.0 } else { 0.5 },
            cylinder_cocks: time < 6.0,
            firing: 0.5,
            ..Controls::default()
        };
        let output = locomotive.step(
            0.01,
            speed / RADIUS,
            &controls,
            &Environment {
                relative_speed: speed,
            },
        );
        speed = (speed + (output.rim_force - 12.0e3) / MASS * 0.01).max(0.0);
        way += speed * 0.01;
        beats += output.effects.beats.count;
        used += output.regulator_flow * 0.01;
        cocks += output.cocks_flow * 0.01;
        greatest = greatest.max(output.rim_force);
        if output.effects.beats.count > 0 {
            assert!(output.effects.beats.delay < 0.01);
            assert!(output.effects.beat_pressure_bar() > 0.0);
        }
    }
    // half a minute: some 30 km/h and 140 m
    assert!((7.0..11.0).contains(&speed), "{speed}");
    assert!((100.0..200.0).contains(&way), "{way}");
    assert!((180.0e3..280.0e3).contains(&greatest), "{greatest}");
    assert!(cocks > 1.0);
    assert!(used > 30.0 && used < 200.0, "{used}");
    // four beats a revolution, by which one counts the speed of an engine
    let turns = way / (TAU * RADIUS);
    assert!(
        (f64::from(beats) - 4.0 * turns).abs() <= 1.0,
        "{beats} in {turns}"
    );
    // with the exhaust came the draught
    assert!(locomotive.boiler.state.air_flow > 5.0);
}

/// The means of the last of ten turns at 60 km/h on the steam of a boiler that doesn't change.
fn at_60_kmh(regulator: f64, reverser: f64) -> EngineOutput {
    let omega = 60.0 / 3.6 / 0.925;
    let mut engine = new_engine();
    engine.warm_up(500.0);
    let input = on_steam(15.0e5, 620.0, regulator, reverser);
    let turn = TAU / omega;
    // a second to fill the chests, then whole turns
    engine.step(1.0, omega, &input);
    for _ in 0..9 {
        engine.step(turn, omega, &input);
    }
    engine.step(turn, omega, &input)
}

#[test]
fn a_short_cutoff_works_the_steam_further() {
    let long = at_60_kmh(1.0, 0.8);
    let short = at_60_kmh(1.0, 0.25);
    assert!(short.torque < long.torque);
    // steam by the work it does, kg/kWh: the usual figures of a superheated simple engine
    let rate = |output: &EngineOutput| output.regulator_flow * 3600.0 / (output.indicated_power / 1.0e3);
    assert!((6.0..9.0).contains(&rate(&short)), "{}", rate(&short));
    assert!(
        rate(&long) > 1.3 * rate(&short),
        "{} {}",
        rate(&long),
        rate(&short)
    );
    // what is thrown away with a long one is heard at the chimney
    assert!(long.exhaust_pressure > short.exhaust_pressure);
    assert!(long.nozzle_velocity > short.nozzle_velocity);
    assert!(long.beats.pressure > 2.0 * short.beats.pressure);
    assert_eq!((long.beats.count, short.beats.count), (4, 4));
    // throttling gives less power out of a kilogram than cutting off early does
    let throttled = at_60_kmh(0.05, 0.6);
    assert!(rate(&throttled) > 1.1 * rate(&short), "{}", rate(&throttled));
}

#[test]
fn drifting_draws_the_atmosphere_in() {
    let drifting = at_60_kmh(0.0, 0.8);
    assert_eq!(drifting.regulator_flow, 0.0);
    assert!(drifting.snifting_flow > 0.0);
    assert!(drifting.torque < 0.0);
    assert_eq!(at_60_kmh(1.0, 0.8).snifting_flow, 0.0);
}

#[test]
fn a_boiler_too_full_primes() {
    let after = |water: f64| {
        let mut locomotive = new_locomotive();
        locomotive.boiler.set_state(13.0 * BAR, water);
        let controls = Controls {
            regulator: 1.0,
            reverser: 0.5,
            ..Controls::default()
        };
        (0..300)
            .map(|_| locomotive.step(0.01, 10.0, &controls, &Environment::default()))
            .last()
            .unwrap()
    };
    let normal = after(9.3);
    assert_close(normal.steam_dryness, 0.996, 1.0e-6);
    // at the top of the glass hardly, a boiler nearly full a lot
    assert!(after(10.6).steam_dryness > 0.98);
    let primed = after(13.0);
    assert!(primed.steam_dryness < 0.92);
    // the water takes the superheat, and more goes through the cylinders for less work
    assert!(primed.steam_temperature < normal.steam_temperature - 40.0);
    assert!(primed.regulator_flow > normal.regulator_flow);
    assert!(primed.indicated_power < normal.indicated_power);
}

#[test]
fn a_boiler_let_run_dry_loses_its_plug() {
    let mut locomotive = new_locomotive();
    // the glass has been empty for a while
    locomotive.boiler.set_state(13.0 * BAR, 7.05);
    locomotive.boiler.state.fuel_mass = 430.0;
    let controls = Controls {
        blower: 1.0,
        firing: 0.3,
        train_heating: 0.6,
        ..Controls::default()
    };
    let environment = Environment::default();
    let mut output = locomotive.step(1.0, 0.0, &controls, &environment);
    let mut seconds = 1;
    while !output.fusible_plug_melted {
        output = locomotive.step(1.0, 0.0, &controls, &environment);
        seconds += 1;
        assert!(
            seconds < 300,
            "{} m^3, {} C",
            output.water_volume,
            output.firebox_temperature
        );
    }
    // the crown is bared 1.5 m^3 under the lowest water
    assert!(output.water_volume < 7.0);
    // from now on it empties, whatever the fireman does
    let shut = Controls::default();
    let mass = locomotive.boiler.state.mass;
    let mut lost = 0.0;
    for _ in 0..30 {
        lost += locomotive.step(1.0, 0.0, &shut, &environment).safety_valve_flow;
    }
    assert!(mass - locomotive.boiler.state.mass > lost + 3.0);
    // and the plug stays gone in a saved game
    let mut loaded = new_locomotive();
    loaded.restore(locomotive.state()).unwrap();
    assert!(loaded.step(0.01, 0.0, &shut, &environment).fusible_plug_melted);
}

#[test]
fn the_safety_valves_hold_the_pressure_of_a_standing_locomotive() {
    let mut boiler = new_boiler();
    boiler.set_state(14.0 * BAR + AIR, 9.3);
    boiler.state.fuel_mass = 430.0;
    let input = BoilerInput {
        blower: 1.0,
        firing: 0.2,
        ..BoilerInput::default()
    };
    let (mut lifted, mut highest) = (0, 0.0_f64);
    let mut open = false;
    for _ in 0..7200 {
        boiler.step(0.25, &input);
        let now = boiler.state.safety_valves_open;
        lifted += u32::from(now && !open);
        open = now;
        highest = highest.max(boiler.state.pressure - AIR);
    }
    assert!(lifted >= 1);
    assert!(highest < 14.71e5 + 0.3e5, "{highest}");
}

#[test]
fn the_exhaust_injector_warms_the_water_for_nothing() {
    let pressure = |live: f64, exhaust: f64| {
        let mut locomotive = new_locomotive();
        locomotive.boiler.set_state(13.0 * BAR, 9.3);
        let controls = Controls {
            regulator: 0.6,
            reverser: 0.5,
            live_steam_injector: live,
            exhaust_steam_injector: exhaust,
            ..Controls::default()
        };
        let environment = Environment::default();
        let mut output = locomotive.step(0.05, 8.0, &controls, &environment);
        for _ in 0..200 {
            output = locomotive.step(0.05, 8.0, &controls, &environment);
        }
        (output.boiler_pressure, output.feed_flow)
    };
    // the same 1.95 kg/s of water
    let (cold, by_live) = pressure(1.95 / 4.2, 0.0);
    let (warm, by_exhaust) = pressure(0.0, 0.5);
    assert_close(by_live, by_exhaust, 1.0e-9);
    assert!(warm > cold);
}

#[test]
fn the_smoke_tells_of_the_fire() {
    let smoke = |fuel: f64, door: f64| {
        let mut locomotive = new_locomotive();
        locomotive.boiler.state.fuel_mass = fuel;
        let controls = Controls {
            blower: 1.0,
            firehole_door: door,
            ..Controls::default()
        };
        (0..10)
            .map(|_| {
                locomotive
                    .step(0.5, 0.0, &controls, &Environment::default())
                    .effects
            })
            .last()
            .unwrap()
    };
    let thin = smoke(150.0, 0.0);
    let deep = smoke(900.0, 0.0);
    let ajar = smoke(900.0, 1.0);
    assert_eq!(thin.smoke_darkness, 0.0);
    assert!(deep.smoke_darkness > 0.5);
    assert_eq!(ajar.smoke_darkness, 0.0);
    assert_eq!(ajar.firehole_door, 1.0);
    // the blower alone gives a plume but no beats
    assert!(deep.blower_flow > 0.1 && deep.chimney_velocity > 1.0);
    assert_close(deep.chimney_steam, deep.blower_flow, 0.2);
    assert_eq!(deep.beats.count, 0);
    assert_eq!(deep.beat_rate, 0.0);
    assert!(deep.smoke_temperature > 200.0 && deep.fire_temperature > deep.smoke_temperature);
}

#[test]
fn the_rods_move_with_the_crank() {
    let mut locomotive = new_locomotive();
    let controls = Controls {
        reverser: 1.0,
        ..Controls::default()
    };
    // one step of half a degree, for the rods to be those of the end of it nearly
    let output = locomotive.step(1.0e-4, 2.0, &controls, &Environment::default());
    let crank = output.crank_angle;
    let crosshead = |crank: f64| 0.35 * crank.cos() + (3.8_f64.powi(2) - (0.35 * crank.sin()).powi(2)).sqrt();
    assert!((output.gears[0].crosshead - crosshead(crank)).abs() < 1.0e-3);
    assert!((output.gears[1].crosshead - crosshead(crank - PI / 2.0)).abs() < 1.0e-3);
    // forward gear keeps the die block under the pivot of the link
    assert!(output.gears.iter().all(|gear| gear.die_block < -0.1));
}
