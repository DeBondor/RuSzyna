// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/steam/boiler.cpp
//! The fire on the grate and the heat its gases give on their way through the firebox, the tubes and the flues with the
//! superheater in them. Units: SI, temperatures in K, the heat in W.

use std::f64::consts::{FRAC_PI_4, PI};

use serde::{Deserialize, Serialize};

use crate::math::Math;
use crate::parameters::{BoilerParameters, FuelParameters, Parameters, SuperheaterParameters};
use crate::properties::{KELVIN, STEFAN_BOLTZMANN};

/// J/(kg K).
pub(crate) const AIR_GAS_CONSTANT: f64 = 287.0;
/// m, of fuel bed that takes the oxygen of the air.
const BED_OXYGEN_DEPTH: f64 = 0.05;
/// s, a bed burns away in at the soonest.
const BURNING_TIME: f64 = 600.0;
const MAX_UNBURNT: f64 = 0.45;
/// Of the heat, the most a fire short of air loses.
const MAX_MONOXIDE_LOSS: f64 = 0.6;
const WALL_TEMPERATURE_OVER_WATER: f64 = 15.0;
/// W/(m^2 K).
const FIREBOX_CONVECTION: f64 = 25.0;
const SEGMENTS: u32 = 12;

/// What the fire and the gases do for the given flow of air through the grate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Combustion {
    /// m, the thickness of the fuel bed.
    pub layer: f64,
    /// kg/s of coal leaving the bed.
    pub burnt: f64,
    /// kg/s of it burnt, the rest being carried off unburnt.
    pub consumed: f64,
    /// kg/(m^2 h).
    pub firing_rate: f64,
    /// Of the coal burnt.
    pub unburnt_loss: f64,
    /// The air there is by the air needed.
    pub excess_air: f64,
    /// Of the heat, from burning short of air.
    pub monoxide_loss: f64,
    /// W.
    pub fire_heat: f64,
    /// kg/s.
    pub gas_flow: f64,
    /// Of the flame before it gives its heat.
    pub adiabatic_temperature: f64,
    /// Of the gases entering the tubes.
    pub firebox_exit_temperature: f64,
    /// W to the water through the firebox walls.
    pub firebox_heat: f64,
    /// W through the tubes.
    pub tube_heat: f64,
    /// W through the walls of the flues.
    pub flue_heat: f64,
    /// W to the metal of the superheater.
    pub superheater_heat: f64,
    /// Of the gases in the smokebox.
    pub smokebox_temperature: f64,
    /// Pa.
    pub tube_pressure_drop: f64,
    /// Of the gases through the tubes, the rest in the flues.
    pub tube_share: f64,
}

/// The state the fire burns in.
pub(crate) struct Surroundings {
    /// kg on the grate.
    pub fuel_mass: f64,
    /// Of the water.
    pub water_temperature: f64,
    /// Of the metal of the superheater.
    pub superheater_temperature: f64,
    /// Of the air outside.
    pub ambient_pressure: f64,
    /// Of the air outside.
    pub ambient_temperature: f64,
}

/// The air a kg of coal needs, from its elements.
pub(crate) fn air_need(fuel: &FuelParameters) -> f64 {
    11.5 * fuel.carbon + 34.5 * (fuel.hydrogen - fuel.oxygen / 8.0) + 4.3 * fuel.sulphur
}

fn gas_heat_capacity(temperature: f64) -> f64 {
    1005.0 + 0.17 * (temperature - KELVIN)
}

fn gas_viscosity(temperature: f64) -> f64 {
    1.80e-5 * (temperature / 300.0).to_power(0.70)
}

fn gas_conductivity(temperature: f64) -> f64 {
    0.026 * (temperature / 300.0).to_power(0.80)
}

/// 0.72 to the power of 0.3: the Prandtl number of the gases in the formula of Dittus and Boelter.
const PRANDTL_FACTOR: f64 = 0.9061492783765587;

/// The correction of the heat transfer for the entrance of a tube.
fn entrance_factor(diameter: f64, length: f64) -> f64 {
    1.0 + (diameter / length).to_power(0.7)
}

