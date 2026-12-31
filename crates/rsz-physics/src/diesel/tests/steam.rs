// SPDX-License-Identifier: MPL-2.0
//! A steam locomotive with `SteamLocomotive:` in its file is driven by its cylinders, one without stays without a force. Its levers,
//! its tender, its weight, its steam for the brakes and the train.

use std::sync::Arc;

use rsz_core::VehicleId;
use rsz_steam::{Parameters, SteamTables};
use rsz_vehicle_def::fiz::{Couplings, EngineKind};

use super::bench::{Bench, CAB_VEHICLE, DIESEL_SHUNTER, Fiz, WAGON, near};
use crate::commands::VehicleCommand as C;
use crate::definition::{DefinitionError, VehicleDefinition};
use crate::diesel::steam::{SteamEngine, SteamLever, SteamRods, SteamState, with_engine};
use crate::settings::Settings;
use crate::types::Scope;
use crate::vehicle::Placement;

const LOCOMOTIVE: &str = include_str!("../fixtures/steam_locomotive.fiz");
/// The figures of a tender of the test: what the document has for that of the Pt31.
const TENDER_MASS: f64 = 26_500.0;

/// The locomotive with its water and its coal on itself.
fn tank_locomotive() -> Fiz {
    Fiz::of(LOCOMOTIVE).set("SteamLocomotive", "Tender", "Own")
}

fn bench(definition: Arc<VehicleDefinition>) -> Bench {
    begin(Bench::put(Settings::default(), definition, 0.0))
}

/// Its brakes off, its reverser forward.
fn begin(mut bench: Bench) -> Bench {
    bench.rig.track.friction = 0.3;
    bench.prepare();
    bench.release_brakes();
    bench.forward();
    bench
}

/// The locomotive with its tender behind it.
fn with_tender() -> (Bench, VehicleId) {
    let mut bench = bench(Fiz::of(LOCOMOTIVE).build());
    let mut tender = Fiz::of(WAGON).set("Param", "M", TENDER_MASS);
    tender.push("SteamTender: Water=32000 Coal=10000");
    bench.add_wagons(&tender, 1);
    let id = *bench.rig.fleet.ids().last().unwrap();
    (bench, id)
}

fn lever(bench: &mut Bench, lever: SteamLever, value: f64) -> bool {
    bench.command(C::SteamLever { lever, value })
}

fn steam(bench: &Bench) -> &SteamState {
    bench.state().diesel.steam.as_ref().unwrap()
}

#[test]
fn its_cylinders_drive_it_and_the_reverser_turns_it_round() {
    for way in [1.0, -1.0] {
        let mut bench = begin(Bench::ready(&tank_locomotive()));
        bench.rig.run(1.0);
        near(bench.state().body.velocity, 0.0, 0.05);
        lever(&mut bench, SteamLever::Regulator, 0.6);
        lever(&mut bench, SteamLever::Reverser, 0.7 * way);
        bench.rig.run(4.0);
        let state = bench.state();
        assert!(state.traction.force * way > 1000.0, "{} N", state.traction.force);
        assert!(state.body.velocity * way > 0.05, "{} m/s", state.body.velocity);
        // what the engine keeps is in the state, and its wheels are those of the vehicle
        assert!(steam(&bench).locomotive.is_some());
        assert_eq!(state.traction.revolutions, state.body.wheels.revolutions);
        assert_eq!(f64::from(state.controllers.direction), way);
    }
}

