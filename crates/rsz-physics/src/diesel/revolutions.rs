// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/diesel.cpp (DieselElectricTargetRevolutions, RampEngineRevolutions, DieselElectricGovernedRevolutions, dieselEnsureGovernorRating, dieselTurnStarter, dieselGeneratorLoad, dieselEngineHeldIdle, dieselGovernorPosition, dieselCompressorLoad)
//! The revolutions of the engine of a diesel-electric: those it is to have by the controller, and how it gets to them, at
//! the speed of a ramp or by its governor (`DieselTorqueModel=Yes`).

use rsz_vehicle_def::fiz::{SourceDetails, SourceKind};

use super::engine::is_digital;
use super::governor::{self, AUXILIARY_SHARE, COMPRESSOR_LEAST_LOAD, EngineMap, GovernorInput};
use super::{engine, guard, rows};
use crate::controllers::positions;
use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::numbers::{clamp, lerp, max, min, safe_clamp};
use crate::state::VehicleState;
use crate::traction::circuits::CircuitView;
use crate::types::{Scope, TWO_PI};

/// The least fill a running engine shows with its smoke.
const LEAST_FILL: f64 = 0.05;

/// The revolutions the engine of a diesel-electric is to have \[1/s\], by the controller and the heating of the train; the
/// fill, which its smoke goes by, follows them (`DieselElectricTargetRevolutions`).
pub fn electric_target_revolutions(turn: &mut Turn<'_, '_>) -> f64 {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let target = target(definition, state);
    // not the fill of the engine but a figure for the smoke, which looks at it for how thick it is
    let most = rows::top(definition, state).max_current;
    let current = state.traction.motor_current.abs();
    let load = if current > 0.0 { current / most } else { 0.0 };
    state.diesel.engine.fill = clamp(
        0.2 + 0.35 * (target - state.traction.revolutions) + 0.5 * load,
        LEAST_FILL,
        1.0,
    );
    target
}

fn target(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    let governor = &definition.fiz.diesel_electric.governor;
    let mut target = if is_digital(definition) {
        let idle = rows::generator(definition, state, 0).rpm;
        let full = rows::top(definition, state).rpm;
        (idle + (full - idle) * max(0.0, state.controllers.integrated.effective)) / 60.0
    } else if governor::has_fill_steps(governor) {
        // a governor with steps of the fill: the revolutions its spring is set to with no load on the position
        governor::step_of(governor, governor_position(definition, state)).no_load_rpm / 60.0
    } else {
        let position = if is_held_idle(definition, state) {
            positions::no_power(definition)
        } else {
            state.controllers.main
        };
        rows::generator(definition, state, position).rpm / 60.0
    };
    let heating = heating_revolutions(definition, state);
    if heating > 0.0 {
        target = max(target, heating / 60.0);
    }
    target
}

/// The revolutions the heating of the train raises the engine to while it is switched on \[1/min\]; 0, it doesn't.
pub(super) fn heating_revolutions(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    let heating = &definition.fiz.heating;
    if state.electrics.heating.allowed && heating.power > 0.0 && heating.engine_rpm > 0.0 {
        min(rows::engine_max_rpm(definition, state), heating.engine_rpm)
    } else {
        0.0
    }
}

/// The revolutions \[1/s\] a step nearer to the target, at the speed `AIM` gives; they fall `RPMDecRate` times faster than
/// they rise (`RampEngineRevolutions`).
pub(super) fn ramp(definition: &VehicleDefinition, current: f64, target: f64, dt: f64) -> f64 {
    if current == target {
        return current;
    }
    let engine = &definition.fiz.diesel;
    let way = if current < target {
        1.0
    } else {
        -engine.revolutions_decrease_rate
    };
    let ramped = safe_clamp(
        current + dt / engine.shaft_inertia * way,
        0.0,
        max(target, current),
    );
    if (target - ramped).abs() < 0.001 {
        target
    } else {
        ramped
    }
}

