// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/diesel.cpp (dizel_Heat, dizel_HeatSet, updateTemperatureFlags, auxiliaryWaterCircuit, primaryWaterCircuit, singleCoolingFan), physics/components/selective.cpp (heatBalanceCooling, CoolingSwitch), physics/components/dieselengine.h (EngineHeat)
//! The temperatures of a diesel engine: of the engine, its oil and its two water circuits, with the fans and the shutters of
//! the radiators.
//!
//! There are two models: the original's own with a factor for every way the heat goes, and the heat balance of
//! [`rsz_dynamics::diesel_cooling`] for a definition with `CoolingModel=HeatBalance`. Both leave their temperatures in
//! [`EngineHeat`], which the gauges, the lamps and the protections look at. The temperatures are kept in `f32` and their
//! differences taken in it, as the original does.

use rsz_dynamics::diesel_cooling::{CoolingConfig, CoolingControl, CoolingInput, DieselCooling};
use rsz_vehicle_def::fiz::{Heat, HeatCircuit};

use super::engine::{FUEL_DENSITY, fuel_rate};
use super::guard::nominal_battery_voltage;
use super::numbers::lerp;
use super::rows;
use super::state::{EngineHeat, FluidCircuit};
use crate::commands::CommandResult;
use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::settings::Settings;
use crate::state::VehicleState;
use crate::types::CoolingSwitchKind;

/// The specific heat of the water \[kJ/(kg K)\].
const WATER_HEAT: f64 = 4.189;
/// The specific heat of the oil \[kJ/(kg K)\].
const OIL_HEAT: f64 = 1.885;
/// The heat of the fuel \[kJ/kg\].
const FUEL_HEAT: f64 = 44700.0;
/// The heat capacity of the engine \[kJ/K\].
const ENGINE_CAPACITY: f64 = 11000.0;
/// The flow of a pump driven by the engine, idling and at full speed.
const PUMP_FLOW: (f64, f64) = (400.0, 4000.0);
/// How far a fluid cools down or warms up again before its flag goes out \[K\].
const HOT_HYSTERESIS: f32 = 8.0;
/// How far under its lowest temperature a running engine may cool, and a flowing circuit \[K\].
const COLD_HYSTERESIS: f32 = 5.0;
/// `CoolingFanStages=4`: one fan blowing through the radiators of both circuits, its blades set by the two thermostats to
/// four angles. None of them warm, no flow; the primary circuit warm, angle I, 44 700 m3/h; the auxiliary one, angle II,
/// 55 000 m3/h; both, angle III, 99 700 m3/h (S. Węclewski, "Lokomotywy spalinowe serii SM31", p. 38).
const FAN_SHARE_PRIMARY: f64 = 44700.0 / 99700.0;
const FAN_SHARE_AUXILIARY: f64 = 55000.0 / 99700.0;
/// The air of the main reservoir under which the shutters and the coupling of the fan don't work \[bar\].
const LEAST_CONTROL_AIR: f64 = 3.0;

/// What the water circuits take of the vehicle in a step (`CoolingStep`).
struct Step {
    dt: f64,
    /// Of the engine \[1/min\].
    rpm: f64,
    /// Of the vehicle \[km/h\].
    speed: f64,
    /// The engine runs and the battery is up: the fans may run.
    fans_powered: bool,
}

/// `flag ? 1 : 0`.
fn one(flag: bool) -> f64 {
    if flag { 1.0 } else { 0.0 }
}

/// How far under its activation point the active cooling goes off again \[K\] (`cooling_hysteresis`).
fn cooling_hysteresis(circuit: &HeatCircuit) -> f32 {
    if circuit.cooling_off > 0.0 {
        circuit.cooling - circuit.cooling_off
    } else {
        HOT_HYSTERESIS
    }
}

/// Whether a temperature is over a limit, less the hysteresis once it was; never without a limit.
fn over(temperature: f32, limit: f32, was: bool, hysteresis: f32) -> bool {
    limit > 0.0 && temperature > limit - if was { hysteresis } else { 0.0 }
}

/// A fluid too cold or too hot for the engine, each with the hysteresis of its thermostat.
fn flag_fluid(flags: &mut FluidCircuit, limits: &HeatCircuit, temperature: f32, running: bool) {
    flags.cold = limits.min > 0.0 && temperature < limits.min - if running { COLD_HYSTERESIS } else { 0.0 };
    flags.hot = over(temperature, limits.max, flags.hot, HOT_HYSTERESIS);
}

