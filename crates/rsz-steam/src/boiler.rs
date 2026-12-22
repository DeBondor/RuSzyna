// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/steam/boiler.h, physics/steam/boiler.cpp
//! The boiler of a steam locomotive: the draught of the blast pipe drawing the air through the fire, and the water and
//! steam space with its safety valves, its level and its fusible plug.
//!
//! Units: SI, pressures absolute, temperatures in K, the heat in W.

use std::f64::consts::{FRAC_PI_4, PI};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub use crate::fire::Combustion;
pub(crate) use crate::fire::air_need;
use crate::fire::{AIR_GAS_CONSTANT, Surroundings, burn};
use crate::math::Math;
use crate::parameters::{Ambient, ParameterError, Parameters, usable_step};
use crate::properties::{GRAVITY, KELVIN, Orifice, Saturated, SteamTables, Upstream, orifice_flow};
use crate::state::BoilerState;

/// m^3/kg.
pub(crate) const BLOWER_STEAM_VOLUME: f64 = 1.6;
/// m/s.
const BLOWER_VELOCITY: f64 = 430.0;
/// Of the ash staying on the grate.
const CLINKER_SHARE: f64 = 0.6;
/// kg/m^3.
const CLINKER_DENSITY: f64 = 1100.0;
/// J/(kg K).
const FEED_WATER_HEAT: f64 = 4186.0;
const SAFETY_VALVE_DISCHARGE: f64 = 0.8;
/// m^2.
const PLUG_HOLE: f64 = 2.0e-4;
/// K of the gases over the exposed crown.
const PLUG_EXPOSED_TEMPERATURE: f64 = 900.0;
/// m of level under the lowest allowed.
const EXPOSED_CROWN: f64 = 0.10;
/// Pa gauge, under which the injectors don't feed.
const MINIMUM_FEED_PRESSURE: f64 = 3.0e5;
/// kg, what is left in a boiler that has given everything. The C++ goes on under nothing, to figures that aren't numbers.
const LEAST_MASS: f64 = 1.0;

/// What the boiler is given for a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoilerInput {
    /// kg/s of steam taken by the engine.
    pub regulator_flow: f64,
    /// kg/s taken by the air pump, the generator and train heating.
    pub auxiliary_flow: f64,
    /// kg/s of water from the injectors.
    pub feed_flow: f64,
    /// K, the exhaust steam injector warming it.
    pub feed_heating: f64,
    /// kg/s, of steam out of the blast pipe.
    pub nozzle_flow: f64,
    /// m/s.
    pub nozzle_velocity: f64,
    /// Specific, of that steam.
    pub nozzle_volume: f64,
    /// 0..1.
    pub blower: f64,
    /// Of the ashpan, 0..1.
    pub dampers: f64,
    /// Of the firehole, 0..1.
    pub door: f64,
    /// kg/s of coal shovelled.
    pub firing: f64,
    /// kg/s of water let out of the boiler at its working pressure.
    pub blowdown: f64,
    /// kg/s of clinker raked out.
    pub clinkering: f64,
    /// m/s of the air over the boiler.
    pub relative_speed: f64,
}

impl Default for BoilerInput {
    /// Nothing taken and nothing given, the dampers open.
    fn default() -> Self {
        Self {
            regulator_flow: 0.0,
            auxiliary_flow: 0.0,
            feed_flow: 0.0,
            feed_heating: 0.0,
            nozzle_flow: 0.0,
            nozzle_velocity: 0.0,
            nozzle_volume: 1.6,
            blower: 0.0,
            dampers: 1.0,
            door: 0.0,
            firing: 0.0,
            blowdown: 0.0,
            clinkering: 0.0,
            relative_speed: 0.0,
        }
    }
}

/// What a step of the boiler gave.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoilerOutput {
    /// The fire and its gases.
    pub fire: Combustion,
    /// kg/s through the grate.
    pub air_flow: f64,
    /// kg/s of steam.
    pub blower_flow: f64,
    /// kg/s.
    pub safety_valve_flow: f64,
    /// Of the steam leaving the boiler.
    pub dryness_taken: f64,
    /// J/kg of it.
    pub enthalpy_taken: f64,
    /// W.
    pub heat_to_water: f64,
    /// W through the lagging.
    pub heat_lost: f64,
    /// m over the normal level.
    pub level: f64,
    /// Pa.
    pub smokebox_vacuum: f64,
}