/// The heat transfer coefficient of the gases flowing in a tube of the hydraulic diameter: Dittus and Boelter with the
/// correction for the entrance, and the radiation of the gas.
fn gas_transfer_coefficient(flow: f64, section: f64, diameter: f64, temperature: f64, entrance: f64) -> f64 {
    const LAMINAR: f64 = 3.66;
    const GAS_RADIATION: f64 = 0.05;
    let reynolds = (flow / section * diameter / gas_viscosity(temperature)).max(100.0);
    let nusselt = if reynolds > 2300.0 {
        0.023 * reynolds.to_power(0.8) * PRANDTL_FACTOR * entrance
    } else {
        LAMINAR
    };
    nusselt * gas_conductivity(temperature) / diameter
        + GAS_RADIATION * STEFAN_BOLTZMANN * 4.0 * temperature * temperature * temperature
}

/// The pressure loss factor of gases in a tube: friction after Blasius over its length, and the entrance and exit.
fn tube_loss_factor(flow: f64, section: f64, diameter: f64, temperature: f64, length: f64) -> f64 {
    let reynolds = (flow / section * diameter / gas_viscosity(temperature)).max(500.0);
    0.316 * reynolds.to_power(-0.25) * length / diameter + 1.5
}

/// The bed of fuel on the grate for the air through it: how much coal is burnt, the share carried off unburnt, the air left
/// over and the heat of the fire. The rest of the figures is left at nothing.
fn burn_bed(parameters: &Parameters, fuel_mass: f64, air_need: f64, air_flow: f64, door: f64) -> Combustion {
    let fuel = &parameters.fuel;
    let grate = parameters.boiler.grate_area;
    let layer = fuel_mass / (fuel.bulk_density * grate);
    // the bed takes the oxygen of the air the more of it the deeper it is, and burns away in 10 minutes at the soonest
    let oxygen = 1.0 - (-layer / BED_OXYGEN_DEPTH).exponential();
    let burnt = (oxygen * air_flow / air_need).min(fuel_mass / BURNING_TIME);
    let firing_rate = burnt / grate * 3600.0;
    let unburnt_loss = (fuel.unburnt_loss * firing_rate).min(MAX_UNBURNT);
    let secondary = air_flow * (fuel.secondary_air + 0.6 * door);
    let consumed = burnt * (1.0 - unburnt_loss);
    let excess_air = (air_flow + secondary) / (consumed * air_need).max(1.0e-9);
    let monoxide_loss = ((1.10 - excess_air) / 1.10).clamp(0.0, 1.0) * MAX_MONOXIDE_LOSS;
    Combustion {
        layer,
        burnt,
        consumed,
        firing_rate,
        unburnt_loss,
        excess_air,
        monoxide_loss,
        fire_heat: consumed * fuel.heating_value * (1.0 - monoxide_loss),
        gas_flow: air_flow + secondary + consumed * (1.0 - fuel.ash),
        ..Combustion::default()
    }
}

/// The heat the walls of the firebox take from the gases: the heat the gases give up cooling down from the flame's
/// temperature to the one they leave at is what the walls take, by radiation and convection.
struct FireboxBalance {
    adiabatic: f64,
    wall: f64,
    /// The fourth power of it.
    wall_fourth: f64,
    flow: f64,
    emissivity: f64,
    surface: f64,
}

impl FireboxBalance {
    /// What the walls take, seeing the flame as a well mixed chamber (Hottel, the mean temperature of the flame after
    /// Gurvich).
    fn given(&self, exit: f64) -> f64 {
        let flame = (self.adiabatic * exit).max(1.0).sqrt();
        let radiation =
            STEFAN_BOLTZMANN * self.emissivity * self.surface * (flame.to_power(4.0) - self.wall_fourth);
        radiation + FIREBOX_CONVECTION * self.surface * (exit - self.wall)
    }

    fn excess(&self, exit: f64) -> f64 {
        self.carried(exit) - self.given(exit)
    }

    /// The heat the gases give up cooling down to an exit temperature.
    fn carried(&self, exit: f64) -> f64 {
        self.flow * gas_heat_capacity(0.5 * (self.adiabatic + exit)) * (self.adiabatic - exit)
    }
}