#[test]
fn without_its_section_it_stays_as_it_is_in_the_original() {
    let plain = Fiz::of(CAB_VEHICLE).build_with(|fiz| {
        fiz.engine.kind = EngineKind::SteamEngine;
        fiz.body.power = 1000.0;
    });
    let mut bench = bench(plain.clone());
    assert!(!lever(&mut bench, SteamLever::Regulator, 1.0));
    assert!(!bench.command(C::SteamFireman { on: false }));
    bench.command(C::IncMainCtrl { speed: 1 });
    bench.rig.run(2.0);
    let state = bench.state();
    assert_eq!((state.traction.force, state.controllers.main), (0.0, 0));
    assert!(state.diesel.steam.is_none());
    let body = &plain.fiz.body;
    assert_eq!(state.body.mass.total, body.empty_mass + body.rotating_mass);
    assert!(!state.traction.main.line_breaker.closed);
    assert!(bench.turn(|turn| crate::diesel::steam_traction_force(turn, 0.01).is_none()));
}

#[test]
fn only_a_steam_locomotive_takes_the_figures_of_one() {
    let engine = || SteamEngine::new(Parameters::default(), Arc::new(SteamTables::new())).unwrap();
    let plain = Fiz::of(CAB_VEHICLE).build_with(|fiz| fiz.engine.kind = EngineKind::SteamEngine);
    assert!(with_engine(plain, engine()).steam.is_some());
    assert!(
        with_engine(Fiz::of(DIESEL_SHUNTER).build(), engine())
            .steam
            .is_none()
    );
    // and it is written down as its figures
    let bytes = postcard::to_allocvec(&engine()).unwrap();
    assert_eq!(postcard::from_bytes::<SteamEngine>(&bytes).unwrap(), engine());
}

#[test]
fn figures_nobody_could_build_are_refused_by_their_name() {
    let refused = |change: &dyn Fn(&mut rsz_vehicle_def::fiz::FizDef)| {
        let mut fiz = tank_locomotive().build().fiz.clone();
        change(&mut fiz);
        VehicleDefinition::new("one", fiz).unwrap_err()
    };
    let error = refused(&|fiz| {
        // an eccentric rod which doesn't reach the link
        fiz.steam.as_mut().unwrap().parameters.valve_gear.eccentric_rod = 1.0;
    });
    assert!(error.to_string().contains("valve gear"), "{error}");
    let error = refused(&|fiz| fiz.steam.as_mut().unwrap().parameters.boiler.volume = 0.0);
    assert!(error.to_string().contains("boiler.volume"), "{error}");
    let error = refused(&|fiz| fiz.body.power = 0.0);
    assert!(matches!(
        error,
        DefinitionError::NotPositive {
            what: "Param: PWR",
            ..
        }
    ));
}

#[test]
fn the_levers_are_the_controllers_too() {
    let mut bench = bench(tank_locomotive().build());
    let controls = |bench: &Bench| bench.state().diesel.steam_controls;
    // the reverser of the vehicle knows full gear only
    bench.rig.run(0.01);
    assert_eq!(controls(&bench).reverser, 1.0);
    assert_eq!(bench.state().controllers.second, 20);
    // the notches of the master controller are those of the regulator
    for _ in 0..3 {
        assert!(bench.command(C::IncMainCtrl { speed: 1 }));
    }
    bench.command(C::DecScndCtrl { speed: 1 });
    bench.rig.run(0.01);
    near(controls(&bench).regulator, 0.15, 1e-12);
    near(controls(&bench).reverser, 0.95, 1e-12);
    // with steam on the reverser of the vehicle doesn't turn
    assert!(!bench.command(C::DirectionBackward));
    // a lever between two notches stays there, and counts as open as soon as it is
    lever(&mut bench, SteamLever::Regulator, 0.013);
    assert_eq!(bench.state().controllers.main, 1);
    bench.rig.run(0.05);
    near(controls(&bench).regulator, 0.013, 1e-12);
    // an order to a controller isn't lost by a lever moved before the next step
    bench.command(C::DecMainCtrl { speed: 1 });
    lever(&mut bench, SteamLever::Blower, 0.5);
    assert_eq!((controls(&bench).regulator, controls(&bench).blower), (0.0, 0.5));
    // wound back to the middle, and out the other way
    bench.command(C::DecScndCtrl { speed: 2 });
    bench.rig.run(0.01);
    assert_eq!(
        (controls(&bench).reverser, bench.state().controllers.direction),
        (0.0, 0)
    );
    assert!(bench.command(C::DirectionBackward));
    bench.rig.run(0.01);
    assert_eq!(
        (controls(&bench).reverser, bench.state().controllers.second),
        (-1.0, 20)
    );
    // out of their range they are held, and a number which is none is refused
    lever(&mut bench, SteamLever::Firing, 1e9);
    assert_eq!(controls(&bench).firing, 1.0);
    let none = C::SteamLever {
        lever: SteamLever::Regulator,
        value: f64::NAN,
    };
    assert!(bench.rig.fleet.command(bench.id, none).is_err());
}