impl BoilerOutput {
    pub(crate) fn is_finite(&self) -> bool {
        let fire = &self.fire;
        [
            fire.layer,
            fire.burnt,
            fire.consumed,
            fire.firing_rate,
            fire.unburnt_loss,
            fire.excess_air,
            fire.monoxide_loss,
            fire.fire_heat,
            fire.gas_flow,
            fire.adiabatic_temperature,
            fire.firebox_exit_temperature,
            fire.firebox_heat,
            fire.tube_heat,
            fire.flue_heat,
            fire.superheater_heat,
            fire.smokebox_temperature,
            fire.tube_pressure_drop,
            fire.tube_share,
            self.air_flow,
            self.blower_flow,
            self.safety_valve_flow,
            self.dryness_taken,
            self.enthalpy_taken,
            self.heat_to_water,
            self.heat_lost,
            self.level,
            self.smokebox_vacuum,
        ]
        .iter()
        .all(|value| value.is_finite())
    }
}

/// The boiler of a locomotive: its dimensions and its state.
#[derive(Clone, Debug)]
pub struct Boiler {
    parameters: Arc<Parameters>,
    tables: Arc<SteamTables>,
    ambient: Ambient,
    air_need: f64,
    /// Everything that changes.
    pub state: BoilerState,
}

impl Boiler {
    /// A boiler in steam: at its working pressure, with its normal water and a fire of 10 cm on the grate.
    pub fn new(parameters: Arc<Parameters>, tables: Arc<SteamTables>) -> Result<Self, ParameterError> {
        parameters.validate()?;
        let ambient = parameters.ambient;
        let fuel_mass = 0.10 * parameters.fuel.bulk_density * parameters.boiler.grate_area;
        let mut boiler = Self {
            ambient,
            air_need: air_need(&parameters.fuel),
            state: BoilerState {
                mass: 0.0,
                energy: 0.0,
                pressure: 0.0,
                water_volume: 0.0,
                dryness: 0.0,
                line: Saturated::default(),
                fuel_mass,
                clinker_mass: 0.0,
                superheater_temperature: 0.0,
                air_flow: 0.0,
                safety_valves_open: false,
                fusible_plug_melted: false,
                last: BoilerOutput {
                    fire: Combustion::default(),
                    air_flow: 0.0,
                    blower_flow: 0.0,
                    safety_valve_flow: 0.0,
                    dryness_taken: 0.996,
                    enthalpy_taken: 0.0,
                    heat_to_water: 0.0,
                    heat_lost: 0.0,
                    level: 0.0,
                    smokebox_vacuum: 0.0,
                },
            },
            parameters,
            tables,
        };
        let data = &boiler.parameters.boiler;
        boiler.set_state(data.working_pressure + ambient.pressure, data.water_volume_normal);
        let state = &mut boiler.state;
        state.superheater_temperature = boiler.tables.saturation_temperature(state.pressure) + 60.0;
        state.last.enthalpy_taken = enthalpy_of(&state.line, state.last.dryness_taken);
        Ok(boiler)
    }

    /// The air the boiler burns its fuel in and loses its heat to, from the weather.
    pub fn set_ambient(&mut self, ambient: Ambient) {
        self.ambient = ambient;
    }

    /// J/K, of the metal of the superheater.
    pub fn heat_capacity_superheater(&self) -> f64 {
        self.parameters.superheater.pipe_mass * self.parameters.superheater.pipe_heat
    }

    /// Pa gauge.
    pub fn working_pressure(&self) -> f64 {
        self.parameters.boiler.working_pressure
    }

    /// The boiler brought to the given absolute pressure with the given volume of water in it, both held to what a boiler
    /// can have: 0.6 to 24.5 bar, and a litre of water to a boiler full.
    pub fn set_state(&mut self, pressure: f64, water_volume: f64) {
        let data = &self.parameters.boiler;
        // not `clamp`, which would let a NaN into the state
        #[expect(clippy::manual_clamp)]
        let (pressure, water_volume) = (
            pressure.max(LEAST_PRESSURE).min(GREATEST_PRESSURE),
            water_volume.max(1.0e-3).min(data.volume),
        );
        let boiling = self.tables.saturation(pressure);
        let water = water_volume / boiling.liquid_volume;
        let steam = (data.volume - water_volume) / boiling.vapour_volume;
        self.state.mass = water + steam;
        self.state.energy = water * boiling.liquid_energy
            + steam * boiling.vapour_energy
            + data.steel_mass * data.steel_heat * (boiling.temperature - KELVIN);
        self.equilibrium();
    }