/// Fills in the temperature of the flame, the one the gases leave the firebox at, and the heat its walls take.
fn burn_firebox(parameters: &Parameters, bed: &mut Combustion, water_temperature: f64, ambient: f64) {
    const BISECTIONS: usize = 40;
    const ITERATIONS: usize = 6;
    let mut adiabatic = 1800.0;
    for _ in 0..ITERATIONS {
        adiabatic = ambient + bed.fire_heat / (bed.gas_flow * gas_heat_capacity(0.5 * (adiabatic + ambient)));
    }
    let wall = water_temperature + WALL_TEMPERATURE_OVER_WATER;
    let balance = FireboxBalance {
        adiabatic,
        wall,
        wall_fourth: wall.to_power(4.0),
        flow: bed.gas_flow,
        emissivity: parameters.fuel.flame_emissivity,
        surface: parameters.boiler.firebox_surface,
    };
    let mut low = wall;
    let mut high = adiabatic.max(wall + 1.0);
    for _ in 0..BISECTIONS {
        let middle = 0.5 * (low + high);
        if balance.excess(middle) > 0.0 {
            low = middle;
        } else {
            high = middle;
        }
    }
    let exit = 0.5 * (low + high);
    bed.adiabatic_temperature = adiabatic;
    bed.firebox_exit_temperature = exit;
    // gases so few that they are down to the walls before the end give what they have. The C++ gives the radiation of their flame
    // all the same: over half a megawatt with the dampers shut and next to nothing burning
    let given = if balance.excess(wall) < 0.0 {
        balance.carried(wall)
    } else {
        balance.given(exit)
    };
    bed.firebox_heat = given.max(0.0);
}

/// The gases at the end of the tubes, and the heat given to the water.
struct TubeRun {
    temperature: f64,
    heat: f64,
}

/// The tubes: the gases of a share of the flow through them, in segments, giving their heat to the water.
fn run_tubes(boiler: &BoilerParameters, flow: f64, entry: f64, wall: f64) -> TubeRun {
    let tubes = f64::from(boiler.tubes);
    let section = tubes * FRAC_PI_4 * boiler.tube_bore * boiler.tube_bore;
    let segment = boiler.tube_length / f64::from(SEGMENTS);
    let entrance = entrance_factor(boiler.tube_bore, boiler.tube_length);
    let mut run = TubeRun {
        temperature: entry,
        heat: 0.0,
    };
    for _ in 0..SEGMENTS {
        let coefficient =
            gas_transfer_coefficient(flow, section, boiler.tube_bore, run.temperature, entrance);
        let units = coefficient * tubes * PI * boiler.tube_bore * segment
            / (flow * gas_heat_capacity(run.temperature));
        let next = wall + (run.temperature - wall) * (-units).exponential();
        run.heat += flow * gas_heat_capacity(0.5 * (run.temperature + next)) * (run.temperature - next);
        run.temperature = next;
    }
    run
}

/// The gases at the end of the flues, and the heat given on the way.
struct FlueRun {
    temperature: f64,
    heat_to_water: f64,
    heat_to_superheater: f64,
}

/// The flues, with the pipes of the superheater elements in them, the number of the pipes in a section falling as the runs
/// of the elements end towards the firebox.
fn run_flues(
    boiler: &BoilerParameters,
    superheater: &SuperheaterParameters,
    flow: f64,
    entry: f64,
    wall: f64,
    metal: f64,
) -> FlueRun {
    let flues = f64::from(boiler.flues);
    let segment = boiler.tube_length / f64::from(SEGMENTS);
    let mut run = FlueRun {
        temperature: entry,
        heat_to_water: 0.0,
        heat_to_superheater: 0.0,
    };
    // worked out again only where the number of the pipes changes
    let mut entrance = (f64::NAN, 0.0);
    for step in 0..SEGMENTS {
        let from_smokebox = boiler.tube_length - (f64::from(step) + 0.5) * segment;
        let pipes = superheater
            .passes
            .iter()
            .filter(|&&reach| from_smokebox < reach)
            .count() as f64;
        let section = FRAC_PI_4
            * (boiler.flue_bore * boiler.flue_bore - pipes * superheater.pipe_outer * superheater.pipe_outer);
        let diameter = 4.0 * section / (PI * (boiler.flue_bore + pipes * superheater.pipe_outer));
        if entrance.0 != diameter {
            entrance = (diameter, entrance_factor(diameter, boiler.tube_length));
        }
        let coefficient =
            gas_transfer_coefficient(flow, flues * section, diameter, run.temperature, entrance.1);
        let wall_conductance = coefficient * flues * PI * boiler.flue_bore * segment;
        let metal_conductance = coefficient * flues * pipes * PI * superheater.pipe_outer * segment;
        let capacity = flow * gas_heat_capacity(run.temperature);
        let equivalent =
            (wall_conductance * wall + metal_conductance * metal) / (wall_conductance + metal_conductance);
        let next = equivalent
            + (run.temperature - equivalent)
                * (-(wall_conductance + metal_conductance) / capacity).exponential();
        let given = capacity * (run.temperature - next);
        let mean = 0.5 * (run.temperature + next);
        let to_wall = wall_conductance * (mean - wall);
        let to_metal = metal_conductance * (mean - metal);
        if (to_wall + to_metal).abs() > 1.0e-9 {
            run.heat_to_water += given * to_wall / (to_wall + to_metal);
            run.heat_to_superheater += given * to_metal / (to_wall + to_metal);
        }
        run.temperature = next;
    }
    run
}

