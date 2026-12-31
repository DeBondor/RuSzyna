// SPDX-License-Identifier: MPL-2.0
//! The fireman by himself, on a locomotive without a vehicle, and the numbers the driver goes by. Both of them with a train on a
//! line are in `crates/rsz-sim/tests/steam.rs`.

use std::sync::{Arc, OnceLock};

use rsz_steam::{
    Environment, Locomotive, LocomotiveOutput, SteamTables, ValveGear, reverser_position,
    weighshaft_for_cutoff,
};

use super::*;

fn new_locomotive() -> Locomotive {
    static READY: OnceLock<Locomotive> = OnceLock::new();
    let make = || Locomotive::new(Arc::new(Parameters::default()), Arc::new(SteamTables::new())).unwrap();
    READY.get_or_init(make).clone()
}

/// The locomotive at a steady speed \[km/h\] with a fireman who looks every half a second, for some minutes. What each look saw.
fn run(
    locomotive: &mut Locomotive,
    speed: f64,
    (regulator, cutoff): (f64, f64),
    minutes: f64,
) -> Vec<LocomotiveOutput> {
    const LOOK: f64 = 0.5;
    let mut controls = Controls {
        regulator,
        reverser: along(&NUT, cutoff),
        ..Controls::default()
    };
    let environment = Environment {
        relative_speed: speed / 3.6,
    };
    let omega = speed / 3.6 / 0.925;
    let mut output = locomotive.step(0.01, omega, &controls, &environment);
    (0..(minutes * 60.0 / LOOK) as u32)
        .map(|_| {
            let figures = locomotive.parameters().clone();
            let view = FireView {
                figures: &figures,
                boiler: &locomotive.boiler.state,
                pressure: output.boiler_pressure,
                steam_used: output.regulator_flow + output.auxiliary_flow,
                exhaust: output.nozzle_flow,
                stands: speed == 0.0,
            };
            controls = tend(&view, &controls);
            output = locomotive.step(LOOK, omega, &controls, &environment);
            output
        })
        .collect()
}

#[test]
fn the_nut_stands_where_the_cut_offs_are() {
    let figures = Parameters::default();
    let gear = ValveGear::new(&figures.valve_gear, &figures.cylinders);
    let middle = rsz_steam::mid_gear(&gear);
    for (cutoff, nut) in NUT {
        let weighshaft = weighshaft_for_cutoff(&gear, cutoff, true);
        let found = reverser_position(&figures.valve_gear, middle, weighshaft).min(1.0);
        assert!((found - nut).abs() < 0.01, "{cutoff}%: {found}, not {nut}");
    }
}

#[test]
fn a_line_is_held_at_its_ends() {
    let line = [(10.0, 1.0), (20.0, 3.0)];
    assert_eq!(
        [5.0, 10.0, 15.0, 20.0, 30.0].map(|at| along(&line, at)),
        [1.0, 1.0, 2.0, 3.0, 3.0]
    );
}

#[test]
fn the_fireman_keeps_the_pressure_and_the_water_at_every_work_of_the_document() {
    // the speeds and the cut-offs of the reference states whose steam the boiler can make, side by side
    std::thread::scope(|scope| {
        for (speed, cutoff) in [
            (20.0, 50.0),
            (40.0, 30.0),
            (60.0, 30.0),
            (80.0, 30.0),
            (100.0, 20.0),
        ] {
            scope.spawn(move || he_keeps_it_at(speed, cutoff));
        }
    });
}