    /// The pressure at which the mass and energy of the boiler are in equilibrium, by bisection on its logarithm.
    fn equilibrium(&mut self) {
        const BISECTIONS: usize = 44;
        let data = &self.parameters.boiler;
        let state = &mut self.state;
        let specific_volume = data.volume / state.mass;
        let mut low = LEAST_PRESSURE.logarithm();
        let mut high = GREATEST_PRESSURE.logarithm();
        for _ in 0..BISECTIONS {
            let middle = 0.5 * (low + high);
            let boiling = self.tables.saturation(middle.exponential());
            let wetness =
                (specific_volume - boiling.liquid_volume) / (boiling.vapour_volume - boiling.liquid_volume);
            let contained = state.mass
                * (boiling.liquid_energy + wetness * (boiling.vapour_energy - boiling.liquid_energy))
                + data.steel_mass * data.steel_heat * (boiling.temperature - KELVIN);
            if contained > state.energy {
                high = middle;
            } else {
                low = middle;
            }
        }
        state.pressure = (0.5 * (low + high)).exponential();
        state.line = self.tables.saturation(state.pressure);
        let line = &state.line;
        state.dryness = (specific_volume - line.liquid_volume) / (line.vapour_volume - line.liquid_volume);
        state.water_volume = state.mass * (1.0 - state.dryness) * line.liquid_volume;
    }

    /// What the fire gives for the air flow, the state of the fire and the boiler as they are.
    pub fn fire(&self, air_flow: f64, door: f64) -> Combustion {
        let around = Surroundings {
            fuel_mass: self.state.fuel_mass,
            water_temperature: self.state.line.temperature,
            superheater_temperature: self.state.superheater_temperature,
            ambient_pressure: self.ambient.pressure,
            ambient_temperature: self.ambient.temperature,
        };
        burn(&self.parameters, self.air_need, &around, air_flow, door)
    }

    /// The vacuum in the smokebox needed to draw the given flow of air through the grate and the flues, Pa.
    pub fn resistance(&self, air_flow: f64, dampers: f64, tube_pressure_drop: f64) -> f64 {
        let draught = &self.parameters.draught;
        let grate_area = self.parameters.boiler.grate_area;
        let air_density = self.ambient.pressure / (AIR_GAS_CONSTANT * self.ambient.temperature);
        let layer = (self.state.fuel_mass / self.parameters.fuel.bulk_density
            + self.state.clinker_mass / CLINKER_DENSITY)
            / grate_area;
        let grate = (draught.grate_resistance + draught.bed_resistance * layer)
            * square(air_flow / grate_area)
            / (2.0 * air_density);
        let ashpan = draught.ashpan_resistance
            * square(air_flow / (draught.damper_area * dampers).max(1.0e-3))
            / (2.0 * air_density);
        grate + ashpan + tube_pressure_drop
    }

    /// The vacuum the exhaust steam makes in the throat of the chimney, Pa.
    fn ejector_vacuum(&self, input: &BoilerInput, blower_flow: f64, fire: &Combustion) -> f64 {
        let draught = &self.parameters.draught;
        let throat = FRAC_PI_4 * draught.chimney_throat * draught.chimney_throat;
        let outlet = FRAC_PI_4 * draught.chimney_top * draught.chimney_top;
        let gas_volume = AIR_GAS_CONSTANT * fire.smokebox_temperature / self.ambient.pressure;
        let volume_flow = input.nozzle_flow * input.nozzle_volume
            + blower_flow * BLOWER_STEAM_VOLUME
            + fire.gas_flow * gas_volume;
        let total = input.nozzle_flow + blower_flow + fire.gas_flow;
        if total <= 0.0 || volume_flow <= 0.0 {
            return 0.0;
        }
        let mixed_velocity = volume_flow / throat;
        let mixed_density = total / volume_flow;
        let momentum = input.nozzle_flow * input.nozzle_velocity + blower_flow * BLOWER_VELOCITY;
        (momentum - total * mixed_velocity) / throat
            + draught.diffuser_efficiency * mixed_density * mixed_velocity * mixed_velocity / 2.0
                * (1.0 - square(throat / outlet))
    }

