// SPDX-License-Identifier: MPL-2.0
//! A steam locomotive given the figures of its engine is driven by it, any other vehicle isn't.

use std::sync::Arc;

use rsz_steam::{Parameters, SteamTables};
use rsz_vehicle_def::fiz::EngineKind;

use super::bench::{Bench, CAB_VEHICLE, DIESEL_SHUNTER, Fiz, near};
use crate::commands::VehicleCommand;
use crate::definition::VehicleDefinition;
use crate::diesel::steam::{SteamEngine, with_engine};
use crate::settings::Settings;

fn engine() -> SteamEngine {
    SteamEngine::new(Parameters::default(), Arc::new(SteamTables::new())).unwrap()
}

/// The vehicle with a cab as a locomotive with coupled wheels like those of the engine.
fn locomotive() -> Arc<VehicleDefinition> {
    Fiz::of(CAB_VEHICLE).build_with(|fiz| {
        fiz.engine.kind = EngineKind::SteamEngine;
        fiz.body.empty_mass = 80_000.0;
    })
}

fn bench(definition: Arc<VehicleDefinition>) -> Bench {
    let mut bench = Bench::put(Settings::default(), definition, 0.0);
    bench.rig.track.friction = 0.3;
    bench.prepare();
    bench.release_brakes();
    bench.forward();
    bench
}

/// The regulator and the valve gear, 0 to 1 and -1 to 1.
fn levers(bench: &mut Bench, regulator: f64, cutoff: f64) {
    let mut controls = bench.state().diesel.steam_controls.clone();
    controls.regulator = regulator;
    controls.reverser = cutoff;
    assert!(bench.command(VehicleCommand::SteamControls(Box::new(controls))));
}

#[test]
fn its_cylinders_drive_it_and_the_reverser_turns_it_round() {
    let definition = with_engine(locomotive(), engine());
    for way in [1.0, -1.0] {
        let mut bench = bench(definition.clone());
        bench.rig.run(1.0);
        near(bench.state().body.velocity, 0.0, 0.05);
        levers(&mut bench, 0.6, 0.7 * way);
        bench.rig.run(4.0);
        eprintln!("{} {} {}", bench.state().body.awake, bench.state().cab.active, bench.state().controllers.direction);
        let state = bench.state();
        assert!(state.traction.force * way > 1000.0, "{} N", state.traction.force);
        assert!(state.body.velocity * way > 0.05, "{} m/s", state.body.velocity);
        // what the engine keeps is in the state, and its wheels are those of the vehicle
        assert!(state.diesel.steam.is_some());
        assert_eq!(state.traction.revolutions, state.body.wheels.revolutions);
    }
}

#[test]
fn without_its_figures_it_has_no_force() {
    let mut bench = bench(locomotive());
    levers(&mut bench, 1.0, 1.0);
    bench.rig.run(2.0);
    assert_eq!(bench.state().traction.force, 0.0);
    assert!(bench.state().diesel.steam.is_none());
    assert!(bench.turn(|turn| crate::diesel::steam_traction_force(turn, 0.01).is_none()));
}

#[test]
fn only_a_steam_locomotive_takes_them() {
    assert!(with_engine(locomotive(), engine()).steam.is_some());
    assert!(
        with_engine(Fiz::of(DIESEL_SHUNTER).build(), engine())
            .steam
            .is_none()
    );
}

#[test]
fn it_is_written_down_as_its_figures() {
    let made = engine();
    let bytes = postcard::to_allocvec(&made).unwrap();
    assert_eq!(postcard::from_bytes::<SteamEngine>(&bytes).unwrap(), made);
}