/// The fluids too cold or too hot, the engine too hot, and the fault they make together (`updateTemperatureFlags`).
fn update_flags(heat: &mut EngineHeat, limits: &Heat, running: bool) {
    flag_fluid(&mut heat.water, &limits.water, heat.gauge, running);
    flag_fluid(
        &mut heat.auxiliary_water,
        &limits.auxiliary_water,
        heat.auxiliary_gauge,
        running,
    );
    flag_fluid(&mut heat.oil, &limits.oil, heat.oil_temperature, running);
    heat.engine_is_hot = over(
        heat.engine_temperature,
        limits.engine_max_temperature,
        heat.engine_is_hot,
        HOT_HYSTERESIS,
    );
    let out_of_range = |fluid: &FluidCircuit| fluid.cold || fluid.hot;
    heat.fault = out_of_range(&heat.water)
        || out_of_range(&heat.auxiliary_water)
        || out_of_range(&heat.oil)
        || heat.engine_is_hot;
}

/// The revolutions of a fan at full speed: a share of those of the engine, or how many if the definition has them under 0.
fn full_fan(limits: &Heat, rpm: f64) -> f64 {
    if limits.fan_speed >= 0.0 {
        rpm * limits.fan_speed
    } else {
        -limits.fan_speed
    }
}

/// What the air takes from a radiator for a degree of difference: by its fan, its shutters and the speed of the vehicle.
fn radiator_exchange(limits: &Heat, open: bool, fan: f32, speed: f64) -> f64 {
    let shutters = 0.3 + 0.7 * one(open);
    limits.kw * shutters * f64::from(fan) + limits.kv * shutters * speed / 3.6
}

/// The auxiliary water circuit: its fan and shutters, the heat it takes from the oil and gives off
/// (`auxiliaryWaterCircuit`).
fn auxiliary_circuit(heat: &mut EngineHeat, limits: &Heat, step: &Step, flow: f64, linked: bool) {
    let circuit = &limits.auxiliary_water;
    heat.auxiliary_water.warm = heat.cooling
        || (step.fans_powered
            && over(
                heat.auxiliary_gauge,
                circuit.cooling,
                heat.auxiliary_water.warm,
                cooling_hysteresis(circuit),
            ));
    let warm = heat.auxiliary_water.warm;
    heat.auxiliary_fan_target = (one(warm) * full_fan(limits, step.rpm)) as f32;
    // no shutters is an equivalent to having them open
    heat.auxiliary_shutters = !circuit.shutters || warm;

    let exchange = radiator_exchange(limits, heat.auxiliary_shutters, heat.auxiliary_fan, step.speed) + 2.0;
    let radiator = heat.auxiliary_radiator_temperature;
    let from_oil = limits.kfo2 * f64::from(heat.oil_temperature - radiator) / (flow * WATER_HEAT);
    // with the cock between the circuits open the small one is warmed by the large one: for the water heater, and in winter
    let link = if linked { 80.0_f32 } else { 0.0 };
    let given_off = -exchange * f64::from(radiator - heat.ambient)
        + f64::from(link * (heat.water_temperature - radiator));
    let cooled = given_off / (flow * WATER_HEAT);

    // the primary circuit reads nothing of this one, so it can be finished first
    let cold_end = f64::from(heat.auxiliary_water_temperature) + cooled * step.dt;
    heat.auxiliary_water_temperature = (cold_end + from_oil * step.dt) as f32;
    heat.auxiliary_radiator_temperature =
        (0.5 * (f64::from(heat.auxiliary_water_temperature) + cold_end)) as f32;
    heat.auxiliary_gauge = heat.auxiliary_water_temperature;
}

/// The primary water circuit: its flow, its fan and shutters, the heat it takes from the engine and gives off
/// (`primaryWaterCircuit`).
fn primary_circuit(heat: &mut EngineHeat, limits: &Heat, step: &Step, flow: f64, heater: f64) {
    let circuit = &limits.water;
    let flowing = if heat.water.flowing { COLD_HYSTERESIS } else { 0.0 };
    heat.water.flowing = circuit.flow < 0.0 || heat.gauge > circuit.flow - flowing;
    heat.water.warm = heat.cooling
        || (step.fans_powered
            && over(
                heat.gauge,
                circuit.cooling,
                heat.water.warm,
                cooling_hysteresis(circuit),
            ));
    let warm = heat.water.warm;
    heat.fan_target = (one(warm) * full_fan(limits, step.rpm)) as f32;
    heat.shutters = !circuit.shutters || warm;

    let exchange = one(heat.water.flowing)
        * (radiator_exchange(limits, heat.shutters, heat.fan, step.speed) + 3.0)
        + 2.0;
    let radiator = heat.radiator_temperature;
    let from_engine = limits.kfs * f64::from(heat.engine_temperature - radiator);
    // without a circuit of its own the oil is cooled here
    let taken = if limits.auxiliary_circuit {
        from_engine
    } else {
        from_engine + limits.kfo2 * f64::from(heat.oil_temperature - radiator)
    };
    let warmed = taken / (flow * WATER_HEAT);
    let cooled = (-exchange * f64::from(radiator - heat.ambient) + heater) / (flow * WATER_HEAT);

    let cold_end = f64::from(heat.water_temperature) + cooled * step.dt;
    heat.water_temperature = (cold_end + warmed * step.dt) as f32;
    heat.radiator_temperature = (0.5 * (f64::from(heat.water_temperature) + cold_end)) as f32;
    heat.gauge = heat.water_temperature;
}

