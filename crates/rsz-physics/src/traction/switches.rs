// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/traction.cpp (CurrentSwitch, MaxCurrentSwitch, MinCurrentSwitch, TractionModeSwitch, IncDynamicBrakeLevel, DecDynamicBrakeLevel, DynamicBrakeLevelSet, DynamicBrakeRatio, DynamicBrakeAvailable, DynamicBrakeSwitch, CutOffEngine, EmergencyMotorsSwitch, PutDEListRows, GeneratorPosition), physics/components/inductionmotor.h (SwitchInverter)
//! The switches of the traction: the thresholds of its relays, the source of a dual-mode vehicle, the lever of the
//! electrodynamic brake, the motors and the inverters taken out.

use rsz_core::End;
use rsz_vehicle_def::fiz::{Couplings, DynamicBrakeKind, EngineKind, TrainKind};

use crate::commands::relay::{notify, send_ctrl_to_next};
use crate::commands::{CommandResult, WireCommand};
use crate::controllers::{disconnector, positions};
use crate::definition::VehicleDefinition;
use crate::diesel;
use crate::fleet::{Own, Turn};
use crate::numbers::{clamp, max, min};
use crate::state::VehicleState;
use crate::types::{Damage, Scope, TractionMode};

/// [`crate::VehicleCommand::CurrentSwitch`]: the high or the low current of the start. Of a diesel with a shunt mode it sets
/// that mode alone, as it has no such threshold.
pub fn current_switch(turn: &mut Turn<'_, '_>, on: bool) -> CommandResult {
    let Own {
        definition, state, ..
    } = turn.own();
    let kind = definition.engine();
    if state.controllers.shunt_mode_allowed
        && matches!(kind, EngineKind::DieselEngine | EngineKind::DieselElectric)
    {
        // a 2Ls150 before its direction is set, an SM42 or SP42 at the zero of its controller
        let locked = if kind == EngineKind::DieselEngine {
            state.controllers.direction != 0
        } else {
            !positions::is_no_power(definition, state)
        };
        if locked {
            return Ok(false);
        }
        state.controllers.shunt_mode = on;
        return Ok(true);
    }
    if max_current_switch(turn, on, Scope::Consist)? {
        if turn.definition().train_kind() != TrainKind::Emu {
            min_current_switch(turn, on)?;
        }
        return Ok(true);
    }
    Ok(false)
}

/// [`crate::VehicleCommand::MaxCurrentSwitch`]: the threshold of the overload relay. The relay follows in the step, where its
/// position allows it.
pub fn max_current_switch(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    let asked = &mut turn.state_mut().traction.high_overload_threshold;
    let before = *asked;
    *asked = on;
    notify(
        turn,
        scope,
        WireCommand::MaxCurrentSwitch,
        f64::from(u8::from(on)),
    );
    Ok(on != before)
}

/// The limit of the current from the line, 0 for none, of a vehicle which has one to set (`SetLineCurrentLimit`). A scenery sets
/// it by [`WireCommand::LineCurrentLimit`] for all the locomotives driven together.
pub fn set_line_current_limit(turn: &mut Turn<'_, '_>, current: f64) {
    let Own {
        definition, state, ..
    } = turn.own();
    let limit = &definition.fiz.induction.line_current;
    if limit.highest > 0.0 {
        state.traction.line_current_limit = if current > 0.0 {
            clamp(current, limit.lowest, limit.highest)
        } else {
            0.0
        };
    }
}

