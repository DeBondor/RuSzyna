// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/diesel.cpp, physics/components/selective.cpp
//! The diesel engine with its cooling, pumps, gearbox, torque converter, retarder and generator, and the steam locomotive.
//! **Part C.**
//!
//! What is to be ported into this directory:
//!
//! | C++ | what |
//! | --- | --- |
//! | `diesel.cpp` | everything: the engine with a gearbox (`dizel_*`, `hydro_*`), the diesel-electric (`DieselElectric*`, `diesel*`), its dynamic brake, the temperatures (`dizel_Heat`), the pumps and the heater |
//! | `dieselengine.h`, `devices.h` | the methods; what they keep is in [`state`] |
//! | `dieselgenerator.*`, `dieselgovernor.*` | the main generator by its characteristic, the governor |
//! | `dieselcooling.*` | built already in `rsz_dynamics::diesel_cooling`: link it (`heatBalanceCooling` of `selective.cpp`) |
//! | `selective.cpp` | the protections of the engine and the starter, the emergency excitation, the switches of the cooling |
//! | `physics/steam/` | built already in `rsz_steam`: link it to [`state::DieselState::steam`] and [`state::DieselState::steam_controls`] |
//!
//! The circuits by their own parts (`DieselElectricMainCircuit`) are of part A, in [`crate::traction::circuits`]; the step
//! which feeds them, `DieselElectricCircuitStep`, is here.

pub mod state;

use rsz_dynamics::diesel_cooling::DieselCooling;

use crate::definition::VehicleDefinition;
use crate::settings::Settings;
use crate::types::{CoolingSwitchKind, Scope};
use crate::unported::unported;
use state::DieselState;

/// The engine of a vehicle as it is put down.
pub(crate) fn initial(definition: &VehicleDefinition, settings: &Settings) -> DieselState {
    DieselState {
        cooling: definition
            .cooling
            .is_some()
            .then(|| DieselCooling::at(f64::from(settings.air_temperature))),
        ..DieselState::default()
    }
}

/// What the revolutions of the engine are worked out with, for the force after them (`UpdateEngineRevolutions`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Transmission {
    /// The revolutions of the engine or of the motors \[1/s\].
    pub revolutions: f64,
    /// The ratio of the gears now (`dtrans`).
    pub ratio: f64,
    /// The moment at the shaft \[N m\] (`dmoment`).
    pub moment: f64,
}

unported! {
    steps {
        /// The revolutions of the engine in the step, with the ratio and the moment of its transmission.
        "diesel.cpp: UpdateEngineRevolutions" fn update_engine_revolutions(dt: f64) -> Transmission = Transmission::default();
        /// A diesel engine with a gearbox in the step. Returns whether a relay clicked.
        "diesel.cpp: dizel_Update" fn update(dt: f64) -> bool = false;
        /// Its tractive force, into [`crate::traction::state::TractionState::force`].
        "diesel.cpp: DieselEngineTractionForce" fn engine_traction_force(dt: f64, transmission: Transmission) -> () = ();
        /// The force of a diesel-electric, by the power asked for.
        "diesel.cpp: DieselElectricTractionForce" fn electric_traction_force(demand: f64, dt: f64) -> () = ();
        /// The step of the main circuit by its own parts.
        "diesel.cpp: DieselElectricCircuitStep" fn electric_circuit_step(dt: f64) -> () = ();
        /// The revolutions a diesel-electric is to have \[1/s\].
        "diesel.cpp: DieselElectricTargetRevolutions" fn electric_target_revolutions() -> f64 = 0.0;
        /// The fuel a diesel-electric burns.
        "diesel.cpp: DieselElectricFuel" fn electric_fuel(dt: f64) -> () = ();
        /// The dynamic brake follows its demand.
        "diesel.cpp: update_dieselelectric_dynamic_brake" fn update_dynamic_brake(dt: f64) -> () = ();
        /// The force of the dynamic brake.
        "diesel.cpp: apply_dieselelectric_dynamic_brake" fn apply_dynamic_brake(dt: f64) -> () = ();
        /// The revolutions of the engine against its idle and its full ones, 0 to 1.
        "diesel.cpp: EngineRPMRatio" fn engine_rpm_ratio() -> f64 = 0.0;
        /// The share of the force each wheelset carries, from the motors of the circuit; `None` with no circuit in charge.
        "diesel.cpp: circuitForceShares" fn circuit_force_shares() -> Option<Vec<f64>> = None;
    }
    commands {
        /// [`crate::VehicleCommand::FuelPumpSwitch`].
        "diesel.cpp: FuelPumpSwitch" fn fuel_pump_switch(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::FuelPumpSwitchOff`].
        "diesel.cpp: FuelPumpSwitchOff" fn fuel_pump_switch_off(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::OilPumpSwitch`].
        "diesel.cpp: OilPumpSwitch" fn oil_pump_switch(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::OilPumpSwitchOff`].
        "diesel.cpp: OilPumpSwitchOff" fn oil_pump_switch_off(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::WaterPumpBreakerSwitch`].
        "diesel.cpp: WaterPumpBreakerSwitch" fn water_pump_breaker_switch(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::WaterPumpSwitch`].
        "diesel.cpp: WaterPumpSwitch" fn water_pump_switch(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::WaterPumpSwitchOff`].
        "diesel.cpp: WaterPumpSwitchOff" fn water_pump_switch_off(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::WaterHeaterBreakerSwitch`].
        "diesel.cpp: WaterHeaterBreakerSwitch" fn water_heater_breaker_switch(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::WaterHeaterSwitch`].
        "diesel.cpp: WaterHeaterSwitch" fn water_heater_switch(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::WaterCircuitsLinkSwitch`].
        "diesel.cpp: WaterCircuitsLinkSwitch" fn water_circuits_link_switch(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::CoolingSwitch`].
        "selective.cpp: CoolingSwitch" fn cooling_switch(which: CoolingSwitchKind, on: bool);
        /// [`crate::VehicleCommand::EmergencyExcitationSwitch`].
        "selective.cpp: EmergencyExcitationSwitch" fn emergency_excitation_switch(on: bool);
        /// [`crate::VehicleCommand::DieselHeatSet`].
        "diesel.cpp: dizel_HeatSet" fn heat_set(value: f32);
    }
}
