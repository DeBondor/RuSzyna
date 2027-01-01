// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/drive.h, physics/components/drive.cpp, physics/components/traction.cpp (TractionForce, UpdateVentilators, UpdateResistorBlowers, UpdateEnginePower, VoltageRelaysCheck, DumbTractionForce, WheelsDrivenTractionForce)
//! The drive of each kind of engine in the step: its force, its voltage, its power and its ventilators. A `match` on the
//! kind stands in the place of the classes of the original.

use rsz_core::math;
use rsz_vehicle_def::fiz::{
    DynamicBrakeControl, DynamicBrakeKind, EngineKind, PowerKind, ResistorFans, SourceDetails, SourceKind,
};

use super::{induction, relays, series};
use crate::controllers::{self, positions};
use crate::definition::VehicleDefinition;
use crate::diesel;
use crate::electrics;
use crate::fleet::{Own, Turn};
use crate::numbers::{clamp, max, min};
use crate::state::VehicleState;
use crate::traction::circuits::CircuitView;
use crate::types::{TWO_PI, sign};

/// The tractive force of the vehicle \[N\], above 0 towards its front (`TractionForce`). Of an electric one also the current
/// it takes. Only called with a power in the definition. What the vehicle is pushed with is held to
/// [`crate::security::state::SecurityState::acceleration_cap`], the force of its motors isn't.
pub fn traction_force(turn: &mut Turn<'_, '_>, dt: f64) -> f64 {
    turn.state_mut().traction.force = 0.0;
    let transmission = diesel::update_engine_revolutions(turn, dt);
    let traction = &mut turn.state_mut().traction;
    traction.crank_angle += traction.revolutions * dt;
    if traction.crank_angle > TWO_PI {
        traction.crank_angle %= TWO_PI;
    }
    // before the reverser is asked: with it back in neutral the fans still have to run down
    update_ventilators(turn, dt);
    let position_ratio = update_engine_power(turn);
    relays::check_voltage_relays(turn);

    let kind = turn.definition().engine();
    if kind == EngineKind::DieselElectric {
        before_electric_force(turn, dt);
    }
    if turn.state().controllers.direction != 0 {
        match kind {
            EngineKind::Dumb => dumb_force(turn, position_ratio),
            EngineKind::WheelsDriven => hand_force(turn, dt),
            EngineKind::ElectricSeriesMotor => series::traction_force(turn, dt),
            EngineKind::ElectricInductionMotor => induction::traction_force(turn, dt),
            EngineKind::DieselEngine => diesel::engine_traction_force(turn, dt, transmission),
            EngineKind::DieselElectric => {
                diesel::electric_traction_force(turn, transmission.revolutions, dt);
                let (definition, state) = (turn.definition(), turn.state());
                if state.diesel.dynamic_brake.level > 0.0 && !diesel::circuit_brakes(definition, state) {
                    // braking: no power asked for, so the drive above gave no force
                    diesel::apply_dynamic_brake(turn, dt);
                }
            }
            EngineKind::None | EngineKind::SteamEngine | EngineKind::Main => {}
        }
    }
    match kind {
        EngineKind::DieselElectric => add_own_losses(turn),
        // the original has no model of a steam engine. Its reverser is the cut-off, so it is asked in neutral too
        EngineKind::SteamEngine => {
            diesel::steam_traction_force(turn, dt);
        }
        _ => {}
    }
    let state = turn.state();
    let most = state.security.acceleration_cap * state.body.mass.total;
    if most > 0.0 {
        clamp(state.traction.force, -most, most)
    } else {
        state.traction.force
    }
}

/// The voltage given to the motors in the step, into [`crate::traction::state::TractionState::engine_voltage`]
/// (`UpdateEngineVoltage`).
pub fn update_engine_voltage(turn: &mut Turn<'_, '_>, dt: f64) {
    let voltage = if turn.definition().engine() == EngineKind::ElectricSeriesMotor {
        turn.state_mut().traction.main.contactors.since_switch += dt;
        let voltage = if turn.state().traction.main.line_breaker.closed {
            electrics::engine_source_voltage(turn)
        } else {
            0.0
        };
        // the way the vehicle goes is in the sign of the voltage, in place of a reverser in the circuit
        let state = turn.state();
        let direction = if state.cab.active == 0 {
            state.controllers.direction
        } else {
            state.controllers.direction_absolute
        };
        voltage * f64::from(direction)
    } else if turn.definition().power() > 1.0 {
        electrics::traction_supply_voltage(turn)
    } else {
        0.0
    };
    turn.state_mut().traction.engine_voltage = voltage;
}

/// The engine in the step: the automatic start of series motors, a diesel engine. Returns whether a relay clicked
/// (`UpdateEngine`).
pub fn update_engine(turn: &mut Turn<'_, '_>, dt: f64) -> bool {
    match turn.definition().engine() {
        EngineKind::ElectricSeriesMotor => controllers::auto_relay_check(turn),
        EngineKind::DieselEngine => diesel::update(turn, dt),
        EngineKind::DieselElectric => {
            let relay = diesel::update(turn, dt);
            diesel::electric_fuel(turn, dt);
            relay
        }
        _ => false,
    }
}

