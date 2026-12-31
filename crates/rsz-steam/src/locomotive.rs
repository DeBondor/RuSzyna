// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/steam/locomotive.h, physics/steam/locomotive.cpp
//! A steam locomotive as the sum of its engine and its boiler, with the auxiliaries and the stores of the tender.
//!
//! It stands apart from the vehicle: the game gives it the angular velocity of the driving wheels and gets the force at
//! their rims back, and keeps for itself the adhesion, the slip, the resistances and the brakes. The figures given back are
//! in the units of the simulation: bar gauge, degrees Celsius, kW, N, N m, kg, kg/s, m.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::boiler::{Boiler, BoilerInput};
use crate::effects::{Effects, Working};
use crate::engine::{Engine, EngineInput};
use crate::parameters::{Ambient, AuxiliaryParameters, ParameterError, Parameters, usable_step};
use crate::properties::{BAR, KELVIN, SteamTables};
use crate::state::{BoilerState, LocomotiveState, StateError, Stores};
use crate::valve_gear::ValvePosition;

/// K the exhaust steam injector warms its water.
const EXHAUST_INJECTOR_WARMING: f64 = 55.0;
/// Of its water flow, the steam it takes from the blast pipe.
const EXHAUST_INJECTOR_STEAM: f64 = 0.085;
/// kg/s of exhaust steam under which it doesn't work.
const EXHAUST_INJECTOR_LEAST_FLOW: f64 = 0.5;
const TO_BAR: f64 = 1.0 / BAR;

/// What the driver and the fireman do. [`Locomotive::step`] holds every control to its range, and takes one that isn't a
/// number for the one in [`Controls::default`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Controls {
    /// The driver's handle, 0..1; the pilot valve alone on the first part of its way.
    pub regulator: f64,
    /// The driver's screw, -1 full reverse gear .. 1 full forward gear.
    pub reverser: f64,
    /// Whether the cylinder cocks are open.
    pub cylinder_cocks: bool,
    /// 0..1.
    pub blower: f64,
    /// 0 shut .. 1 open.
    pub ashpan_dampers: f64,
    /// 0 shut .. 1 open.
    pub firehole_door: f64,
    /// kg/s of coal shovelled onto the grate, up to 100.
    pub firing: f64,
    /// 0..1.
    pub live_steam_injector: f64,
    /// 0..1.
    pub exhaust_steam_injector: f64,
    /// kg/s at the working pressure of the boiler, up to 100; a lower pressure drives less.
    pub blowdown: f64,
    /// kg/s of clinker raked out, up to 100.
    pub clinkering: f64,
    /// 0..1, from the brake.
    pub air_pump: f64,
    /// Whether the generator runs.
    pub generator: bool,
    /// kg/s of steam to the train, up to 5.
    pub train_heating: f64,
    /// Whether sand runs.
    pub sanding: bool,
}

impl Default for Controls {
    /// Everything shut but the dampers.
    fn default() -> Self {
        Self {
            regulator: 0.0,
            reverser: 0.0,
            cylinder_cocks: false,
            blower: 0.0,
            ashpan_dampers: 1.0,
            firehole_door: 0.0,
            firing: 0.0,
            live_steam_injector: 0.0,
            exhaust_steam_injector: 0.0,
            blowdown: 0.0,
            clinkering: 0.0,
            air_pump: 0.0,
            generator: false,
            train_heating: 0.0,
            sanding: false,
        }
    }
}

impl Controls {
    /// The controls held to their ranges: what comes over the network may be anything.
    pub fn within_limits(&self) -> Self {
        const MOST_BY_HAND: f64 = 100.0; // kg/s
        const MOST_HEATING: f64 = 5.0; // kg/s
        let held = |value: f64, low: f64, high: f64, default: f64| {
            if value.is_nan() {
                default
            } else {
                value.clamp(low, high)
            }
        };
        let share = |value: f64| held(value, 0.0, 1.0, 0.0);
        let by_hand = |value: f64| held(value, 0.0, MOST_BY_HAND, 0.0);
        Self {
            regulator: share(self.regulator),
            reverser: held(self.reverser, -1.0, 1.0, 0.0),
            cylinder_cocks: self.cylinder_cocks,
            blower: share(self.blower),
            ashpan_dampers: held(self.ashpan_dampers, 0.0, 1.0, 1.0),
            firehole_door: share(self.firehole_door),
            firing: by_hand(self.firing),
            live_steam_injector: share(self.live_steam_injector),
            exhaust_steam_injector: share(self.exhaust_steam_injector),
            blowdown: by_hand(self.blowdown),
            clinkering: by_hand(self.clinkering),
            air_pump: share(self.air_pump),
            generator: self.generator,
            train_heating: held(self.train_heating, 0.0, MOST_HEATING, 0.0),
            sanding: self.sanding,
        }
    }
}

