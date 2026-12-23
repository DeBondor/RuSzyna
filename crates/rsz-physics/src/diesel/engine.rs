// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/diesel.cpp (dizel_StartupCheck, dizel_Update, dizel_fillcheck, dizel_DigitalFill, dizel_GovernorFill, dizel_GovernorRevolutions, DieselFuelRate, DieselElectricFuel, DieselEngineTractionForce), physics/components/drive.cpp (UpdateEngineRevolutions)
//! A diesel engine in the step: its start and stop, its pumps, the fill its governor gives, the fuel it burns.

use rsz_vehicle_def::fiz::{EimController, EngineKind, Start};

use super::governor::EngineMap;
use super::numbers::{clamp, interpolate, max, min};
use super::{Transmission, gearbox, guard, heat, momentum, pumps, retarder, revolutions, rows};
use crate::controllers::positions;
use crate::controllers::rows::{motor, resistors};
use crate::definition::VehicleDefinition;
use crate::electrics;
use crate::fleet::Turn;
use crate::state::VehicleState;
use crate::types::Scope;

/// The density of the fuel \[kg/l\].
pub const FUEL_DENSITY: f64 = 0.85;
/// How fast the fill follows what is asked for \[1/s\].
const FILL_SPEED: f64 = 2.0;

/// The integrated controller drives the vehicle (`EIMCtrlType > 0`).
pub(super) fn is_digital(definition: &VehicleDefinition) -> bool {
    definition.fiz.control.eim_controller != EimController::Direct
}

/// The revolutions of the engine in the step, with the ratio and the moment of its transmission
/// (`UpdateEngineRevolutions`). The motors of a vehicle without a diesel turn with its wheels.
pub fn update_engine_revolutions(turn: &mut Turn<'_, '_>, dt: f64) -> Transmission {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let gear = definition.fiz.engine.transmission.ratio;
    match definition.engine() {
        EngineKind::DieselEngine => {
            let controllers = &state.controllers;
            let mut ratio = gear * motor(definition, controllers.second_actual).m_isat;
            if controllers.shunt_mode {
                // another gear, of the 2Ls150 say
                ratio = controllers.analog * gear * motor(definition, controllers.second_actual).m_isat;
            }
            let shaft = ratio * state.body.wheels.revolutions * f64::from(controllers.direction);
            let fill = state.diesel.engine.fill;
            Transmission {
                revolutions: 0.0,
                ratio,
                moment: momentum::momentum(turn, fill, shaft, dt),
            }
        }
        EngineKind::DieselElectric => {
            let target = if state.traction.main.line_breaker.closed && state.diesel.fuel_pump.active {
                revolutions::electric_target_revolutions(turn)
            } else {
                state.diesel.engine.fill = 0.0;
                0.0
            };
            if turn.definition().fiz.diesel_electric.governor.enabled {
                revolutions::governed(turn, target, dt);
            } else {
                let own = turn.own();
                own.state.traction.revolutions =
                    revolutions::ramp(own.definition, own.state.traction.revolutions, target, dt);
            }
            Transmission {
                revolutions: target,
                ..Transmission::default()
            }
        }
        _ => {
            state.traction.revolutions = gear * state.body.wheels.revolutions;
            Transmission::default()
        }
    }
}

/// The tractive force of an engine which drives the wheels, by the moment it gives its gearbox
/// (`DieselEngineTractionForce`).
pub fn engine_traction_force(turn: &mut Turn<'_, '_>, dt: f64, transmission: Transmission) {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let gear = &definition.fiz.engine.transmission;
    let mut moment = transmission.moment * transmission.ratio * gear.efficiency;
    if let Some(retarder) = retarder::at(definition, 0) {
        // behind the gears it turns with the wheels
        let shaft = state.body.wheels.revolutions * gear.ratio;
        moment -= retarder::moment(definition, retarder, state, shaft, dt) * gear.ratio * gear.efficiency;
    }
    let axles = f64::from(state.controllers.disconnector.powered_axles.max(1));
    let traction = &mut state.traction;
    traction.wheel_moment = moment;
    traction.wheel_force = moment * 2.0 / definition.wheel_diameter() / axles;
    traction.force = traction.wheel_force * axles * f64::from(state.controllers.direction_absolute);
}

