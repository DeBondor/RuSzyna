// SPDX-License-Identifier: MPL-2.0
//! Steam locomotives: a crank-angle-resolved model of a two-cylinder simple-expansion locomotive, a port of
//! `physics/steam/` of MaSzyna (`docs/steam_detailed.md` there).
//!
//! [`Locomotive::step`] takes the angular velocity of the driving wheels and the [`Controls`] of the driver and the
//! fireman, and gives the force at the rims, the state of the boiler, the water and coal used and the [`Effects`] for the
//! sounds and the smoke. Adhesion, slip, resistances and brakes stay with the vehicle.
//!
//! ```
//! use std::sync::Arc;
//! use rsz_steam::{Controls, Environment, Locomotive, Parameters, SteamTables};
//!
//! let tables = Arc::new(SteamTables::new()); // one for all the locomotives
//! let mut pt31 = Locomotive::new(Arc::new(Parameters::default()), tables)?;
//! let controls = Controls { regulator: 0.4, reverser: 1.0, ..Controls::default() };
//! let output = pt31.step(0.01, 0.0, &controls, &Environment::default());
//! assert!(output.rim_force.is_finite());
//! # Ok::<(), rsz_steam::ParameterError>(())
//! ```

mod boiler;
mod effects;
mod engine;
mod fire;
mod if97;
mod locomotive;
mod math;
mod parameters;
mod properties;
mod state;
mod valve_events;
mod valve_gear;

pub use boiler::{Boiler, BoilerInput, BoilerOutput, Combustion};
pub use effects::Effects;
pub use engine::{Beats, Engine, EngineInput, EngineOutput};
pub use locomotive::{Controls, Environment, Locomotive, LocomotiveOutput};
pub use parameters::{
    Ambient, AuxiliaryParameters, BoilerParameters, CylinderParameters, DraughtParameters, FuelParameters,
    LONGEST_STEP, ParameterError, Parameters, RegulatorParameters, STANDARD_ATMOSPHERE,
    SuperheaterParameters, ValveGearParameters,
};
pub use properties::{
    BAR, Fluid, KELVIN, Orifice, Saturated, SteamTables, Superheated, TECHNICAL_ATMOSPHERE, Upstream,
    isentropic_exponent, orifice_flow,
};
pub use state::{BoilerState, ControlVolume, EngineState, LocomotiveState, StateError, Stores};
pub use valve_events::{TIMING_STEPS, ValveEvents, valve_timing, weighshaft_for_cutoff};
pub use valve_gear::{
    GearSolution, PortOpenings, RodPlaces, ValveGear, ValvePosition, mid_gear, reverser_position,
    weighshaft_angle,
};