/// What is about the locomotive as it runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Environment {
    /// m/s of the air over the locomotive, + against it.
    pub relative_speed: f64,
}

/// What a step of the locomotive gave.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocomotiveOutput {
    /// The tractive effort, N at the rims of the coupled wheels, + forwards.
    pub rim_force: f64,
    /// N m on the driving axle.
    pub torque: f64,
    /// N m, of the mechanism.
    pub friction_torque: f64,
    /// kW.
    pub indicated_power: f64,
    /// kW.
    pub rim_power: f64,
    /// rad, of the right crank at the end of the step.
    pub crank_angle: f64,
    /// rad.
    pub weighshaft_angle: f64,
    /// The valve gears of the right and of the left side, for moving their rods.
    pub gears: [ValvePosition; 2],
    /// Bar gauge.
    pub boiler_pressure: f64,
    /// Degrees Celsius.
    pub saturation_temperature: f64,
    /// kg of water and steam.
    pub water_mass: f64,
    /// m^3.
    pub water_volume: f64,
    /// m over the normal level.
    pub water_level: f64,
    /// Of the steam taken from the boiler.
    pub steam_dryness: f64,
    /// kg/s, the steam used by the engine.
    pub regulator_flow: f64,
    /// kg/s, the steam used by the air pump, the generator, the train and the blower.
    pub auxiliary_flow: f64,
    /// kg/s.
    pub safety_valve_flow: f64,
    /// kg/s, the water that reached the boiler and left the tender.
    pub feed_flow: f64,
    /// Whether the safety valves blow.
    pub safety_valves_open: bool,
    /// Whether the fusible plug has gone.
    pub fusible_plug_melted: bool,
    /// kW.
    pub evaporation_power: f64,
    /// kW.
    pub lagging_loss: f64,
    /// kg.
    pub fuel_on_grate: f64,
    /// m.
    pub fuel_layer: f64,
    /// kg.
    pub clinker: f64,
    /// kg/s, the coal used by the fire.
    pub burn_rate: f64,
    /// kg/(m^2 h).
    pub firing_rate: f64,
    /// The air there is by the air needed.
    pub excess_air: f64,
    /// Of the coal burnt.
    pub unburnt_loss: f64,
    /// kW.
    pub fire_power: f64,
    /// Degrees Celsius.
    pub adiabatic_temperature: f64,
    /// Degrees Celsius.
    pub firebox_temperature: f64,
    /// Degrees Celsius.
    pub smokebox_temperature: f64,
    /// kg/s.
    pub air_flow: f64,
    /// kg/s.
    pub gas_flow: f64,
    /// Pa.
    pub smokebox_vacuum: f64,
    /// Degrees Celsius.
    pub superheater_metal_temperature: f64,
    /// Bar gauge.
    pub chest_pressure: f64,
    /// Degrees Celsius, in the steam chests.
    pub steam_temperature: f64,
    /// Bar gauge.
    pub exhaust_pressure: f64,
    /// Degrees Celsius.
    pub exhaust_temperature: f64,
    /// The share of steam by mass.
    pub exhaust_dryness: f64,
    /// kg/s.
    pub nozzle_flow: f64,
    /// m/s.
    pub nozzle_velocity: f64,
    /// kg/s.
    pub cocks_flow: f64,
    /// kW.
    pub cylinder_wall_loss: f64,
    /// Bar gauge: right front, right back, left front, left back.
    pub chamber_pressures: [f64; 4],
    /// Degrees Celsius.
    pub wall_temperatures: [f64; 4],
    /// What is left in the tender and the sandboxes.
    pub stores: Stores,
    /// kg.
    pub locomotive_mass: f64,
    /// kg.
    pub tender_mass: f64,
    /// The sounds and the smoke.
    pub effects: Effects,
}