#[test]
fn water_and_coal_come_out_of_the_tender_and_lighten_it() {
    let (mut bench, tender) = with_tender();
    let mass = |bench: &Bench, id| bench.rig.state(id).body.mass.total;
    let reduced = (bench.rig.fleet.vehicle(tender).unwrap().definition())
        .fiz
        .body
        .rotating_mass;
    bench.rig.run(0.1);
    near(mass(&bench, tender) - reduced, TENDER_MASS + 42_000.0, 1.0);
    // the boiler, its water, the fire, the sand and the crew: 106 t in the document
    let own = |bench: &Bench| mass(bench, bench.id) - bench.definition().fiz.body.rotating_mass;
    let locomotive = own(&bench);
    near(locomotive, 105_900.0, 200.0);
    lever(&mut bench, SteamLever::LiveInjector, 1.0);
    lever(&mut bench, SteamLever::Firing, 0.5);
    bench.rig.run(20.0);
    let stores = bench
        .rig
        .state(tender)
        .diesel
        .steam
        .as_ref()
        .unwrap()
        .tender
        .unwrap();
    near(stores.water, 32_000.0 - 20.0 * 4.2, 1.0);
    near(stores.coal, 10_000.0 - 20.0 * 0.5, 0.1);
    near(
        mass(&bench, tender) - reduced,
        TENDER_MASS + stores.water + stores.coal,
        1e-6,
    );
    assert!(own(&bench) > locomotive + 50.0, "the water is in the boiler now");
    assert_eq!(steam(&bench).readings.tender_water, stores.water);
    // empty: no water for the boiler and no coal for the fire
    let empty = C::SteamStores {
        water: 0.0,
        coal: 0.0,
        sand: 0.0,
    };
    assert!(bench.rig.fleet.command(tender, empty).unwrap());
    bench.rig.run(0.1);
    assert_eq!(steam(&bench).readings.injectors, 0.0);
    // filled again, but no fuller than full
    let full = C::SteamStores {
        water: 1e9,
        coal: 1e9,
        sand: 0.0,
    };
    bench.rig.fleet.command(tender, full).unwrap();
    near(mass(&bench, tender) - reduced, TENDER_MASS + 42_000.0, 1e-6);
    // uncoupled the locomotive has nothing to feed its boiler with
    bench.command(C::Dettach {
        end: rsz_core::End::Rear,
    });
    assert!(
        !bench.state().couplers[rsz_core::End::Rear]
            .couplings
            .has(Couplings::COUPLER)
    );
    bench.rig.run(0.1);
    assert_eq!(
        (
            steam(&bench).readings.injectors,
            steam(&bench).readings.tender_coal
        ),
        (0.0, 0.0)
    );
}

#[test]
fn a_tank_locomotive_carries_them_itself() {
    let mut bench = bench(tank_locomotive().build());
    let before = bench.state().body.mass.total;
    lever(&mut bench, SteamLever::Blowdown, 5.0);
    bench.rig.run(10.0);
    let after = bench.state().body.mass.total;
    assert!((30.0..70.0).contains(&(before - after)), "{before} {after}");
}

