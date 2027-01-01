// SPDX-License-Identifier: MPL-2.0
//! The steam locomotive: `rsz_steam` as the engine of a vehicle.
//!
//! The original has the model (`physics/steam/`) and no way from it into its vehicle: `EngineType=SteamEngine` is there an
//! engine without a model, which gives no force. Here a definition with `SteamLocomotive:`
//! ([`rsz_vehicle_def::fiz::Steam`]) is driven by its cylinders, and one without stays what it is in the original.
//!
//! - The levers are [`SteamLever`]s, moved by [`crate::VehicleCommand::SteamLever`], and the controllers and the reverser of the
//!   vehicle too ([`levers`]).
//! - The steam for the air pump, the generator and the heating goes by the compressor, the converter and the heating of the
//!   vehicle. The breaker of its main circuit is the valve they get it through: open, that is closed as a breaker, as long as the
//!   boiler has the pressure to work them, without anybody's hand.
//! - The water and the coal are on the vehicle or in the tender coupled to it, whose mass they are a part of.
//! - What the engine keeps is [`SteamState`], and what is shown and heard of it [`SteamReadings`]. Where its rods are
//!   [`rod_places`] tells.

pub mod levers;
pub mod rods;
pub mod state;

use std::sync::Arc;

use rsz_core::{End, VehicleId};
use rsz_steam::{
    Ambient, Environment, LONGEST_STEP, Locomotive, LocomotiveOutput, LocomotiveState, ParameterError,
    Parameters, SteamTables,
};
use rsz_vehicle_def::fiz::{Couplings, EngineKind, TenderPlace};
use serde::{Deserialize, Serialize};

use super::electric::set_force;
use crate::body::mass;
use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::state::VehicleState;
use crate::types::TWO_PI;

pub use levers::{MOST_BLOWN_DOWN, MOST_SHOVELLED, SteamLever, follow_controllers};
pub use rods::{RodPlaces, rod_places};
pub use state::{SteamReadings, SteamState, TenderStores};

/// 0 degrees C \[K\].
const FREEZING: f64 = 273.15;
/// Pa in a hPa, the unit of the reports of the weather.
const HECTOPASCAL: f64 = 100.0;
/// The heat of the water which runs off a heated coach at the boiling point \[J/kg\]: 100 K over the ice, by the heat of water the
/// model feeds its boiler with.
const RUN_OFF: f64 = 4186.0 * 100.0;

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

/// A definition with `EngineType=SteamEngine` given the figures of its engine, as `SteamLocomotive:` gives them; another kind of
/// vehicle stays as it is.
pub fn with_engine(definition: Arc<VehicleDefinition>, engine: SteamEngine) -> Arc<VehicleDefinition> {
    if definition.engine() != EngineKind::SteamEngine {
        return definition;
    }
    let mut definition = Arc::unwrap_or_clone(definition);
    definition.steam = Some(engine);
    Arc::new(definition)
}

/// The steam engine of a vehicle just put down, or the stores of a tender; none for any other vehicle.
pub(super) fn initial(definition: &VehicleDefinition) -> Option<Box<SteamState>> {
    let engine = definition.steam.as_ref();
    let tender = definition.fiz.steam_tender.as_ref().map(|full| TenderStores {
        water: full.water,
        coal: full.coal,
    });
    if engine.is_none() && tender.is_none() {
        return None;
    }
    let mut readings = engine
        .map(|engine| SteamReadings::standing(&engine.ready))
        .unwrap_or_default();
    if let Some(stores) = tender.filter(|_| engine.is_none()) {
        (readings.tender_water, readings.tender_coal) = (stores.water, stores.coal);
    }
    Some(Box::new(SteamState {
        locomotive: engine.map(|engine| engine.ready.state()),
        tender,
        readings,
        ..SteamState::default()
    }))
}

/// Whether the water and the coal are in a vehicle coupled to the locomotive.
fn has_coupled_tender(definition: &VehicleDefinition) -> bool {
    let steam = definition.fiz.steam.as_ref();
    steam.is_some_and(|steam| steam.tender == TenderPlace::Coupled)
}

/// What a vehicle weighs without its load and its rotating masses \[kg\], if that changes with its water and its coal: a steam
/// locomotive with the figures of its engine, or a tender.
pub(crate) fn mass_without_load(definition: &VehicleDefinition, state: &VehicleState) -> Option<f64> {
    let steam = state.diesel.steam.as_ref()?;
    let mut mass = match (&definition.steam, &steam.locomotive) {
        (Some(engine), Some(locomotive)) => {
            let figures = engine.parameters();
            let own = locomotive.locomotive_mass(figures);
            if has_coupled_tender(definition) {
                own
            } else {
                own + locomotive.tender_mass(figures)
            }
        }
        _ => definition.fiz.body.empty_mass,
    };
    if let Some(stores) = steam.tender {
        mass += stores.water + stores.coal;
    }
    Some(mass)
}

/// The tender coupled to a vehicle: the one behind it, or the one ahead.
fn coupled_tender(turn: &Turn<'_, '_>) -> Option<(VehicleId, TenderStores)> {
    [End::Rear, End::Front].into_iter().find_map(|end| {
        let other = turn.coupled(end)?;
        let joined = turn.state().couplers[end].couplings.has(Couplings::COUPLER);
        let stores = other.state.diesel.steam.as_ref()?.tender?;
        joined.then_some((other.id, stores))
    })
}