/// What the injectors take and give.
struct FeedWater {
    /// kg/s.
    flow: f64,
    /// K.
    warming: f64,
    /// Of the exhaust steam, to the blast pipe.
    steam_left: f64,
}

/// `available` is the most the injectors can feed, kg/s: what the tender still holds, taken over the step, and none while
/// the boiler takes no feed. What they feed is what leaves the tender and what reaches the boiler.
fn feed(
    auxiliaries: &AuxiliaryParameters,
    controls: &Controls,
    available: f64,
    nozzle_flow: f64,
) -> FeedWater {
    let exhaust = auxiliaries.injector_flow[1] * controls.exhaust_steam_injector;
    let wanted = auxiliaries.injector_flow[0] * controls.live_steam_injector + exhaust;
    let flow = wanted.clamp(0.0, available.max(0.0));
    let warming = if flow > 0.0 && nozzle_flow > EXHAUST_INJECTOR_LEAST_FLOW {
        EXHAUST_INJECTOR_WARMING * exhaust / wanted
    } else {
        0.0
    };
    let taken = if warming > 0.0 {
        EXHAUST_INJECTOR_STEAM * exhaust
    } else {
        0.0
    };
    FeedWater {
        flow,
        warming,
        steam_left: (nozzle_flow - taken).max(0.0),
    }
}

fn locomotive_mass(parameters: &Parameters, boiler: &BoilerState, stores: &Stores) -> f64 {
    let auxiliaries = &parameters.auxiliaries;
    auxiliaries.empty_mass
        + boiler.mass
        + boiler.fuel_mass
        + boiler.clinker_mass
        + stores.sand
        + auxiliaries.crew_mass
}

fn tender_mass(parameters: &Parameters, stores: &Stores) -> f64 {
    parameters.auxiliaries.tender_empty_mass + stores.water + stores.coal
}

impl LocomotiveState {
    /// kg of a locomotive of these figures in this state, with what it carries but the tender.
    pub fn locomotive_mass(&self, parameters: &Parameters) -> f64 {
        locomotive_mass(parameters, &self.boiler, &self.stores)
    }

    /// kg of its tender, with what is in it.
    pub fn tender_mass(&self, parameters: &Parameters) -> f64 {
        tender_mass(parameters, &self.stores)
    }
}

/// A steam locomotive: its figures and its state.
#[derive(Clone, Debug)]
pub struct Locomotive {
    parameters: Arc<Parameters>,
    ambient: Ambient,
    /// The cylinders, the valve gear and what feeds them.
    pub engine: Engine,
    /// The fire, the water and the steam.
    pub boiler: Boiler,
    /// The tender and the sandboxes.
    pub stores: Stores,
}

impl Locomotive {
    /// A locomotive ready to go: in steam at the working pressure, with a thin fire, its cylinders warm and its stores
    /// full. The tables are shared by all the locomotives.
    pub fn new(parameters: Arc<Parameters>, tables: Arc<SteamTables>) -> Result<Self, ParameterError> {
        let auxiliaries = &parameters.auxiliaries;
        let stores = Stores {
            water: auxiliaries.tender_water,
            coal: auxiliaries.tender_coal,
            sand: auxiliaries.sand_capacity,
        };
        let boiler = Boiler::new(Arc::clone(&parameters), Arc::clone(&tables))?;
        let mut engine = Engine::new(Arc::clone(&parameters), tables)?;
        engine.warm_up(boiler.state.line.temperature);
        Ok(Self {
            ambient: parameters.ambient,
            parameters,
            engine,
            boiler,
            stores,
        })
    }

    /// The figures it was made from.
    pub fn parameters(&self) -> &Parameters {
        &self.parameters
    }

    /// The air the locomotive works in, from the weather. An error, and no change, with air nothing could stand in.
    pub fn set_ambient(&mut self, ambient: Ambient) -> Result<(), ParameterError> {
        ambient.validate()?;
        self.put_ambient(ambient);
        Ok(())
    }

    fn put_ambient(&mut self, ambient: Ambient) {
        self.ambient = ambient;
        self.engine.set_ambient(ambient);
        self.boiler.set_ambient(ambient);
    }

    /// Everything that changes, to save or send.
    pub fn state(&self) -> LocomotiveState {
        LocomotiveState {
            engine: self.engine.state.clone(),
            boiler: self.boiler.state.clone(),
            stores: self.stores,
            ambient: self.ambient,
        }
    }