/// Whether the source of the main circuit has its power, for the line breaker to close, before the generator set of a
/// dual-mode vehicle has its say (`MainsPowerAvailable`).
pub fn mains_power_available(turn: &mut Turn<'_, '_>) -> bool {
    let low_voltage = &turn.state().electrics.low_voltage;
    match turn.definition().engine() {
        EngineKind::Dumb | EngineKind::DieselEngine | EngineKind::DieselElectric => low_voltage.power_24v,
        EngineKind::ElectricSeriesMotor | EngineKind::ElectricInductionMotor => {
            let fiz = &turn.definition().fiz;
            // closed ahead of the pantographs it runs on the low voltage, else it needs the voltage of the source
            if fiz.control.starts.pantographs_require_line_breaker {
                low_voltage.is_available()
            } else {
                let system = turn
                    .definition()
                    .supply_system(turn.state().traction.supply_system);
                let most = system.map_or(fiz.power.engine.max_voltage, |system| system.max_voltage);
                electrics::engine_source_voltage(turn) > 0.5 * most
            }
        }
        EngineKind::None | EngineKind::WheelsDriven | EngineKind::SteamEngine | EngineKind::Main => true,
    }
}

/// The position of the controller at which the line contactors of a diesel-electric close: the first one, or that its main
/// circuit by its own parts says (`LineContactorsPosition`).
pub fn line_contactors_position(definition: &VehicleDefinition, state: &VehicleState) -> i32 {
    CircuitView::in_charge(definition, state).map_or(1, |circuit| circuit.contactors_position())
}

/// The fans of the starting resistors, and the ones of the radiators of a diesel (`UpdateVentilators`).
fn update_ventilators(turn: &mut Turn<'_, '_>, dt: f64) {
    let kind = turn.definition().engine();
    let powered = kind == EngineKind::ElectricSeriesMotor && electrics::main_circuit_powered(turn);
    let Own {
        definition, state, ..
    } = turn.own();
    let speed = definition.fiz.series.fan_acceleration;
    match kind {
        EngineKind::ElectricSeriesMotor => {
            if powered {
                update_resistor_fans(definition, state, dt);
            } else {
                state.traction.resistor_fan_revolutions *= max(0.0, 1.0 - speed * dt);
            }
        }
        EngineKind::DieselEngine => update_radiator_fans(state, dt),
        EngineKind::DieselElectric => {
            // here these are the blowers of the motors, whatever fans the definition has
            let traction = &mut state.traction;
            let fans = &mut traction.resistor_fan_revolutions;
            if traction.main.line_breaker.closed {
                *fans += clamp(traction.revolutions - *fans, -100.0, 50.0) * dt;
            } else {
                *fans *= max(0.0, 1.0 - speed * dt);
            }
            update_radiator_fans(state, dt);
        }
        _ => {}
    }
}

/// The fans of the starting resistors with the main circuit powered, switched by hand or by the current
/// (`UpdateResistorBlowers`).
fn update_resistor_fans(definition: &VehicleDefinition, state: &mut VehicleState, dt: f64) {
    let series = &definition.fiz.series;
    let (speed, most) = (series.fan_acceleration, series.fan_max_revolutions);
    let row = controllers::rows::resistors(definition, state.controllers.main_actual);
    let on_resistors = row.resistance > series.fan_cut_off;
    let traction = &state.traction;
    let forced = traction.resistor_fans_forced;
    let target = match series.fans {
        ResistorFans::None => return,
        ResistorFans::Manual => {
            (forced || (state.controllers.direction != 0 && on_resistors)).then_some(most)
        }
        ResistorFans::Automatic => {
            let current = min(f64::from(series.max_current_high), traction.motor_current.abs());
            let nominal = f64::from(series.max_current_low);
            let axles = f64::from(state.controllers.disconnector.powered_axles);
            let brakes = definition.fiz.brakes.dynamic.kind == DynamicBrakeKind::Automatic
                && state.air.brakes.electrodynamic.on;
            if traction.total_current.abs() > series.fan_min_current && on_resistors {
                Some(most * min(1.0, current / axles / series.fan_min_current) * current / nominal)
            } else if brakes {
                Some(most * current / nominal)
            } else {
                forced.then_some(most)
            }
        }
    };
    let fans = &mut state.traction.resistor_fan_revolutions;
    match target {
        Some(target) => *fans += (target - *fans) * speed * dt,
        None => *fans *= max(0.0, 1.0 - speed * dt),
    }
}