/// How far the vehicles go which stop with this one: those which were started with it (`MainSwitchRange`).
pub(super) fn main_switch_scope(definition: &VehicleDefinition) -> Scope {
    if definition.fiz.engine.joint_start {
        Scope::Consist
    } else {
        Scope::Local
    }
}

/// Stops the engine: the line breaker of a diesel is its running.
pub(super) fn stop(turn: &mut Turn<'_, '_>, scope: Scope) {
    // whether the switch changed anything is nothing to the engine
    let _ = electrics::main_switch(turn, false, scope);
}

/// The idle revolutions \[1/s\] the start goes by.
fn idle_revolutions(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    if definition.engine() == EngineKind::DieselEngine {
        definition.fiz.diesel.min_revolutions
    } else {
        rows::generator(definition, state, 0).rpm / 60.0
    }
}

/// Whether the engine can be started (`dizel_StartupCheck`). One start is tried for a press of the button, unless it waits
/// for a pump which starts by itself.
fn startup_check(definition: &VehicleDefinition, state: &mut VehicleState) -> bool {
    let first_fill = resistors(definition, state.controllers.main).resistance;
    let diesel = &mut state.diesel;
    let mut ready = true;
    if !diesel.fuel_pump.active || (definition.engine() == EngineKind::DieselEngine && first_fill == 0.0) {
        ready = false;
        diesel.engine.startup_requested = false;
    }
    if !diesel.oil_pump.active || diesel.oil_pump.pressure < definition.fiz.diesel.min_oil_pressure {
        ready = false;
        if definition.fiz.control.starts.oil_pump == Start::Manual {
            // with manual pump control startup procedure is done only once per starter switch press
            diesel.engine.startup_requested = false;
        }
    }
    // the safety governor tripped: not until the engine has stopped
    if diesel.guard.overspeed {
        ready = false;
        diesel.engine.startup_requested = false;
    }
    // the water circuits and their temperatures
    if diesel.heat.fault {
        ready = false;
        diesel.engine.startup_requested = false;
    }
    ready
}

/// The engine is asked to start, and does once its relays let it.
fn start(definition: &VehicleDefinition, state: &mut VehicleState) {
    if state.diesel.engine.startup_requested && startup_check(definition, state) {
        state.diesel.engine.ignition_requested = true;
    }
    let delay = positions::delays(definition, state).initial;
    if !state.diesel.engine.ignition_requested || state.body.since_switching < delay {
        return;
    }
    let idle = idle_revolutions(definition, state);
    let engine = &mut state.diesel.engine;
    engine.startup_requested = false;
    engine.ignition_requested = false;
    state.body.since_switching = 0.0;
    state.traction.main.line_breaker.closed = true;
    engine.spinning_up = true;
    engine.firing_countdown = definition.fiz.diesel.smoke_delay;
    let governor = &definition.fiz.diesel_electric.governor;
    if !(governor.enabled && governor.cranking_rpm > 0.0) {
        // without a starter of its own the engine starts at a third of its idling revolutions
        state.traction.revolutions = max(state.traction.revolutions, 0.35 * idle);
    }
}