/// [`crate::VehicleCommand::MinCurrentSwitch`]: the current under which the automatic start steps on.
pub fn min_current_switch(turn: &mut Turn<'_, '_>, on: bool) -> CommandResult {
    let Own {
        definition, state, ..
    } = turn.own();
    let series = &definition.fiz.series;
    let (low, high) = (series.min_current_low, series.min_current_high);
    let kind = definition.engine();
    let fitted = (kind == EngineKind::ElectricSeriesMotor && high > low)
        || (definition.train_kind() == TrainKind::Emu && kind != EngineKind::ElectricInductionMotor);
    let (from, to) = if on { (low, high) } else { (high, low) };
    if !fitted || state.traction.min_current != from {
        return Ok(false);
    }
    state.traction.min_current = to;
    let cab = state.cab.active;
    if cab != 0 {
        let value = f64::from(u8::from(on));
        send_ctrl_to_next(
            turn,
            WireCommand::MinCurrentSwitch,
            value,
            f64::from(cab),
            Couplings::CONTROL,
        );
    }
    Ok(true)
}

/// [`crate::VehicleCommand::TractionModeSwitch`]: the source of a dual-mode vehicle, chosen only with the line breaker open, or
/// it isn't passed on either, so the train stays on one source.
pub fn traction_mode_switch(turn: &mut Turn<'_, '_>, mode: TractionMode, scope: Scope) -> CommandResult {
    let Own {
        definition, state, ..
    } = turn.own();
    if state.traction.main.line_breaker.closed {
        return Ok(false);
    }
    let before = state.electrics.traction_mode;
    if definition.fiz.power.genset.is_some() {
        state.electrics.traction_mode = mode;
    }
    let changed = state.electrics.traction_mode != before;
    let value = f64::from(u8::from(mode == TractionMode::Genset));
    notify(turn, scope, WireCommand::TractionMode, value);
    Ok(changed)
}

/// The positions of the lever of the electrodynamic brake, if it has one of its own with positions.
fn dynamic_brake_positions(definition: &VehicleDefinition) -> Option<f64> {
    let dynamic = &definition.fiz.brakes.dynamic;
    (dynamic.split_from_pneumatic && dynamic.controller_positions >= 1)
        .then(|| f64::from(dynamic.controller_positions))
}

/// [`crate::VehicleCommand::IncDynamicBrakeLevel`].
pub fn inc_dynamic_brake_level(turn: &mut Turn<'_, '_>, speed: f32) -> CommandResult {
    let Own {
        definition, state, ..
    } = turn.own();
    let Some(positions) = dynamic_brake_positions(definition) else {
        return Ok(false);
    };
    let lever = &mut state.air.brakes.electrodynamic.controller;
    if *lever < 1.0 {
        *lever = min(1.0, *lever + f64::from(speed) / positions);
        return Ok(true);
    }
    Ok(false)
}

/// [`crate::VehicleCommand::DecDynamicBrakeLevel`].
pub fn dec_dynamic_brake_level(turn: &mut Turn<'_, '_>, speed: f32) -> CommandResult {
    let Own {
        definition, state, ..
    } = turn.own();
    let Some(positions) = dynamic_brake_positions(definition) else {
        return Ok(false);
    };
    let lever = &mut state.air.brakes.electrodynamic.controller;
    if *lever > 0.0 {
        *lever = max(0.0, *lever - f64::from(speed) / positions);
        return Ok(true);
    }
    Ok(false)
}

/// [`crate::VehicleCommand::DynamicBrakeLevelSet`].
pub fn dynamic_brake_level_set(turn: &mut Turn<'_, '_>, position: f64) -> CommandResult {
    let Own {
        definition, state, ..
    } = turn.own();
    if !definition.fiz.brakes.dynamic.split_from_pneumatic {
        return Ok(false);
    }
    state.air.brakes.electrodynamic.controller = clamp(position, 0.0, 1.0);
    Ok(true)
}

/// How hard the lever of the electrodynamic brake asks it to brake, 0 to 1; 0 where that brake has none of its own
/// (`DynamicBrakeRatio`).
pub fn dynamic_brake_ratio(turn: &mut Turn<'_, '_>) -> f64 {
    lever_ratio(turn.definition(), turn.state())
}

/// [`dynamic_brake_ratio`] for who has the vehicle in parts.
pub(super) fn lever_ratio(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    if !definition.fiz.brakes.dynamic.split_from_pneumatic {
        return 0.0;
    }
    clamp(state.air.brakes.electrodynamic.controller, 0.0, 1.0)
}

