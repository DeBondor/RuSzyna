// SPDX-License-Identifier: MPL-2.0
//! What the tests of the model share.
#![allow(dead_code)]

use std::sync::{Arc, OnceLock};

use rsz_steam::*;

/// The tables, built once a test program.
pub fn tables() -> Arc<SteamTables> {
    static TABLES: OnceLock<Arc<SteamTables>> = OnceLock::new();
    Arc::clone(TABLES.get_or_init(|| Arc::new(SteamTables::new())))
}

pub fn data() -> Arc<Parameters> {
    Arc::new(Parameters::default())
}

pub fn new_boiler() -> Boiler {
    Boiler::new(data(), tables()).unwrap()
}

pub fn new_engine() -> Engine {
    Engine::new(data(), tables()).unwrap()
}

/// Built once, then cloned: finding the mid gear takes a while.
pub fn new_locomotive() -> Locomotive {
    static READY: OnceLock<Locomotive> = OnceLock::new();
    READY
        .get_or_init(|| Locomotive::new(data(), tables()).unwrap())
        .clone()
}

/// Dry steam of a boiler of the given pressure, the handle and the gear as given.
pub fn on_steam(pressure: f64, superheater: f64, regulator: f64, reverser: f64) -> EngineInput {
    let steam = tables().saturation(pressure);
    EngineInput {
        regulator,
        reverser,
        cylinder_cocks: false,
        boiler_pressure: pressure,
        steam_volume: steam.vapour_volume,
        steam_enthalpy: steam.vapour_enthalpy,
        superheater_temperature: superheater,
        smokebox_pressure: 1.0e5,
    }
}

#[track_caller]
pub fn assert_close(value: f64, reference: f64, tolerance: f64) {
    let error = (value - reference).abs() / reference.abs();
    assert!(
        error <= tolerance,
        "{value} is not {reference} within {tolerance}, but {error:.2e} off"
    );
}