/// What the fire gives for the air flow through the grate and the opening of the firehole door.
pub(crate) fn burn(
    parameters: &Parameters,
    air_need: f64,
    around: &Surroundings,
    air_flow: f64,
    door: f64,
) -> Combustion {
    const ITERATIONS: usize = 5;
    const INITIAL_TUBE_SHARE: f64 = 0.42;
    let boiler = &parameters.boiler;
    let superheater = &parameters.superheater;
    let mut result = burn_bed(parameters, around.fuel_mass, air_need, air_flow, door);
    let wall = around.water_temperature + WALL_TEMPERATURE_OVER_WATER;
    let ambient = around.ambient_temperature;
    if result.gas_flow < 1.0e-4 {
        result.adiabatic_temperature = ambient;
        result.firebox_exit_temperature = wall;
        result.smokebox_temperature = wall;
        return result;
    }
    burn_firebox(parameters, &mut result, around.water_temperature, ambient);
    let exit = result.firebox_exit_temperature;
    // the gases divide between the tubes and the flues so that both lose the same pressure
    let tube_section = f64::from(boiler.tubes) * FRAC_PI_4 * boiler.tube_bore * boiler.tube_bore;
    let flue_free = FRAC_PI_4
        * (boiler.flue_bore * boiler.flue_bore - 4.0 * superheater.pipe_outer * superheater.pipe_outer);
    let flue_section = f64::from(boiler.flues) * flue_free;
    let flue_diameter = 4.0 * flue_free / (PI * (boiler.flue_bore + 4.0 * superheater.pipe_outer));
    let mean = 0.5 * (exit + wall + 150.0);
    let density = around.ambient_pressure / (AIR_GAS_CONSTANT * mean);
    let mut share = INITIAL_TUBE_SHARE;
    let mut tube_factor = 0.0;
    for _ in 0..ITERATIONS {
        tube_factor = tube_loss_factor(
            share * result.gas_flow,
            tube_section,
            boiler.tube_bore,
            mean,
            boiler.tube_length,
        );
        let flue_factor = tube_loss_factor(
            (1.0 - share) * result.gas_flow,
            flue_section,
            flue_diameter,
            mean,
            boiler.tube_length,
        );
        let ratio = tube_section / flue_section * (flue_factor / tube_factor).sqrt();
        share = ratio / (1.0 + ratio);
    }
    let tube_flow = share * result.gas_flow;
    let flue_flow = (1.0 - share) * result.gas_flow;
    let tubes = run_tubes(boiler, tube_flow, exit, wall);
    let flues = run_flues(
        boiler,
        superheater,
        flue_flow,
        exit,
        wall,
        around.superheater_temperature,
    );
    result.tube_heat = tubes.heat;
    result.flue_heat = flues.heat_to_water;
    result.superheater_heat = flues.heat_to_superheater;
    result.smokebox_temperature =
        (tube_flow * tubes.temperature + flue_flow * flues.temperature) / result.gas_flow;
    let velocity = tube_flow / (density * tube_section);
    result.tube_pressure_drop = tube_factor * density * velocity * velocity / 2.0;
    result.tube_share = share;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prandtl_factor_is_the_power_it_stands_for() {
        assert_eq!(PRANDTL_FACTOR, 0.72.to_power(0.3));
    }
}