#[test]
fn its_steam_works_the_brakes_the_lights_and_the_heating() {
    let mut bench = bench(tank_locomotive().build());
    let scope = Scope::Consist;
    bench.rig.run(1.0);
    assert!(
        bench.state().traction.main.line_breaker.closed,
        "there is steam for all of it"
    );
    let used = |bench: &mut Bench| {
        bench.rig.run(6.0);
        steam(bench).readings.steam_used
    };
    near(used(&mut bench), 0.0, 1e-9);
    bench.command(C::ConverterSwitch { on: true, scope });
    near(used(&mut bench), 0.02, 1e-9);
    bench.command(C::CompressorSwitch { on: true, scope });
    let before = bench.state().air.supply.main_reservoir_pressure;
    near(used(&mut bench), 0.07, 1e-9);
    assert!(bench.state().air.supply.main_reservoir_pressure > before);
    bench.command(C::HeatingSwitch { on: true, scope });
    // 300 kW of steam which leaves its heat in the train
    let heating = used(&mut bench) - 0.07;
    assert!((0.11..0.15).contains(&heating), "{heating}");
    // without a pressure there is nothing of it
    if let Some(steam) = &mut bench.state_mut().diesel.steam
        && let Some(locomotive) = &mut steam.locomotive
    {
        locomotive.boiler.energy *= 0.6;
    }
    bench.rig.run(1.0);
    let state = bench.state();
    assert!(steam(&bench).readings.boiler_pressure < 3.0);
    assert!(!state.traction.main.line_breaker.closed);
    assert!(!state.air.supply.compressor.running && !state.electrics.heating.on);
}

#[test]
fn the_sand_runs_out() {
    let mut bench = bench(tank_locomotive().build());
    bench.command(C::SteamStores {
        water: 1e4,
        coal: 1e3,
        sand: 0.1,
    });
    assert!(bench.command(C::SandboxManual {
        on: true,
        scope: Scope::Local
    }));
    bench.rig.run(1.0);
    assert!(bench.state().body.sand.dosing);
    bench.rig.run(3.0);
    let sand = &bench.state().body.sand;
    assert_eq!((sand.dosing, sand.amount), (false, 0.0));
}

#[test]
fn the_air_is_that_of_the_weather() {
    let shown = |temperature: f32, pressure: Option<f64>| {
        let settings = Settings {
            air_temperature: temperature,
            ..Settings::default()
        };
        let mut bench = Bench::put(settings, tank_locomotive().build(), 0.0);
        bench.rig.air_pressure = pressure;
        bench.rig.run(1.0);
        let readings = steam(&bench).readings;
        let ambient = steam(&bench).locomotive.as_ref().unwrap().ambient;
        (readings.boiler_pressure, ambient.pressure, ambient.temperature)
    };
    let (usual, pressure, temperature) = shown(15.0, None);
    assert_eq!((pressure, temperature), (1.01325e5, 288.15));
    let (deep, pressure, temperature) = shown(-20.0, Some(963.25));
    assert_eq!(pressure, 0.96325e5);
    near(temperature, 253.15, 1e-9);
    // the gauge shows more over thinner air
    near(deep - usual, 0.05, 0.01);
}

#[test]
fn what_is_heard_goes_with_the_wheels() {
    let mut bench = bench(tank_locomotive().build());
    lever(&mut bench, SteamLever::Regulator, 0.5);
    lever(&mut bench, SteamLever::Reverser, 0.8);
    let before = steam(&bench).readings.beats;
    let mut turns = 0.0;
    bench.hold_with(36.0, 5.0, |bench, _| {
        turns += bench.state().body.wheels.revolutions * super::bench::STEP;
    });
    let readings = steam(&bench).readings;
    let beats = f64::from(readings.beats - before);
    assert!((beats - 4.0 * turns).abs() <= 2.0, "{beats} in {turns}");
    assert!(
        readings.beat_pressure > 0.1 && readings.blast > 50.0,
        "{readings:?}"
    );
    assert!(readings.chimney_steam > 0.5 && readings.chest_pressure > 5.0);
    assert!(readings.superheat > 50.0 && (0.0..=1.0).contains(&readings.water_glass));
}

