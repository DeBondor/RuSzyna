// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/motordisconnector.h (RowOf, NormalRow), physics/components/drive.cpp (EngineRpmRatio, EngineIdleRpm, EngineMaxRpm), physics/vehicle.h (DElist)
//! What a position of the controller of a diesel-electric gives (`WWList:`), and the range of the revolutions of an engine.

use rsz_vehicle_def::fiz::{EngineKind, GeneratorPosition, ShuntModeGenerator};

use super::generator::POSITIONS;
use super::numbers::clamp;
use crate::controllers::positions;
use crate::definition::VehicleDefinition;
use crate::state::VehicleState;

static NO_POSITION: GeneratorPosition = GeneratorPosition {
    rpm: 0.0,
    power: 0.0,
    max_voltage: 0.0,
    max_current: 0.0,
    shunt_mode: ShuntModeGenerator {
        min_voltage: 0.0,
        max_voltage: 0.0,
        min_power: 0.0,
        max_power: 0.0,
    },
};

/// The row of a position of `WWList:`, whatever the vehicle runs on. One which isn't there is all zeros.
pub fn normal(definition: &VehicleDefinition, position: i32) -> &GeneratorPosition {
    usize::try_from(position)
        .ok()
        .and_then(|position| definition.fiz.diesel_electric.positions.get(position))
        .unwrap_or(&NO_POSITION)
}

/// The row of a position now (`DElist`): of `WWListEmergency:` with a part of the motors taken out, if the definition has
/// it; the rows it lacks are those of `WWList:`.
pub fn generator<'d>(
    definition: &'d VehicleDefinition,
    state: &VehicleState,
    position: i32,
) -> &'d GeneratorPosition {
    let emergency = &definition.fiz.diesel_electric.emergency_positions;
    if !state.controllers.disconnector.on || emergency.is_empty() {
        return normal(definition, position);
    }
    let row = usize::try_from(position)
        .ok()
        .and_then(|position| emergency.get(position));
    match row {
        Some(row) => row,
        None if position <= last(definition) => normal(definition, position),
        None => &NO_POSITION,
    }
}

/// The last position of the controller, as far as the tables go.
fn last(definition: &VehicleDefinition) -> i32 {
    let most = i32::try_from(POSITIONS - 1).unwrap_or(i32::MAX);
    definition.fiz.control.main_positions.clamp(0, most)
}

/// The row of the last position now: the greatest revolutions and power.
pub fn top<'d>(definition: &'d VehicleDefinition, state: &VehicleState) -> &'d GeneratorPosition {
    generator(definition, state, definition.fiz.control.main_positions)
}

/// The revolutions of the engine against its highest ones, 0 to 1 (`EngineRPMRatio`). 1 for a vehicle whose engine isn't a
/// diesel.
pub fn engine_rpm_ratio(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    let revolutions = state.traction.revolutions.abs();
    let ratio = match definition.engine() {
        EngineKind::DieselEngine => revolutions / definition.fiz.engine.max_revolutions,
        EngineKind::DieselElectric => 60.0 * revolutions / top(definition, state).rpm,
        _ => return 1.0,
    };
    // an engine at a stand of a definition without its revolutions is 0/0
    if ratio.is_nan() {
        return 0.0;
    }
    clamp(ratio, 0.0, 1.0)
}

/// The idle revolutions of the engine \[1/min\] (`EngineIdleRPM`); beyond all numbers for a vehicle without a diesel.
pub fn engine_idle_rpm(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    match definition.engine() {
        EngineKind::DieselEngine => definition.fiz.diesel.min_revolutions * 60.0,
        EngineKind::DieselElectric => generator(definition, state, positions::no_power(definition)).rpm,
        _ => f64::MAX,
    }
}

/// The highest revolutions of the engine \[1/min\] (`EngineMaxRPM`); beyond all numbers for a vehicle without a diesel.
pub fn engine_max_rpm(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    match definition.engine() {
        EngineKind::DieselEngine => definition.fiz.diesel.max_revolutions * 60.0,
        EngineKind::DieselElectric => top(definition, state).rpm,
        _ => f64::MAX,
    }
}