/// The one fan of both circuits, by its four angles (`singleCoolingFan`).
fn single_fan(heat: &mut EngineHeat, limits: &Heat, step: &Step) {
    let primary = heat.water.warm;
    let auxiliary = limits.auxiliary_circuit && heat.auxiliary_water.warm;
    let share = match (primary, auxiliary) {
        (true, true) => 1.0,
        (true, false) if limits.auxiliary_circuit => FAN_SHARE_PRIMARY,
        (true, false) => 1.0,
        (false, true) => FAN_SHARE_AUXILIARY,
        (false, false) => 0.0,
    };
    heat.fan_target = (share * full_fan(limits, step.rpm)) as f32;
    heat.auxiliary_fan_target = heat.fan_target;
}

/// The temperatures of the engine in the step (`dizel_Heat`).
pub(super) fn update(definition: &VehicleDefinition, state: &mut VehicleState, settings: &Settings, dt: f64) {
    let running = state.traction.main.line_breaker.closed;
    let limits = &definition.fiz.diesel.heat;
    if let Some(config) = &definition.cooling {
        by_heat_balance(config, state, settings, dt);
        update_flags(&mut state.diesel.heat, limits, running);
        return;
    }
    state.diesel.heat.ambient = settings.air_temperature;

    let rpm_ratio = rows::engine_rpm_ratio(definition, state);
    let pump_active = state.diesel.water_pump.active;
    let pump = lerp(PUMP_FLOW.0, PUMP_FLOW.1, rpm_ratio);
    let water_flow = one(running) * pump + one(pump_active) * 1000.0 + one(!running) * 200.0;
    let oil_flow = pump;

    update_flags(&mut state.diesel.heat, limits, running);

    let power_factor = f64::from(limits.power_factor);
    let fuel = fuel_rate(definition, state, power_factor);
    let heating = if state.electrics.heating.on {
        definition.fiz.heating.power
    } else {
        0.0
    };
    let work = one(running) * (power_factor * state.traction.engine_power / 950.0 + heating + 70.0);
    let step = Step {
        dt,
        rpm: state.traction.revolutions * 60.0,
        speed: state.body.speed,
        fans_powered: running
            && state.electrics.low_voltage.battery_voltage > 0.75 * nominal_battery_voltage(definition),
    };
    let heater = state.diesel.water_heater.active && pump_active;
    let linked = state.diesel.water_circuits_link;

    let heat = &mut state.diesel.heat;
    // the engine gives a part of its heat to the water, and a little to the air around it
    let engine = heat.engine_temperature;
    let kept = FUEL_HEAT * fuel
        - work
        - limits.kfs * f64::from(engine - heat.radiator_temperature)
        - limits.kfe * f64::from(engine - heat.ambient);
    heat.engine_temperature += (kept / ENGINE_CAPACITY * dt) as f32;

    // the oil takes the heat of the engine, just warmed, and gives it to the water of its exchanger
    let cooled_by = if limits.auxiliary_circuit {
        heat.auxiliary_radiator_temperature
    } else {
        heat.radiator_temperature
    };
    let oil = heat.oil_temperature;
    let warmed =
        limits.kfo * f64::from(heat.engine_temperature - oil) - limits.kfo2 * f64::from(oil - cooled_by);
    heat.oil_temperature += (warmed / (oil_flow * OIL_HEAT) * dt) as f32;

    let heater = if heater && heat.water_temperature < 60.0 && heat.auxiliary_water_temperature < 60.0 {
        1000.0
    } else {
        0.0
    };
    if limits.auxiliary_circuit {
        auxiliary_circuit(heat, limits, &step, water_flow, linked);
    }
    primary_circuit(heat, limits, &step, water_flow, heater);
    if limits.fan_stages == 4 {
        single_fan(heat, limits, &step);
    }
}