fn he_keeps_it_at(speed: f64, cutoff: f64) {
    let mut locomotive = new_locomotive();
    let coal = locomotive.stores.coal;
    let seen = run(&mut locomotive, speed, (1.0, cutoff), 12.0);
    let later = &seen[seen.len() / 3..];
    for look in later {
        assert!(
            (12.5..14.9).contains(&look.boiler_pressure),
            "{speed} km/h, {cutoff}%: {} bar",
            look.boiler_pressure
        );
        assert!(
            look.water_level.abs() < 0.05,
            "{speed} km/h: {} m",
            look.water_level
        );
    }
    let used = later.iter().map(|look| look.regulator_flow).sum::<f64>() / later.len() as f64;
    let burnt = later.iter().map(|look| look.burn_rate).sum::<f64>() / later.len() as f64;
    // 5 to 8 kg of steam of a kg of coal, as the states of the document give
    assert!(
        (4.5..8.5).contains(&(used / burnt)),
        "{speed} km/h: {used} of {burnt}"
    );
    assert!(locomotive.stores.coal < coal - 50.0);
    // hardly any of it is thrown away through the valves
    let wasted = later.iter().filter(|look| look.safety_valves_open).count();
    assert!(
        wasted * 10 < later.len(),
        "{speed} km/h: {wasted} of {}",
        later.len()
    );
}

#[test]
fn standing_he_raises_steam_and_then_keeps_it_quiet() {
    let mut locomotive = new_locomotive();
    locomotive.boiler.set_state(8.0 * BAR, 8.8);
    let seen = run(&mut locomotive, 0.0, (0.0, 80.0), 25.0);
    let last = seen.last().unwrap();
    assert!(
        (13.5..14.8).contains(&last.boiler_pressure),
        "{} bar",
        last.boiler_pressure
    );
    assert!(last.water_level.abs() < 0.05, "{} m", last.water_level);
    let blew = seen.iter().filter(|look| look.safety_valves_open).count();
    assert!(blew * 10 < seen.len(), "{blew} of {}", seen.len());
    // the fire doesn't go out either
    assert!(last.fuel_on_grate > 150.0, "{} kg", last.fuel_on_grate);
}

#[test]
fn a_boiler_too_full_is_let_down_and_a_dirty_grate_is_raked() {
    let locomotive = new_locomotive();
    let figures = locomotive.parameters().clone();
    let mut boiler = locomotive.boiler.state.clone();
    let look = |boiler: &BoilerState, now: &Controls, stands: bool| {
        let view = FireView {
            figures: &figures,
            boiler,
            pressure: 14.0,
            steam_used: 0.0,
            exhaust: 0.0,
            stands,
        };
        tend(&view, now)
    };
    let quiet = look(&boiler, &Controls::default(), true);
    assert_eq!((quiet.blowdown, quiet.clinkering), (0.0, 0.0));
    boiler.water_volume = 10.7;
    boiler.clinker_mass = 20.0;
    let levers = look(&boiler, &quiet, true);
    assert!(levers.blowdown > 0.0 && levers.clinkering > 0.0);
    assert_eq!(
        (levers.live_steam_injector, levers.exhaust_steam_injector),
        (0.0, 0.0)
    );
    assert_eq!(look(&boiler, &quiet, false).clinkering, 0.0, "not on the way");
    // once at it he goes on until it is well under the top, and the grate is clean
    (boiler.water_volume, boiler.clinker_mass) = (10.2, 1.0);
    let levers = look(&boiler, &levers, true);
    assert!(levers.blowdown > 0.0 && levers.clinkering > 0.0);
    boiler.water_volume = 9.9;
    assert_eq!(look(&boiler, &levers, true).blowdown, 0.0);
    // the levers of the driver aren't his
    let driven = Controls {
        regulator: 0.4,
        reverser: -0.3,
        cylinder_cocks: true,
        ..quiet
    };
    let levers = look(&boiler, &driven, false);
    assert_eq!(
        (levers.regulator, levers.reverser, levers.cylinder_cocks),
        (0.4, -0.3, true)
    );
}

#[test]
fn the_cut_off_comes_in_with_the_speed_and_with_the_pressure_missing() {
    let nuts = [0.0, 30.0, 60.0, 90.0, 120.0].map(|speed| longest_nut(speed, 0.0));
    assert!(nuts.is_sorted_by(|one, next| one > next), "{nuts:?}");
    // 80 % of the stroke is nearly full gear
    assert_eq!(nuts[0], NUT[5].1);
    assert!(longest_nut(60.0, 3.0) < longest_nut(60.0, 0.0) - 0.05);
    assert_eq!(longest_nut(20.0, 3.0), longest_nut(20.0, 0.0));
}