    /// The flow of air through the grate the draught of the given exhaust keeps up, kg/s.
    pub fn draught_flow(&self, input: &BoilerInput, blower_flow: f64) -> f64 {
        const BISECTIONS: usize = 26;
        const FLOW_LIMIT: f64 = 30.0;
        if self.draught_surplus(input, blower_flow, FLOW_LIMIT) > 0.0 {
            return FLOW_LIMIT;
        }
        let mut low = 0.0;
        let mut high = FLOW_LIMIT;
        for _ in 0..BISECTIONS {
            let middle = 0.5 * (low + high);
            if self.draught_surplus(input, blower_flow, middle) > 0.0 {
                low = middle;
            } else {
                high = middle;
            }
        }
        0.5 * (low + high)
    }

    /// The vacuum the exhaust makes with the given flow of air through the grate, plus the natural draught of the chimney,
    /// less what the gas path takes, Pa: the draught settles where it is none.
    fn draught_surplus(&self, input: &BoilerInput, blower_flow: f64, air_flow: f64) -> f64 {
        let outside = &self.ambient;
        let burning = self.fire(air_flow, input.door);
        let natural = GRAVITY * 1.6 * outside.pressure / AIR_GAS_CONSTANT
            * (1.0 / outside.temperature - 1.0 / burning.smokebox_temperature.max(outside.temperature));
        let ejector = self.ejector_vacuum(input, blower_flow, &burning);
        ejector + natural - self.resistance(air_flow, input.dampers, burning.tube_pressure_drop)
    }

    /// Whether the injectors can feed the boiler: they need its pressure, and under some 3 bar they don't work. While they
    /// don't, a step takes no feed, and the locomotive takes no water out of the tender.
    pub fn takes_feed(&self) -> bool {
        self.state.pressure - self.ambient.pressure > MINIMUM_FEED_PRESSURE
    }

    /// The steam blowing off, the safety valves opening and shutting by the gauge pressure. They are of the pop kind: they
    /// open at the working pressure and shut a little under it.
    fn safety_valves(&mut self, gauge: f64) -> f64 {
        let data = &self.parameters.boiler;
        let state = &mut self.state;
        let shut = data.working_pressure - data.safety_valve_blowdown;
        if gauge >= data.working_pressure {
            state.safety_valves_open = true;
        } else if gauge < shut {
            state.safety_valves_open = false;
        }
        if !state.safety_valves_open {
            return 0.0;
        }
        let seat = FRAC_PI_4 * data.safety_valve_seat * data.safety_valve_seat;
        let lift = ((gauge - shut).max(0.0) * seat * 3.0 / data.safety_valve_spring)
            .min(data.safety_valve_seat / 4.0);
        f64::from(data.safety_valves)
            * orifice_flow(
                Orifice {
                    area: PI * data.safety_valve_seat * lift,
                    discharge: SAFETY_VALVE_DISCHARGE,
                },
                Upstream {
                    pressure: state.pressure,
                    volume: state.line.vapour_volume,
                    dryness: 1.0,
                },
                self.ambient.pressure,
            )
    }

    /// The water let out in the step, kg/s: by the blowdown valve and through the hole of a melted plug.
    fn water_lost(&self, asked: f64, gauge: f64, time: f64) -> f64 {
        let state = &self.state;
        // the blowdown valve lets the water out under the pressure of the boiler, as an orifice does: the flow asked for is
        // the one at the working pressure, a lower pressure drives less of it and none drives none. It ends with the water
        let driven = (gauge.max(0.0) / self.parameters.boiler.working_pressure).sqrt();
        let water_left = state.water_volume.max(0.0) / state.line.liquid_volume;
        let mut lost = (asked * driven).clamp(0.0, water_left / time);
        if state.fusible_plug_melted {
            lost += orifice_flow(
                Orifice {
                    area: PLUG_HOLE,
                    discharge: SAFETY_VALVE_DISCHARGE,
                },
                Upstream {
                    pressure: state.pressure,
                    volume: state.line.vapour_volume,
                    dryness: 1.0,
                },
                self.ambient.pressure,
            );
        }
        lost
    }