/// `CoolingModel=HeatBalance`: the temperatures by the heat balance of the engine and its two circuits, put where those of
/// the other model are, so the gauges, the thermostats and the protections go by them (`heatBalanceCooling`).
fn by_heat_balance(config: &CoolingConfig, state: &mut VehicleState, settings: &Settings, dt: f64) {
    let governor = &state.diesel.governor;
    let running = state.traction.main.line_breaker.closed && governor.engaged;
    let switches = &state.diesel.cooling_switches;
    let input = CoolingInput {
        fuel: if running {
            state.diesel.engine.fuel_flow * FUEL_DENSITY / 3600.0
        } else {
            0.0
        },
        shaft_power: if running {
            1000.0 * governor.shaft_power
        } else {
            0.0
        },
        engine_rpm: 60.0 * state.traction.revolutions,
        ambient: f64::from(settings.air_temperature),
        speed: state.body.velocity.abs(),
        control: if switches.automatic {
            CoolingControl::Automatic
        } else {
            CoolingControl::Manual {
                water_shutters: switches.water_shutters,
                oil_shutters: switches.oil_shutters,
                fan: switches.fan,
            }
        },
        // the cylinders of the shutters and of the coupling work on the air of the main reservoir through a reducing valve
        air: state.air.supply.main_reservoir_pressure >= LEAST_CONTROL_AIR,
        heater: state.diesel.water_heater.active && state.diesel.water_pump.active,
        dt,
    };
    let cooling = state.diesel.cooling.get_or_insert_with(warm);
    cooling.update(config, &input);

    let heat = &mut state.diesel.heat;
    let (engine_water, oil_water) = (cooling.engine_water as f32, cooling.oil_water as f32);
    heat.ambient = settings.air_temperature;
    heat.engine_temperature = engine_water;
    heat.water_temperature = engine_water;
    heat.radiator_temperature = engine_water;
    heat.oil_temperature = cooling.oil as f32;
    heat.auxiliary_water_temperature = oil_water;
    heat.auxiliary_radiator_temperature = oil_water;
    heat.gauge = engine_water;
    heat.auxiliary_gauge = oil_water;
    heat.fan = cooling.fan_rpm as f32;
    heat.auxiliary_fan = heat.fan;
    heat.shutters = cooling.engine_shutters;
    heat.auxiliary_shutters = cooling.oil_shutters;
}

/// The heat balance as a vehicle is put down with it: warm and ready to start, as [`EngineHeat`] is.
pub(super) fn warm() -> DieselCooling {
    DieselCooling {
        engine_water: 50.0,
        oil: 45.0,
        oil_water: 40.0,
        fan_rpm: 0.0,
        engine_shutters: false,
        oil_shutters: false,
    }
}

/// Everything of the engine at one temperature \[degrees C\], as after a night in the open
/// ([`crate::VehicleCommand::DieselHeatSet`], `dizel_HeatSet`).
pub fn heat_set(turn: &mut Turn<'_, '_>, value: f32) -> CommandResult {
    set(turn.state_mut(), value);
    Ok(true)
}

/// Everything of the engine at one temperature \[degrees C\] (`dizel_HeatSet`).
pub(crate) fn set(state: &mut VehicleState, value: f32) {
    let heat = &mut state.diesel.heat;
    heat.ambient = value;
    heat.engine_temperature = value;
    heat.oil_temperature = value;
    heat.radiator_temperature = value;
    heat.water_temperature = value;
    heat.auxiliary_radiator_temperature = value;
    heat.auxiliary_water_temperature = value;
    heat.gauge = value;
    heat.auxiliary_gauge = value;
    if let Some(cooling) = &mut state.diesel.cooling {
        *cooling = DieselCooling::at(f64::from(value));
    }
}

/// A switch of the cooling on the desk ([`crate::VehicleCommand::CoolingSwitch`], `CoolingSwitch`): only of a vehicle with
/// `CoolingModel=HeatBalance`.
pub fn cooling_switch(turn: &mut Turn<'_, '_>, which: CoolingSwitchKind, on: bool) -> CommandResult {
    let own = turn.own();
    if own.definition.cooling.is_none() {
        return Ok(false);
    }
    let switches = &mut own.state.diesel.cooling_switches;
    let switch = match which {
        CoolingSwitchKind::Automatic => &mut switches.automatic,
        CoolingSwitchKind::WaterShutters => &mut switches.water_shutters,
        CoolingSwitchKind::OilShutters => &mut switches.oil_shutters,
        CoolingSwitchKind::Fan => &mut switches.fan,
    };
    let changed = *switch != on;
    *switch = on;
    Ok(changed)
}