    /// Goes on from a state of a locomotive of the same figures. An error, and no change, with one no locomotive has.
    pub fn restore(&mut self, state: LocomotiveState) -> Result<(), StateError> {
        state.validate()?;
        self.put_ambient(state.ambient);
        self.engine.state = state.engine;
        self.boiler.state = state.boiler;
        self.stores = state.stores;
        Ok(())
    }

    /// kg, with what it carries but the tender.
    pub fn locomotive_mass(&self) -> f64 {
        locomotive_mass(&self.parameters, &self.boiler.state, &self.stores)
    }

    /// kg, with what is in it.
    pub fn tender_mass(&self) -> f64 {
        tender_mass(&self.parameters, &self.stores)
    }

    /// A vacuum in the smokebox, held to half the pressure of the air. A blast draws a twentieth of that; the dampers shut on
    /// a fire in full draught, though, give the flow which hasn't died down yet a resistance of hundreds of bar. The C++
    /// takes it as it is, and the smokebox sucks the steam out of the engine until there is no number for its state.
    fn held_vacuum(&self, vacuum: f64) -> f64 {
        vacuum.min(0.5 * self.ambient.pressure)
    }

    /// What the engine is given: the steam of the boiler as it leaves it, wet by what the steam carries over.
    fn engine_input(&self, controls: &Controls) -> EngineInput {
        let boiler = &self.boiler.state;
        let line = &boiler.line;
        EngineInput {
            regulator: controls.regulator,
            reverser: controls.reverser,
            cylinder_cocks: controls.cylinder_cocks,
            boiler_pressure: boiler.pressure,
            steam_volume: line.liquid_volume
                + boiler.last.dryness_taken * (line.vapour_volume - line.liquid_volume),
            steam_enthalpy: boiler.last.enthalpy_taken,
            superheater_temperature: boiler.superheater_temperature,
            smokebox_pressure: self.ambient.pressure - self.held_vacuum(boiler.last.smokebox_vacuum),
        }
    }