    /// Advances the boiler by the time step, a second of it at most; with a step that isn't a positive number the boiler
    /// stays as it is and gives the figures of its last step.
    pub fn step(&mut self, dt: f64, input: &BoilerInput) -> BoilerOutput {
        const BLOWER_OVERPRESSURE_LIMIT: f64 = 1.2;
        let time = usable_step(dt);
        if time <= 0.0 {
            return self.state.last;
        }
        let parameters = Arc::clone(&self.parameters);
        let data = &parameters.boiler;
        let draught = &parameters.draught;
        let ambient = self.ambient;
        // the blower blows with the pressure of the boiler over the air outside: none of it, and no steam, without one
        let blower_flow = draught.blower_flow
            * input.blower
            * ((self.state.pressure - ambient.pressure) / data.working_pressure)
                .clamp(0.0, BLOWER_OVERPRESSURE_LIMIT);
        // the air follows the draught with the inertia of the gases of the boiler
        let draught_flow = self.draught_flow(input, blower_flow);
        self.state.air_flow += (draught_flow - self.state.air_flow) * (time / draught.gas_inertia).min(1.0);
        let air_flow = self.state.air_flow;
        let fire = self.fire(air_flow, input.door);
        // the fuel and the clinker
        self.state.fuel_mass = (self.state.fuel_mass + (input.firing - fire.burnt) * time).max(0.0);
        self.state.clinker_mass = (self.state.clinker_mass
            + (fire.consumed * parameters.fuel.ash * CLINKER_SHARE - input.clinkering) * time)
            .max(0.0);
        let gauge = self.state.pressure - ambient.pressure;
        let safety_valve_flow = self.safety_valves(gauge);
        // the water carried over with the steam, the more of it the faster the steam leaves the surface and the higher the
        // level
        let line = self.state.line;
        let taken = input.regulator_flow + input.auxiliary_flow + blower_flow + safety_valve_flow;
        let surface_velocity = taken * line.vapour_volume / data.water_surface;
        let level = (self.state.water_volume - data.water_volume_normal) / data.water_surface;
        let carried =
            (0.004 + 0.02 * (surface_velocity - 0.35).max(0.0) + 0.6 * (level - 0.08).max(0.0)).min(0.5);
        let dryness_taken = 1.0 - carried;
        let enthalpy_taken = enthalpy_of(&line, dryness_taken);
        let heat_lost = data.lagging_transmittance
            * data.lagging_surface
            * (line.temperature - ambient.temperature)
            * (1.0 + 0.25 * input.relative_speed.abs().to_power(0.6));
        let heat_to_water = fire.firebox_heat + fire.tube_heat + fire.flue_heat;
        let feed = if self.takes_feed() { input.feed_flow } else { 0.0 };
        let feed_enthalpy =
            FEED_WATER_HEAT * (parameters.auxiliaries.feed_temperature + input.feed_heating - KELVIN);
        let blowdown = self.water_lost(input.blowdown, gauge, time);
        self.state.mass = (self.state.mass + (feed - taken - blowdown) * time).max(LEAST_MASS);
        self.state.energy += (heat_to_water + feed * feed_enthalpy
            - taken * enthalpy_taken
            - blowdown * line.liquid_enthalpy
            - heat_lost)
            * time;
        self.equilibrium();
        // the crown of the firebox bared to the fire melts the lead of the fusible plug
        if self.state.water_volume < data.water_volume_min - EXPOSED_CROWN * data.water_surface
            && fire.firebox_exit_temperature > PLUG_EXPOSED_TEMPERATURE
        {
            self.state.fusible_plug_melted = true;
        }
        self.state.last = BoilerOutput {
            fire,
            air_flow,
            blower_flow,
            safety_valve_flow,
            dryness_taken,
            enthalpy_taken,
            heat_to_water,
            heat_lost,
            level,
            smokebox_vacuum: self.resistance(air_flow, input.dampers, fire.tube_pressure_drop),
        };
        self.state.last
    }
}

/// Pa absolute, the least the boiler looks for: a boiler left to cool stays at it.
const LEAST_PRESSURE: f64 = 0.6e5;
/// Pa absolute.
const GREATEST_PRESSURE: f64 = 24.5e5;

fn square(value: f64) -> f64 {
    value * value
}

/// J/kg, of steam of the given dryness.
fn enthalpy_of(line: &Saturated, dryness: f64) -> f64 {
    line.liquid_enthalpy + dryness * (line.vapour_enthalpy - line.liquid_enthalpy)
}