/// `DieselTorqueModel=Yes`: the revolutions of the engine by the balance of its moments and its governor, those it is set
/// to going up and down as without it (`DieselElectricGovernedRevolutions`).
///
/// Stopping the engine the revolutions follow the ramp. Starting it, with `CrankingRpm` the starter turns it until it fires
/// (`SmokeDelay`) and the governor takes it up from there; without, they follow the ramp up to the idle ones.
pub(super) fn governed(turn: &mut Turn<'_, '_>, target: f64, dt: f64) {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let governor = &definition.fiz.diesel_electric.governor;
    if !state.diesel.governor.has_rating() {
        // by WWList, whatever the positions take now
        let rated = rows::normal(definition, definition.fiz.control.main_positions);
        state.diesel.governor.set_rating(rated.rpm, rated.power);
    }
    let cranking = governor.cranking_rpm > 0.0;
    state.diesel.guard.starter_current = 0.0;
    let engaged = state.diesel.governor.engaged;
    let revolutions = state.traction.revolutions;
    // the revolutions set go on from where they were: with a starter from 0 as it begins to turn the engine, else from the
    // engine's own
    let from = if engaged || cranking {
        state.diesel.governor.set_revolutions
    } else {
        revolutions
    };
    let set_revolutions = ramp(definition, from, target, dt);
    if target <= 0.0 {
        state.diesel.guard.cranking_time = 0.0;
        state.diesel.governor.disengage();
        state.traction.revolutions = ramp(definition, revolutions, target, dt);
        return;
    }
    let not_fired =
        state.diesel.engine.firing_countdown > 0.0 || 60.0 * revolutions < 0.5 * governor.cranking_rpm;
    if cranking && !engaged && not_fired {
        turn_starter(turn, set_revolutions, dt);
        return;
    }
    state.diesel.guard.cranking_time = 0.0;
    let idle = rows::generator(definition, state, positions::no_power(definition)).rpm / 60.0;
    if !cranking && !engaged && set_revolutions < idle {
        state.traction.revolutions = set_revolutions;
        return;
    }
    let mut load = generator_load(definition, state);
    if !engaged {
        // it takes over at the revolutions the engine has, those it is set to going on from where they are
        state
            .diesel
            .governor
            .engage(governor, revolutions, load, cranking.then_some(set_revolutions));
    }
    // what the compressor takes from the shaft, where the engine drives it itself; the governor divides the load by the
    // efficiency of the generator, which the compressor isn't behind
    load += compressor_load(definition, state) * governor.generator_efficiency;
    let mut rack_limit = 1.0;
    if governor::has_fill_steps(governor) {
        let circuit = CircuitView::in_charge(definition, state).map_or(1.0, |circuit| circuit.rack_limit());
        rack_limit = min(
            governor::step_of(governor, governor_position(definition, state)).rack_stop,
            circuit,
        );
    }
    state.traction.revolutions = state.diesel.governor.update(
        governor,
        &GovernorInput {
            set_revolutions,
            revolutions,
            load,
            dt,
            rack_limit,
        },
    );
    // the smoke goes by the rack
    state.diesel.engine.fill = clamp(state.diesel.governor.rack, LEAST_FILL, 1.0);
}

/// The starter turns the engine; it fires once the countdown of `SmokeDelay` is over, the revolutions it is set to going up
/// meanwhile (`dieselTurnStarter`).
fn turn_starter(turn: &mut Turn<'_, '_>, set_revolutions: f64, dt: f64) {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let governor = &definition.fiz.diesel_electric.governor;
    let protections = &definition.fiz.diesel_electric.guard;
    let revolutions = state.traction.revolutions;
    state
        .diesel
        .governor
        .prime(governor, set_revolutions, revolutions, dt);
    if protections.starter_flux_a <= 0.0 || protections.cranking_moment <= 0.0 {
        state.traction.revolutions = EngineMap::new(governor, &state.diesel.governor).crank(revolutions, dt);
        return;
    }
    state.diesel.guard.cranking_time += dt;
    if state.diesel.guard.cranking_time > protections.starter_time_limit {
        // not fired in time: the start has failed, the starter lets go of the engine
        engine::stop(turn, Scope::Local);
        return;
    }
    // the generator turns the engine as a series motor on the battery against the compression and the friction of the engine
    let resisting = guard::cranking_resistance(definition, state);
    let driving = guard::starter_moment(definition, state, revolutions);
    let balance = if revolutions > 0.0 || driving > resisting {
        driving - resisting
    } else {
        0.0
    };
    state.traction.revolutions = max(revolutions + balance / (governor.inertia * TWO_PI) * dt, 0.0);
}