/// A diesel engine in the step with its pumps, its clutch and its temperatures (`dizel_Update`). Returns whether a relay
/// clicked: a gear went in.
pub fn update(turn: &mut Turn<'_, '_>, dt: f64) -> bool {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    // in this order: the heater looks at the water pump of this step, the oil pump at the start asked for
    pumps::check_water_pump(definition, state);
    pumps::check_water_heater(definition, state);
    pumps::check_oil_pump(definition, state, dt);
    pumps::check_fuel_pump(definition, state);
    // the engine being started fires once the starter has turned it a while; one stopped meanwhile starts over
    let running = state.traction.main.line_breaker.closed;
    let countdown = &mut state.diesel.engine.firing_countdown;
    *countdown = if running { max(0.0, *countdown - dt) } else { 0.0 };

    start(definition, state);

    let idle = idle_revolutions(definition, state);
    let running = state.traction.main.line_breaker.closed;
    let revolutions = state.traction.revolutions;
    let engine = &mut state.diesel.engine;
    engine.spinning_up = engine.spinning_up && running && revolutions < 0.95 * idle;

    if running && !state.diesel.fuel_pump.active {
        // the engine stops at once without its fuel pump, and one started on its own stops on its own
        let scope = main_switch_scope(definition);
        stop(turn, scope);
    }

    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let mut relay = false;
    if definition.engine() == EngineKind::DieselEngine {
        gearbox::press_clutch(definition, state, dt);
        relay = gearbox::check_gears(definition, state);
        let asked = fill_asked(definition, state, dt);
        let fill = &mut state.diesel.engine.fill;
        *fill += FILL_SPEED * dt * (asked - *fill);
    }
    heat::update(definition, state, own.settings, dt);
    if guard::has_emergency_excitation(definition) {
        guard::check_engine(turn);
    }
    relay
}

/// The fill the controller and the governor ask for, 0 to 1 (`dizel_fillcheck`).
fn fill_asked(definition: &VehicleDefinition, state: &mut VehicleState, dt: f64) -> f64 {
    let limits = &definition.fiz.diesel;
    if !state.traction.main.line_breaker.closed
        || definition.fiz.control.main_positions <= 0
        || !state.diesel.fuel_pump.active
    {
        return 0.0;
    }
    let delay = positions::delays(definition, state).initial;
    // the ignition is forgotten before this is asked, so the engine never gets the richer mixture of a start which this was
    // meant for; the fill of a starting engine is that of the governor under its idle revolutions
    let mut fill = if state.diesel.engine.ignition_requested && state.body.since_switching >= 0.9 * delay {
        1.0
    } else if is_digital(definition) {
        digital_fill(definition, state, dt)
    } else {
        state.diesel.engine.governor_max = limits.max_revolutions;
        resistors(definition, state.controllers.main).resistance
    };
    if limits.cutoff_revolutions > 0.0 {
        fill = governor_fill(definition, state, fill);
    }
    clamp(fill, 0.0, 1.0)
}

/// The fill set by the integrated controller, and the idle and top revolutions the governor keeps to
/// (`dizel_DigitalFill`).
fn digital_fill(definition: &VehicleDefinition, state: &mut VehicleState, dt: f64) -> f64 {
    let limits = &definition.fiz.diesel;
    let demand = state.controllers.integrated.effective;
    let speed = state.body.speed;
    let revolutions = state.traction.revolutions;
    let locked_up = state.diesel.converter.locked_up;
    let engine = &mut state.diesel.engine;
    if demand > 0.005 && !locked_up {
        engine.governor_min = min(
            engine.governor_min + 2.5 * dt,
            limits.hydraulic_min_revolutions + demand * limits.hydraulic_min_revolutions_factor,
        );
    } else {
        let retarder = limits
            .torque_converter
            .as_ref()
            .and_then(|converter| converter.retarder.as_ref());
        let braking = retarder.is_some_and(|retarder| speed < retarder.engage_velocity)
            && state.diesel.retarder.fill > 0.01;
        engine.governor_min = if braking {
            min(engine.governor_min + 5.0 * dt, limits.retarder_revolutions)
        } else {
            limits.min_revolutions
        };
    }
    engine.governor_max = if !limits.speed_revolutions.is_empty() && !locked_up {
        min(
            min(engine.governor_max, revolutions) + limits.governor_acceleration * dt,
            interpolate(limits.speed_revolutions.points(), speed),
        )
    } else {
        limits.max_revolutions
    };
    let gear = motor(definition, state.controllers.second_actual);
    max(0.0, min(demand, 1.0 - gear.isat))
}

