// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/diesel.cpp, physics/components/selective.cpp
//! The diesel engine with its cooling, pumps, gearbox, torque converter, retarder and generator, and the steam locomotive.
//! **Part C.**
//!
//! | module | what it does |
//! | --- | --- |
//! | [`engine`] | a diesel engine in the step: its start and stop, its fill, the fuel it burns |
//! | [`pumps`] | the pumps of the fuel, the oil and the water, the water heater, and their switches |
//! | [`heat`] | the temperatures, the radiators with their fans and shutters |
//! | [`guard`] | the protections of an engine with the selective excitation, and its starter |
//! | `gearbox`, `momentum`, `converter`, `retarder` | an engine which drives the wheels: the clutch, the gears, the hydraulic transmission |
//! | [`rows`] | what a position of the controller of a diesel-electric gives, the range of the revolutions |
//! | `revolutions`, [`governor`] | the revolutions of a diesel-electric: by a ramp, or by the balance of its moments |
//! | [`electric`], [`generator`] | its force: by the hyperbola of its power, or by the characteristic of its generator |
//! | `circuit_step` | the step which feeds its main circuit by its own parts, of [`crate::traction::circuits`] |
//! | `dynamic_brake` | its dynamic brake |
//! | [`steam`] | the steam locomotive of `rsz_steam` |
//!
//! The revolutions of every engine are in [`crate::traction::state::TractionState::revolutions`]; its running is its line
//! breaker, as in the original.

mod circuit_step;
mod converter;
mod dynamic_brake;
pub mod electric;
pub mod engine;
mod gearbox;
pub mod generator;
pub mod governor;
pub mod guard;
pub mod heat;
mod momentum;
pub(crate) mod numbers;
pub mod pumps;
mod retarder;
mod revolutions;
pub mod rows;
pub mod state;
pub mod steam;
#[cfg(test)]
mod tests;

use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::settings::Settings;
use state::{DieselEngine, DieselState};

pub use circuit_step::{circuit_force_shares, electric_circuit_step};
pub use dynamic_brake::{apply_dynamic_brake, update_dynamic_brake};
pub use electric::electric_traction_force;
pub use engine::{electric_fuel, engine_traction_force, update, update_engine_revolutions};
pub use guard::emergency_excitation_switch;
pub use heat::{cooling_switch, heat_set};
pub use pumps::{
    fuel_pump_switch, fuel_pump_switch_off, oil_pump_switch, oil_pump_switch_off, water_circuits_link_switch,
    water_heater_breaker_switch, water_heater_switch, water_pump_breaker_switch, water_pump_switch,
    water_pump_switch_off,
};
pub use revolutions::electric_target_revolutions;
pub use steam::steam_traction_force;

/// The parts of the diesel engine which aren't written yet: none.
pub const UNPORTED: &[&str] = &[];

/// The engine of a vehicle as it is put down: warm and ready to start.
pub(crate) fn initial(definition: &VehicleDefinition, _settings: &Settings) -> DieselState {
    let mut state = DieselState {
        cooling: definition.cooling.is_some().then(heat::warm),
        steam: definition
            .steam
            .as_ref()
            .map(|engine| Box::new(engine.ready().state())),
        ..DieselState::default()
    };
    let config = &definition.fiz.diesel;
    if definition.engine() == rsz_vehicle_def::fiz::EngineKind::DieselEngine {
        state.engine = DieselEngine {
            governor_min: config.min_revolutions * 0.98,
            ..state.engine
        };
    }
    // the speed the lock-up clutch goes in at in the definition is where it starts from; it moves at the speed the
    // converter fills at
    state.converter.lockup_rate = config
        .torque_converter
        .as_ref()
        .map_or(1.0, |converter| converter.lockup_rate);
    state
}

/// What the revolutions of the engine are worked out with, for the force after them (`UpdateEngineRevolutions`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Transmission {
    /// The revolutions a diesel-electric is to have \[1/s\], 0 for the other engines.
    pub revolutions: f64,
    /// The ratio of the gears now (`dtrans`).
    pub ratio: f64,
    /// The moment at the shaft \[N m\] (`dmoment`).
    pub moment: f64,
}

/// The revolutions of the engine against its highest ones, 0 to 1; 1 for a vehicle whose engine isn't a diesel
/// (`EngineRPMRatio`).
pub fn engine_rpm_ratio(turn: &mut Turn<'_, '_>) -> f64 {
    rows::engine_rpm_ratio(turn.definition(), turn.state())
}