    /// Advances the locomotive by the time step with the driving wheels turning at the given angular velocity, rad/s
    /// (+ forwards).
    ///
    /// A second of the step at most is taken ([`crate::LONGEST_STEP`]) and the rest of a longer one is dropped: the code
    /// that calls it advances a longer time in parts of a second at most, or the locomotive falls behind the vehicle it
    /// drives. With a step that isn't a positive number the locomotive stays as it is.
    ///
    /// The coal shovelled and the water fed come out of the tender: with the tender empty the firing puts nothing on the
    /// grate and the injectors feed nothing, and they take no water while the boiler takes no feed
    /// ([`Boiler::takes_feed`]).
    pub fn step(
        &mut self,
        dt: f64,
        omega: f64,
        controls: &Controls,
        environment: &Environment,
    ) -> LocomotiveOutput {
        let controls = controls.within_limits();
        let auxiliaries = &self.parameters.auxiliaries;
        let time = usable_step(dt);
        let engine = self.engine.step(time, omega, &self.engine_input(&controls));
        // the water comes out of the tender: the last of it is fed and no more, and none while the boiler takes no feed
        let available = if time > 0.0 && self.boiler.takes_feed() {
            self.stores.water / time
        } else {
            0.0
        };
        let water = feed(auxiliaries, &controls, available, engine.nozzle_flow);
        let air_pump_flow = auxiliaries.air_pump_flow * controls.air_pump;
        let generator_flow = if controls.generator {
            auxiliaries.generator_flow
        } else {
            0.0
        };
        let auxiliary = air_pump_flow + generator_flow + controls.train_heating;
        // the fireman shovels what the tender still holds: with the coal gone nothing reaches the grate
        let firing = if time > 0.0 {
            controls.firing.min(self.stores.coal / time).max(0.0)
        } else {
            0.0
        };
        let relative_speed = if environment.relative_speed.is_finite() {
            environment.relative_speed.clamp(-200.0, 200.0)
        } else {
            0.0
        };
        let boiler = self.boiler.step(
            time,
            &BoilerInput {
                regulator_flow: engine.regulator_flow,
                auxiliary_flow: auxiliary,
                feed_flow: water.flow,
                feed_heating: water.warming,
                nozzle_flow: water.steam_left,
                nozzle_velocity: engine.nozzle_velocity,
                nozzle_volume: engine.exhaust_volume,
                blower: controls.blower,
                dampers: controls.ashpan_dampers,
                door: controls.firehole_door,
                firing,
                blowdown: controls.blowdown,
                clinkering: controls.clinkering,
                relative_speed,
            },
        );
        // the superheater's metal gets the heat of the gases and gives that to the steam
        let capacity = self.boiler.heat_capacity_superheater();
        self.boiler.state.superheater_temperature +=
            (boiler.fire.superheater_heat - engine.superheater_heat) * time / capacity;
        self.stores.water = (self.stores.water - water.flow * time).max(0.0);
        self.stores.coal = (self.stores.coal - firing * time).max(0.0);
        if controls.sanding {
            self.stores.sand = (self.stores.sand - auxiliaries.sanding_rate * time).max(0.0);
        }
        let effects = Effects::new(
            &engine,
            &boiler,
            &Working {
                omega: if omega.is_finite() { omega } else { 0.0 },
                air_pump_flow,
                generator_flow,
                injector_flow: water.flow,
                nozzle_flow: water.steam_left,
                firehole_door: controls.firehole_door,
                firing,
            },
            &self.parameters.draught,
            &self.ambient,
        );
        let ambient = self.ambient.pressure;
        let gauge = |pressure: f64| (pressure - ambient) * TO_BAR;
        let state = &self.boiler.state;
        let fire = &boiler.fire;
        LocomotiveOutput {
            rim_force: engine.rim_force,
            torque: engine.torque,
            friction_torque: engine.friction_torque,
            indicated_power: engine.indicated_power / 1.0e3,
            rim_power: if omega.is_finite() {
                engine.torque * omega / 1.0e3
            } else {
                0.0
            },
            crank_angle: engine.crank,
            weighshaft_angle: engine.weighshaft,
            gears: engine.gears,
            boiler_pressure: gauge(state.pressure),
            saturation_temperature: state.line.temperature - KELVIN,
            water_mass: state.mass,
            water_volume: state.water_volume,
            water_level: boiler.level,
            steam_dryness: boiler.dryness_taken,
            regulator_flow: engine.regulator_flow,
            auxiliary_flow: auxiliary + boiler.blower_flow,
            safety_valve_flow: boiler.safety_valve_flow,
            feed_flow: water.flow,
            safety_valves_open: state.safety_valves_open,
            fusible_plug_melted: state.fusible_plug_melted,
            evaporation_power: boiler.heat_to_water / 1.0e3,
            lagging_loss: boiler.heat_lost / 1.0e3,
            fuel_on_grate: state.fuel_mass,
            fuel_layer: fire.layer,
            clinker: state.clinker_mass,
            burn_rate: fire.burnt,
            firing_rate: fire.firing_rate,
            excess_air: fire.excess_air,
            unburnt_loss: fire.unburnt_loss,
            fire_power: fire.fire_heat / 1.0e3,
            adiabatic_temperature: fire.adiabatic_temperature - KELVIN,
            firebox_temperature: fire.firebox_exit_temperature - KELVIN,
            smokebox_temperature: fire.smokebox_temperature - KELVIN,
            air_flow: boiler.air_flow,
            gas_flow: fire.gas_flow,
            smokebox_vacuum: self.held_vacuum(boiler.smokebox_vacuum),
            superheater_metal_temperature: state.superheater_temperature - KELVIN,
            chest_pressure: gauge(engine.chest_pressure),
            steam_temperature: engine.chest_temperature - KELVIN,
            exhaust_pressure: gauge(engine.exhaust_pressure),
            exhaust_temperature: engine.exhaust_temperature - KELVIN,
            exhaust_dryness: engine.exhaust_dryness,
            nozzle_flow: engine.nozzle_flow,
            nozzle_velocity: engine.nozzle_velocity,
            cocks_flow: engine.cocks_flow,
            cylinder_wall_loss: engine.wall_heat / 1.0e3,
            chamber_pressures: engine.chamber_pressures.map(gauge),
            wall_temperatures: self.engine.state.wall_temperature.map(|wall| wall - KELVIN),
            stores: self.stores,
            locomotive_mass: self.locomotive_mass(),
            tender_mass: self.tender_mass(),
            effects,
        }
    }
}