/// The electric power taken from the generator in the step before \[kW\], and the heating of the train. Without `DEGenUI:` it
/// is less the engine's own needs it carries, which the governor counts itself (`dieselGeneratorLoad`).
fn generator_load(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    let config = &definition.fiz.diesel_electric;
    let efficiency = config.governor.generator_efficiency;
    let revolutions = state.traction.revolutions;
    let mut load = state.traction.engine_power;
    if let Some(circuit) = CircuitView::in_charge(definition, state) {
        // the circuit knows what its generator takes from the shaft; the governor divides by the efficiency again
        load = if circuit.in_vehicle_drive() {
            // at the revolutions the engine has now, with the engine's own needs, the exciter among them
            (circuit.shaft_power_at(revolutions)
                + guard::auxiliary_power(definition, state, 60.0 * revolutions))
                / 1000.0
                * efficiency
        } else {
            0.001 * circuit.shaft_power() * efficiency
        };
    } else if !super::generator::has_tables(&config.generator) {
        load -=
            rows::engine_rpm_ratio(definition, state) * AUXILIARY_SHARE * rows::top(definition, state).power;
    }
    load = max(load, 0.0);
    if state.electrics.heating.on {
        // the heaters are resistors: under the revolutions its generator holds its voltage from, they take less
        let voltage = heating_voltage_share(definition, state);
        load += definition.fiz.heating.power * voltage * voltage;
    }
    load
}

/// The voltage of the generator of the heating against its highest one, 0 to 1; 1 for a heating from another source.
fn heating_voltage_share(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    let source = &definition.fiz.power.heating;
    match &source.details {
        SourceDetails::Generator(generator)
            if source.kind == SourceKind::Generator && generator.max_voltage > 0.0 =>
        {
            clamp(
                state.electrics.heating.generator_voltage.abs() / generator.max_voltage,
                0.0,
                1.0,
            )
        }
        _ => 1.0,
    }
}

/// The engine is held at the revolutions of no power whatever the controller: by the pressure switch of the brake pipe,
/// unless it takes only the excitation, by its temperatures, by the security system braking or by the main circuit
/// (`dieselEngineHeldIdle`).
///
/// This isn't what holds the excitation of the circuit back ([`crate::traction::circuits::CircuitInputs::excitation_held`]),
/// on purpose. Made one, the ST44, whose `PressureSwitchExcitation=Yes` and `OilExcitationPressure` take only the
/// excitation, would pull at full excitation with the brake pipe empty or the pressure of the oil low.
pub(super) fn is_held_idle(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    let by_brake_pipe =
        state.traction.main.relays.pressure_switch && !definition.fiz.engine.pressure_switch.excitation_only;
    // whatever charge the circuit is in: the shunt mode doesn't let go of its protections
    let circuit = state
        .traction
        .circuit
        .as_ref()
        .and_then(|circuit| CircuitView::new(definition, circuit));
    by_brake_pipe
        || state.diesel.guard.load_shed
        || state.traction.excitation.security_idling
        || circuit.is_some_and(|circuit| circuit.is_engine_held_idling())
}

/// The position of the controller a governor with steps of the fill goes by: that of no power with the engine held idling,
/// and no higher than the main circuit lets it, the field shunting of the SM41 holding the valve of the further steps cut
/// (`dieselGovernorPosition`).
fn governor_position(definition: &VehicleDefinition, state: &VehicleState) -> i32 {
    if is_held_idle(definition, state) {
        return positions::no_power(definition);
    }
    let position = state.controllers.main;
    CircuitView::in_charge(definition, state).map_or(position, |circuit| circuit.engine_position(position))
}

/// The power the compressor takes from the shaft of the engine which drives it \[kW\]: `CompressorShaftPower` at the highest
/// revolutions against the full pressure, less against a lower one, `CompressorIdleShare` of it once its governor has cut it
/// out (`dieselCompressorLoad`).
fn compressor_load(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    let governor = &definition.fiz.diesel_electric.governor;
    if governor.compressor_power <= 0.0 {
        return 0.0;
    }
    let full = governor.compressor_power * rows::engine_rpm_ratio(definition, state);
    let compressor = &state.air.supply.compressor;
    if !compressor.running {
        return governor.compressor_idle_share * full;
    }
    // a fault moves the pressure of the governor under 0
    let pressure = if compressor.max_pressure > 0.0 && !compressor.faulty {
        clamp(
            state.air.supply.main_reservoir_pressure / compressor.max_pressure,
            0.0,
            1.0,
        )
    } else {
        1.0
    };
    full * lerp(COMPRESSOR_LEAST_LOAD, 1.0, pressure)
}
