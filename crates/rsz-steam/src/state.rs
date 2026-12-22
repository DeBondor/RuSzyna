// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/steam/engine.h, physics/steam/engine.cpp,
// physics/steam/boiler.h, physics/steam/locomotive.h
//! What changes in a locomotive as it runs: plain data to save, send and put back.
//!
//! A locomotive given back its state goes on to the bit as the one the state was taken from.

use serde::{Deserialize, Serialize};

use crate::boiler::BoilerOutput;
use crate::parameters::Ambient;
use crate::properties::{Fluid, Saturated, SteamTables, Upstream};
use crate::valve_gear::{GearSolution, ValvePosition};

/// A state which isn't one of a locomotive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the state of the {0} holds a figure no locomotive has")]
pub struct StateError(pub &'static str);

/// A space of steam in equilibrium, known by its mass, internal energy and volume.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ControlVolume {
    /// kg.
    pub mass: f64,
    /// J, internal.
    pub energy: f64,
    /// m^3.
    pub volume: f64,
    /// The steam in it.
    pub steam: Fluid,
    /// m^3/kg.
    pub specific_volume: f64,
}

impl ControlVolume {
    /// A space filled with steam of the given pressure and temperature.
    pub fn filled(tables: &SteamTables, volume: f64, pressure: f64, temperature: f64) -> Self {
        let mut space = Self {
            mass: 0.0,
            energy: 0.0,
            volume,
            steam: Fluid {
                pressure: 0.0,
                temperature: 0.0,
                dryness: 1.0,
                enthalpy: 0.0,
            },
            specific_volume: 0.0,
        };
        space.fill(tables, pressure, temperature, 1.0);
        space
    }

    /// Fills the volume with steam of the given pressure and temperature; at or under saturation (0 for short) with wet
    /// steam of the given dryness.
    pub fn fill(&mut self, tables: &SteamTables, pressure: f64, temperature: f64, dryness: f64) {
        let line = tables.saturation(pressure);
        let (energy, volume) = if temperature > line.temperature {
            let dry = tables.superheated_steam(pressure, temperature);
            (dry.energy, dry.volume)
        } else {
            (
                line.liquid_energy + dryness * (line.vapour_energy - line.liquid_energy),
                line.liquid_volume + dryness * (line.vapour_volume - line.liquid_volume),
            )
        };
        self.mass = self.volume / volume;
        self.energy = self.mass * energy;
        self.update(tables);
    }

    /// Works the pressure, temperature and dryness out of the mass, energy and volume.
    pub fn update(&mut self, tables: &SteamTables) {
        self.specific_volume = self.volume / self.mass;
        let last = self.steam.pressure;
        self.steam = tables.state_from_energy_and_volume(
            self.energy / self.mass,
            self.specific_volume,
            (last > 0.0).then_some(last),
        );
    }

    pub(crate) fn upstream(&self) -> Upstream {
        Upstream {
            pressure: self.steam.pressure,
            volume: self.specific_volume,
            dryness: self.steam.dryness,
        }
    }

    fn is_sane(&self) -> bool {
        (1.0e-7..1.0e4).contains(&self.mass)
            && self.energy.abs() < 1.0e12
            && (1.0e-6..1.0e3).contains(&self.volume)
            && (1.0e-6..1.0e9).contains(&self.specific_volume)
            && (1.0e3..1.0e8).contains(&self.steam.pressure)
            && is_temperature(self.steam.temperature)
            && (0.0..=1.0).contains(&self.steam.dryness)
            && self.steam.enthalpy.abs() < 1.0e12
    }
}

fn is_temperature(value: f64) -> bool {
    (1.0..1.0e4).contains(&value)
}

/// The state of [`crate::Engine`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EngineState {
    /// The angle of the right crank, 0..2 pi.
    pub crank: f64,
    /// The superheater, the steam pipes and both steam chests.
    pub chest: ControlVolume,
    /// The exhaust passages.
    pub exhaust: ControlVolume,
    /// Right front, right back, left front, left back.
    pub chambers: [ControlVolume; 4],
    /// Of the skin of the walls the steam touches, K.
    pub wall_temperature: [f64; 4],
    /// Of the cylinder castings, K.
    pub block_temperature: [f64; 2],
    /// Where the solutions of the two valve gears go on from.
    pub gear_solutions: [GearSolution; 2],
    /// The two valve gears, right and left, as the last substep solved them.
    pub gears: [ValvePosition; 2],
    /// Whether the exhaust ports of the four ends were open in the last substep, for hearing them open.
    pub exhausting: [bool; 4],
}