/// The fill cut off over the revolutions the governor allows, or full under the idle ones (`dizel_GovernorFill`).
fn governor_fill(definition: &VehicleDefinition, state: &VehicleState, fill: f64) -> f64 {
    let engine = &state.diesel.engine;
    let revolutions = state.traction.revolutions;
    let (limit, mut fill) = if is_digital(definition) {
        let driving = state.controllers.integrated.effective > 0.005;
        let limit = if driving {
            engine.governor_max
        } else {
            definition.fiz.diesel.min_revolutions
        };
        (limit, fill)
    } else {
        governor_revolutions(definition, state).map_or((0.0, 0.0), |limit| (limit, fill))
    };
    if revolutions > limit {
        fill = 0.0;
    }
    // under the idle revolutions, with some fill on the position: all of it
    if revolutions < engine.governor_min
        && resistors(definition, state.controllers.main).resistance > 0.001
    {
        fill = 1.0;
    }
    fill
}

/// The revolutions the governor allows at the position of the controller \[1/s\], by the gearbox and the speed; none for a
/// position it doesn't know, which gives no fuel (`dizel_GovernorRevolutions`).
fn governor_revolutions(definition: &VehicleDefinition, state: &VehicleState) -> Option<f64> {
    let limits = &definition.fiz.diesel;
    let engine = &state.diesel.engine;
    let row = resistors(definition, state.controllers.main);
    let in_gear = engine.gear_shift == 0.0;
    let fast = state.body.speed > limits.full_engage_velocity;
    let (low, high) = (limits.min_revolutions, engine.governor_max);
    Some(match row.motors {
        0 | 1 => low,
        2 => {
            if in_gear {
                high
            } else {
                low
            }
        }
        3 => {
            if in_gear && fast {
                high
            } else {
                low
            }
        }
        4 => {
            if in_gear && fast {
                limits.max_revolutions
            } else {
                low * 0.75 + high * 0.25
            }
        }
        5 => {
            if fast {
                high
            } else {
                low + 0.8 * (high - low) * row.resistance
            }
        }
        _ => return None,
    })
}

/// The fuel the running engine burns by the power it gives and what it burns idling \[kg/s\] (`DieselFuelRate`). The model of
/// the heat scales the power by the size of its cooling; the fuel itself doesn't.
pub(super) fn fuel_rate(definition: &VehicleDefinition, state: &VehicleState, power_factor: f64) -> f64 {
    let engine = &definition.fiz.diesel;
    let running = if state.traction.main.line_breaker.closed {
        1.0
    } else {
        0.0
    };
    running
        * (engine.specific_fuel_consumption / 1000.0 * power_factor * state.traction.engine_power
            + engine.idle_fuel_consumption)
        / 3600.0
}

/// The fuel a diesel-electric burns, into the counters of the engine (`DieselElectricFuel`).
pub fn electric_fuel(turn: &mut Turn<'_, '_>, dt: f64) {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let engine = &definition.fiz.diesel;
    let map = EngineMap::new(
        &definition.fiz.diesel_electric.governor,
        &state.diesel.governor,
    );
    let governed = state.diesel.governor.engaged && state.traction.main.line_breaker.closed;
    // [l/s]
    let rate = if governed && map.has_fuel_map() {
        // by the map of the engine, at its rack and revolutions
        map.fuel_rate(
            state.diesel.governor.rack,
            60.0 * state.traction.revolutions,
        ) / 3600.0
            / FUEL_DENSITY
    } else if governed {
        // with the balance of the moments the engine's own power is known; idling is the least it burns running
        max(
            engine.specific_fuel_consumption / 1000.0 * state.diesel.governor.shaft_power,
            engine.idle_fuel_consumption,
        ) / 3600.0
            / FUEL_DENSITY
    } else {
        fuel_rate(definition, state, 1.0) / FUEL_DENSITY
    };
    let counters = &mut state.diesel.engine;
    counters.fuel_flow = rate * 3600.0;
    counters.fuel_used += rate * dt;
}