/// The steam engine goes a step on with the wheels at their speed, and its force at the rims goes to the vehicle. `None`
/// for a vehicle without the figures of one: then nothing changes.
pub fn steam_traction_force(turn: &mut Turn<'_, '_>, dt: f64) -> Option<LocomotiveOutput> {
    turn.definition().steam.as_ref()?;
    let tender = has_coupled_tender(turn.definition()).then(|| coupled_tender(turn));
    let pressure = turn.vehicle().input.air_pressure;

    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let engine = definition.steam.as_ref()?;
    follow_controllers(definition, state);
    let mut locomotive = (*engine.ready).clone();
    let mut steam = state.diesel.steam.take().unwrap_or_default();
    if let Some(kept) = steam.locomotive.take() {
        // a state no locomotive has, of a broken saved game, is dropped for that of a new one
        let _ = locomotive.restore(kept);
    }
    if let Some(tender) = tender {
        // the pipes and the shovel reach into the tender there is; without one there is nothing
        let stores = tender.map(|(_, stores)| stores).unwrap_or_default();
        (locomotive.stores.water, locomotive.stores.coal) = (stores.water, stores.coal);
    }
    let air = Ambient {
        temperature: FREEZING + f64::from(own.settings.air_temperature),
        pressure: pressure.map_or(Ambient::default().pressure, |given| given * HECTOPASCAL),
    };
    // air nothing could stand in is left out
    let _ = locomotive.set_ambient(air);

    let on = |works: bool| if works { 1.0 } else { 0.0 };
    let mut controls = state.diesel.steam_controls;
    controls.air_pump = f64::max(controls.air_pump, on(state.air.supply.compressor.running));
    controls.generator |= state.electrics.converter.running;
    controls.sanding |= state.body.sand.dosing;
    if state.electrics.heating.on {
        controls.train_heating += heating_steam(definition, &locomotive.state());
    }
    let environment = Environment {
        // the wind along the vehicle is that to its front
        relative_speed: state.body.velocity - state.body.weather.wind_along,
    };
    let wheels = state.body.wheels.revolutions;
    let mut output = locomotive.step(dt.min(LONGEST_STEP), TWO_PI * wheels, &controls, &environment);
    steam.readings.take(&output, &locomotive);
    let mut left = dt - LONGEST_STEP;
    while left > 0.0 {
        output = locomotive.step(left.min(LONGEST_STEP), TWO_PI * wheels, &controls, &environment);
        steam.readings.take(&output, &locomotive);
        left -= LONGEST_STEP;
    }

    let stores = locomotive.stores;
    state.traction.main.line_breaker.closed = locomotive.boiler.takes_feed();
    steam.locomotive = Some(locomotive.state());
    state.diesel.steam = Some(steam);
    set_force(definition, state, output.rim_force);
    state.traction.revolutions = wheels;
    state.traction.crank_angle = output.crank_angle;
    state.traction.engine_power = output.rim_power;
    let sand = &mut state.body.sand;
    sand.amount = stores.sand;
    sand.dosing &= stores.sand > 0.0;
    mass::compute_mass(definition, state, own.settings);
    if let Some(Some((id, _))) = tender {
        turn.on(id, |turn| {
            let own = turn.own();
            if let Some(steam) = &mut own.state.diesel.steam {
                steam.tender = Some(TenderStores {
                    water: stores.water,
                    coal: stores.coal,
                });
                (steam.readings.tender_water, steam.readings.tender_coal) = (stores.water, stores.coal);
            }
            mass::compute_mass(own.definition, own.state, own.settings);
        });
    }
    Some(output)
}

/// The steam the train is heated with \[kg/s\]: it gives the power of `HeatingP` turning to water, which runs off at the boiling
/// point.
fn heating_steam(definition: &VehicleDefinition, state: &LocomotiveState) -> f64 {
    let heat = state.boiler.last.enthalpy_taken - RUN_OFF;
    if heat > 0.0 {
        1000.0 * definition.fiz.heating.power.max(0.0) / heat
    } else {
        0.0
    }
}

/// Fills or empties the stores: of the tender the vehicle is or has, and the sand \[kg\]. Whether it has any.
pub fn set_stores(turn: &mut Turn<'_, '_>, water: f64, coal: f64, sand: f64) -> bool {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let Some(steam) = &mut state.diesel.steam else {
        return false;
    };
    let held = |value: f64, most: f64| value.clamp(0.0, most.max(0.0));
    if let (Some(engine), Some(locomotive)) = (&definition.steam, &mut steam.locomotive) {
        let full = &engine.parameters().auxiliaries;
        locomotive.stores.sand = held(sand, full.sand_capacity);
        state.body.sand.amount = locomotive.stores.sand;
        if !has_coupled_tender(definition) {
            locomotive.stores.water = held(water, full.tender_water);
            locomotive.stores.coal = held(coal, full.tender_coal);
        }
    }
    if let (Some(full), Some(stores)) = (&definition.fiz.steam_tender, &mut steam.tender) {
        stores.water = held(water, full.water);
        stores.coal = held(coal, full.coal);
    }
    mass::compute_mass(definition, state, own.settings);
    true
}