#[test]
fn its_boiler_goes_on_while_the_vehicle_stands() {
    let mut bench = bench(tank_locomotive().build());
    lever(&mut bench, SteamLever::Blowdown, 5.0);
    bench.rig.run(300.0);
    let state = bench.state();
    assert_eq!(state.body.velocity, 0.0);
    assert!(state.body.awake);
    // any other vehicle at rest is left alone after a while; this one has lost its water by now
    assert_eq!(steam(&bench).readings.water_glass, 0.0);
}

#[test]
fn its_rods_are_where_the_engine_has_them() {
    let mut bench = bench(tank_locomotive().build());
    lever(&mut bench, SteamLever::Regulator, 0.5);
    let mut rods = SteamRods::default();
    let mut farthest = 0.0_f64;
    for reverser in [1.0, 0.3, -0.6] {
        lever(&mut bench, SteamLever::Regulator, 0.0);
        lever(&mut bench, SteamLever::Reverser, reverser);
        lever(&mut bench, SteamLever::Regulator, 0.5);
        bench.hold_with(20.0, 2.0, |bench, _| {
            let output = bench
                .turn(|turn| crate::diesel::steam_traction_force(turn, 0.01))
                .unwrap();
            let definition = bench.definition().clone();
            let shown = rods.place(&definition, bench.state()).unwrap();
            for (shown, engine) in shown.iter().zip(&output.gears) {
                // the engine has them in the middle of its last part of a step, the model at its end
                near(shown.crosshead, engine.crosshead, 0.02);
                near(shown.valve, engine.valve, 0.01);
                near(shown.link, engine.link, 0.05);
            }
            farthest = farthest.max((shown[0].crosshead - shown[1].crosshead).abs());
        });
    }
    // the cranks of the two sides are a quarter of a turn apart
    assert!(farthest > 0.3, "{farthest} m");
    let wagon = Fiz::of(WAGON).build();
    assert_eq!(rods.place(&wagon, bench.state()), None);
}

#[test]
fn a_saved_locomotive_goes_on_to_the_bit() {
    let (mut one, _) = with_tender();
    lever(&mut one, SteamLever::Regulator, 0.4);
    lever(&mut one, SteamLever::Firing, 0.3);
    one.command(C::SteamFireman { on: false });
    one.rig.run(2.0);
    let bytes = postcard::to_allocvec(&one.rig.fleet.snapshot()).unwrap();
    let (mut other, _) = with_tender();
    other.rig.track.friction = 0.3;
    let snapshot = postcard::from_bytes(&bytes).unwrap();
    other.rig.fleet.restore(&snapshot).unwrap();
    assert!(!steam(&other).fireman);
    let next = |bench: &mut Bench| {
        bench.rig.fleet.command(bench.id, C::ClearPendingCommand).unwrap();
        for _ in 0..50 {
            bench.turn(|turn| crate::diesel::steam_traction_force(turn, 0.01));
        }
        bench.rig.fleet.snapshot()
    };
    assert_eq!(next(&mut one), next(&mut other));
}

#[test]
fn a_vehicle_put_down_has_its_stores() {
    let bench = Bench::put(Settings::default(), Fiz::of(WAGON).build(), 0.0);
    assert!(bench.state().diesel.steam.is_none());
    let placed = crate::vehicle::Vehicle::new(
        VehicleId::from(0),
        "one",
        tank_locomotive().build(),
        &Placement::default(),
        &Settings::default(),
        1,
    );
    let steam = placed.state.diesel.steam.as_ref().unwrap();
    assert_eq!((steam.readings.tender_water, steam.tender), (32_000.0, None));
    near(steam.readings.boiler_pressure, 14.71, 1e-6);
    assert!(steam.fireman);
}