impl EngineState {
    /// Whether an engine can go on from it.
    pub fn validate(&self) -> Result<(), StateError> {
        let gears = self.gears.iter().all(|gear| {
            [gear.valve, gear.die_block, gear.link, gear.lever, gear.crosshead]
                .iter()
                .all(|value| value.is_finite())
        });
        let good = self.crank.abs() < 100.0
            && self.chest.is_sane()
            && self.exhaust.is_sane()
            && self.chambers.iter().all(ControlVolume::is_sane)
            && self.wall_temperature.into_iter().all(is_temperature)
            && self.block_temperature.into_iter().all(is_temperature)
            && self.gear_solutions.iter().all(GearSolution::is_finite)
            && gears;
        good.then_some(()).ok_or(StateError("engine"))
    }
}

/// The state of [`crate::Boiler`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoilerState {
    /// Of water and steam, kg.
    pub mass: f64,
    /// J, of them and of the steel heated with them.
    pub energy: f64,
    /// Pa absolute.
    pub pressure: f64,
    /// m^3.
    pub water_volume: f64,
    /// Of the contents.
    pub dryness: f64,
    /// The saturation line at the pressure.
    pub line: Saturated,
    /// kg on the grate.
    pub fuel_mass: f64,
    /// kg on the grate.
    pub clinker_mass: f64,
    /// K, of the metal of the superheater.
    pub superheater_temperature: f64,
    /// kg/s through the grate, following the draught.
    pub air_flow: f64,
    /// Whether the safety valves are blowing.
    pub safety_valves_open: bool,
    /// Whether the lead of the fusible plug has gone, for good.
    pub fusible_plug_melted: bool,
    /// What the last step gave: the engine takes the steam as it left the boiler then.
    pub last: BoilerOutput,
}

impl BoilerState {
    /// Whether a boiler can go on from it.
    pub fn validate(&self) -> Result<(), StateError> {
        let line = &self.line;
        let volumes = [line.liquid_volume, line.vapour_volume];
        let heats = [
            line.liquid_energy,
            line.vapour_energy,
            line.liquid_enthalpy,
            line.vapour_enthalpy,
            line.liquid_entropy,
            line.vapour_entropy,
        ];
        let good = (0.1..1.0e7).contains(&self.mass)
            && self.energy.abs() < 1.0e15
            && (1.0e3..1.0e8).contains(&self.pressure)
            && self.water_volume.abs() < 1.0e6
            && self.dryness.is_finite()
            && is_temperature(line.temperature)
            && volumes.iter().all(|value| (1.0e-6..1.0e3).contains(value))
            && line.vapour_volume > line.liquid_volume
            && heats.iter().all(|value| value.abs() < 1.0e9)
            && (0.0..1.0e6).contains(&self.fuel_mass)
            && (0.0..1.0e6).contains(&self.clinker_mass)
            && is_temperature(self.superheater_temperature)
            && (0.0..1.0e3).contains(&self.air_flow)
            && self.last.is_finite()
            && (0.0..=1.0).contains(&self.last.dryness_taken)
            && self.last.enthalpy_taken.abs() < 1.0e9
            // the dampers slammed shut on a fire in full draught give hundreds of MPa for a moment, as in the C++
            && self.last.smokebox_vacuum.abs() < 1.0e10;
        good.then_some(()).ok_or(StateError("boiler"))
    }
}

/// What the tender and the sandboxes hold, kg.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stores {
    /// Of the tender.
    pub water: f64,
    /// Of the tender.
    pub coal: f64,
    /// In the boxes of the locomotive.
    pub sand: f64,
}

impl Stores {
    /// Whether they are amounts.
    pub fn validate(&self) -> Result<(), StateError> {
        [self.water, self.coal, self.sand]
            .iter()
            .all(|store| (0.0..1.0e9).contains(store))
            .then_some(())
            .ok_or(StateError("stores"))
    }
}

/// The state of [`crate::Locomotive`]: some 1.2 kB in a binary format.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocomotiveState {
    /// The engine.
    pub engine: EngineState,
    /// The boiler.
    pub boiler: BoilerState,
    /// The stores.
    pub stores: Stores,
    /// The air it stands in.
    pub ambient: Ambient,
}

impl LocomotiveState {
    /// Whether a locomotive can go on from it.
    pub fn validate(&self) -> Result<(), StateError> {
        self.engine.validate()?;
        self.boiler.validate()?;
        self.stores.validate()?;
        self.ambient.validate().map_err(|_| StateError("air"))
    }
}