/// Whether the electrodynamic brake of induction motors works at the speed of now: over the speed it goes off at
/// (`DynamicBrakeAvailable`).
pub fn dynamic_brake_available(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    let braking = &definition.fiz.induction.braking;
    // no speeds in the definition: it always works
    braking.full_speed <= 0.001 || state.body.speed >= braking.off_speed
}

/// [`crate::VehicleCommand::DynamicBrakeSwitch`]: the electrodynamic brake switched by hand, of this vehicle and of those the
/// control cable joins it with.
pub fn dynamic_brake_switch(turn: &mut Turn<'_, '_>, on: bool) -> CommandResult {
    let (definition, state) = (turn.definition(), turn.state());
    if definition.fiz.brakes.dynamic.kind != DynamicBrakeKind::Switch
        || !positions::is_no_power(definition, state)
    {
        return Ok(false);
    }
    turn.state_mut().air.brakes.electrodynamic.on = on;
    for end in End::BOTH {
        let coupler = &turn.state().couplers[end];
        let next = coupler
            .coupled
            .filter(|_| coupler.couplings.has(Couplings::CONTROL));
        if let Some(next) = next {
            turn.on(next.vehicle, |other| {
                other.state_mut().air.brakes.electrodynamic.on = on;
            });
        }
    }
    Ok(true)
}

/// [`crate::VehicleCommand::CutOffEngine`]: the damaged motors taken out, with half of the powered axles.
pub fn cut_off_engine(turn: &mut Turn<'_, '_>) -> CommandResult {
    let Own {
        definition, state, ..
    } = turn.own();
    let axles = &mut state.controllers.disconnector.powered_axles;
    if *axles > 0
        && state.cab.active == 0
        && definition.engine() == EngineKind::ElectricSeriesMotor
        && state.body.damage.remove(Damage::ENGINE)
    {
        *axles /= 2;
        return Ok(true);
    }
    Ok(false)
}

/// [`crate::VehicleCommand::EmergencyMotorsSwitch`]: a diesel-electric on a part of its motors, switched only with the master
/// controller at 0. Its positions take the rows of `WWListEmergency:` meanwhile, and the field isn't shunted.
pub fn emergency_motors_switch(turn: &mut Turn<'_, '_>, on: bool) -> CommandResult {
    let Own {
        definition, state, ..
    } = turn.own();
    if !disconnector::is_available(definition)
        || on == state.controllers.disconnector.on
        || !positions::is_no_power(definition, state)
    {
        return Ok(false);
    }
    state.controllers.disconnector.switch(definition, on);
    Ok(true)
}

/// The row of the characteristic of the generator of a diesel-electric now (`GeneratorPosition`). With tables of their own for a
/// part of the motors (`DEGenUIEmergency:`) it is the position of the controller.
pub fn generator_position(turn: &mut Turn<'_, '_>) -> i32 {
    let (definition, state) = (turn.definition(), turn.state());
    let position = state.controllers.main;
    if diesel::generator::has_emergency_tables(&definition.fiz.diesel_electric.generator) {
        return position;
    }
    state
        .controllers
        .disconnector
        .generator_position(definition, position)
}

/// [`crate::VehicleCommand::SwitchInverter`]: an inverter of the induction motors switched on or off by the driver.
pub fn switch_inverter(turn: &mut Turn<'_, '_>, index: usize, on: bool) -> CommandResult {
    let inverters = turn
        .state_mut()
        .traction
        .induction
        .as_mut()
        .map(|motor| &mut motor.inverters);
    let Some(inverter) = inverters.and_then(|inverters| inverters.get_mut(index)) else {
        return Ok(false);
    };
    let changed = inverter.switched_on != on;
    inverter.switched_on = on;
    Ok(changed)
}

#[cfg(test)]
mod tests;
