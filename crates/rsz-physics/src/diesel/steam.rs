// SPDX-License-Identifier: MPL-2.0
//! The steam locomotive: `rsz_steam` as the engine of a vehicle.
//!
//! The original has the model (`physics/steam/`) and no way from it into its vehicle: `EngineType=SteamEngine` is there an
//! engine without a model, which gives no force. So nothing here acts on a vehicle of the game files, none of which has the
//! figures of such an engine. A definition given them by [`with_engine`] is driven by its cylinders: the levers are
//! [`crate::VehicleCommand::SteamControls`], what the engine keeps is [`super::state::DieselState::steam`].

use std::sync::Arc;

use rsz_steam::{
    Ambient, Environment, Locomotive, LocomotiveOutput, ParameterError, Parameters, SteamTables,
};
use rsz_vehicle_def::fiz::EngineKind;
use serde::{Deserialize, Serialize};

use super::electric::set_force;
use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::types::TWO_PI;

/// 0 degrees C \[K\].
const FREEZING: f64 = 273.15;

/// The steam engine of a kind of locomotive, shared by all of them. It is written down as its [`Parameters`].
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(try_from = "Box<Parameters>", into = "Box<Parameters>")]
pub struct SteamEngine {
    /// A locomotive just made, in steam and with full stores. Its valve gear takes too long to solve for every step, so each
    /// one goes on from a copy of this with the state of the vehicle.
    ready: Arc<Locomotive>,
}

impl SteamEngine {
    /// The engine of these figures. The tables are the same for all of them.
    pub fn new(parameters: Parameters, tables: Arc<SteamTables>) -> Result<Self, ParameterError> {
        Ok(Self {
            ready: Arc::new(Locomotive::new(Arc::new(parameters), tables)?),
        })
    }

    /// Its figures.
    pub fn parameters(&self) -> &Parameters {
        self.ready.parameters()
    }

    /// The locomotive ready to go, whose state a new vehicle has.
    pub(super) fn ready(&self) -> &Locomotive {
        &self.ready
    }
}

impl PartialEq for SteamEngine {
    fn eq(&self, other: &Self) -> bool {
        self.parameters() == other.parameters()
    }
}

impl TryFrom<Box<Parameters>> for SteamEngine {
    type Error = ParameterError;

    fn try_from(parameters: Box<Parameters>) -> Result<Self, ParameterError> {
        Self::new(*parameters, Arc::new(SteamTables::new()))
    }
}

impl From<SteamEngine> for Box<Parameters> {
    fn from(engine: SteamEngine) -> Self {
        Self::new(engine.parameters().clone())
    }
}

/// A definition with `EngineType=SteamEngine` given the figures of its engine; another kind of vehicle stays as it is.
pub fn with_engine(definition: Arc<VehicleDefinition>, engine: SteamEngine) -> Arc<VehicleDefinition> {
    if definition.engine() != EngineKind::SteamEngine {
        return definition;
    }
    let mut definition = Arc::unwrap_or_clone(definition);
    definition.steam = Some(engine);
    Arc::new(definition)
}

/// The steam engine goes a step on with the wheels at their speed, and its force at the rims goes to the vehicle. `None`
/// for a vehicle without the figures of one: then nothing changes.
pub fn steam_traction_force(turn: &mut Turn<'_, '_>, dt: f64) -> Option<LocomotiveOutput> {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let engine = definition.steam.as_ref()?;
    let mut locomotive = engine.ready().clone();
    if let Some(kept) = state.diesel.steam.take() {
        // a state no locomotive has, of a broken saved game, is dropped for that of a new one
        let _ = locomotive.restore(*kept);
    }
    // the air of the simulation has no pressure of its own; one nothing could stand in is left out
    let _ = locomotive.set_ambient(Ambient {
        temperature: FREEZING + f64::from(own.settings.air_temperature),
        ..Ambient::default()
    });
    let wheels = state.body.wheels.revolutions;
    let output = locomotive.step(
        dt,
        TWO_PI * wheels,
        &state.diesel.steam_controls,
        &Environment {
            relative_speed: state.body.velocity,
        },
    );
    state.diesel.steam = Some(Box::new(locomotive.state()));
    set_force(definition, state, output.rim_force);
    state.traction.revolutions = wheels;
    state.traction.crank_angle = output.crank_angle;
    state.traction.engine_power = output.rim_power;
    Some(output)
}