/// The fans of the radiators follow the revolutions asked for while the engine runs, and run down without it.
fn update_radiator_fans(state: &mut VehicleState, dt: f64) {
    let running = state.traction.main.line_breaker.closed;
    let heat = &mut state.diesel.heat;
    for (fan, target) in [
        (&mut heat.fan, heat.fan_target),
        (&mut heat.auxiliary_fan, heat.auxiliary_fan_target),
    ] {
        if running {
            let step = clamp(f64::from(target - *fan), -100.0, 50.0) * dt;
            *fan += step as f32;
        } else {
            // the faster they turn the faster they stop, as in the original: a mistake there, which takes a fan of a
            // hundred revolutions to a stand at once
            *fan *= max(0.0, 1.0 - f64::from(*fan) * dt) as f32;
        }
    }
}

/// The power of a dumb engine or of a diesel one which drives the wheels. Returns the share of the power a dumb one is set to
/// (`UpdateEnginePower`).
fn update_engine_power(turn: &mut Turn<'_, '_>) -> f64 {
    let Own {
        definition, state, ..
    } = turn.own();
    match definition.engine() {
        EngineKind::Dumb => {
            let control = &definition.fiz.control;
            let position = state.controllers.main.saturating_add(state.controllers.second);
            let positions = control.main_positions.saturating_add(control.second_positions);
            let ratio = f64::from(position) / (f64::from(positions) + 0.01);
            state.traction.engine_power = definition.power() * ratio;
            ratio
        }
        EngineKind::DieselEngine => {
            let revolutions = state.traction.revolutions;
            let moment = state.traction.motor_moment;
            state.diesel.engine.power = moment * revolutions * (TWO_PI / 1000.0);
            state.traction.engine_power =
                (definition.fiz.diesel.standing_moment + moment) * revolutions * (TWO_PI / 1000.0);
            0.0
        }
        EngineKind::DieselElectric => {
            // worked out with the force, in two steps
            state.traction.engine_power = 0.0;
            0.0
        }
        _ => 0.0,
    }
}

/// The dynamic brake of a diesel-electric follows its lever before the force, and its main circuit by its own parts runs on
/// with the reverser in neutral, its line contactors open: the current and the load of the engine fall away.
fn before_electric_force(turn: &mut Turn<'_, '_>, dt: f64) {
    if turn.definition().fiz.diesel_electric.dynamic_brake.control != DynamicBrakeControl::None {
        diesel::update_dynamic_brake(turn, dt);
    }
    let (definition, state) = (turn.definition(), turn.state());
    let alone = CircuitView::in_charge(definition, state).is_some_and(|circuit| !circuit.in_vehicle_drive());
    if state.controllers.direction == 0 && alone {
        diesel::electric_circuit_step(turn, dt);
    }
}

/// A rough share of the power of a diesel-electric for its friction and the like. Not with the characteristic of the generator
/// (`DEGenUI:`), whose power is that of the generator itself, the losses of the engine being in the fuel it burns idling.
fn add_own_losses(turn: &mut Turn<'_, '_>) {
    let Own {
        definition, state, ..
    } = turn.own();
    let own_parts =
        CircuitView::in_charge(definition, state).is_some_and(|circuit| !circuit.in_vehicle_drive());
    if own_parts || diesel::generator::has_tables(&definition.fiz.diesel_electric.generator) {
        return;
    }
    let ratio = diesel::rows::engine_rpm_ratio(definition, state);
    let top = diesel::rows::top(definition, state).power;
    state.traction.engine_power += ratio * 0.15 * top;
}

/// The force of an engine without a model of its own: a share of its power (`DumbTractionForce`).
fn dumb_force(turn: &mut Turn<'_, '_>, position_ratio: f64) {
    let Own {
        definition, state, ..
    } = turn.own();
    let most = definition.fiz.engine.max_force;
    state.traction.force = if state.traction.main.line_breaker.closed && state.cab.active != 0 {
        let force = if state.body.speed > 0.1 {
            min(1000.0 * definition.power() / state.body.velocity.abs(), most) * position_ratio
        } else {
            most * position_ratio
        };
        force * f64::from(state.controllers.direction_absolute)
    } else {
        0.0
    };
}

/// The force of the hands of the crew on the crank of a rail bicycle (`WheelsDrivenTractionForce`).
fn hand_force(turn: &mut Turn<'_, '_>, dt: f64) {
    let Own {
        definition, state, ..
    } = turn.own();
    let delay = positions::delays(definition, state).up;
    let source = &definition.fiz.power.engine;
    let traction = &mut state.traction;
    if source.kind == SourceKind::Internal
        && matches!(source.details, SourceDetails::Internal(PowerKind::Bio))
    {
        traction.force = sign(math::sin(traction.crank_angle))
            * traction.pulse.force
            * definition.fiz.engine.transmission.ratio;
    }
    // the timer never starts anew in the original either: once the delay of the controller has passed since the vehicle was
    // put down, a push lasts one step
    let pulse = &mut traction.pulse;
    pulse.timer += dt;
    if pulse.timer > delay {
        pulse.force = 0.0;
        if pulse.count > 0 {
            pulse.count -= 1;
        }
    }
    traction.engine_power = traction.force * (1.0 + state.body.speed);
}

#[cfg(test)]
mod tests;
