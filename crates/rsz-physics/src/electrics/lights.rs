// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/electrics.cpp (LightsCheck, CompartmentLightsSwitch, CompartmentLightsSwitchOff, clampDimmerPosition, currentDimPosition, stepDimmerPosition, LightsPresetCabLight)
//! The lights of the compartments, the dimmer of the headlights, and what a preset of the lights does to the light of the
//! cab.

use rsz_vehicle_def::fiz::{DimmerPosition, Start};

use crate::commands::CommandResult;
use crate::commands::relay::notify;
use crate::commands::wire::WireCommand;
use crate::definition::VehicleDefinition;
use crate::fleet::{Own, Turn};
use crate::state::VehicleState;
use crate::types::Scope;

/// The lights of the compartments.
pub fn lights_check(turn: &mut Turn<'_, '_>, _dt: f64) {
    let Own {
        definition, state, ..
    } = turn.own();
    let electrics = &mut state.electrics;
    let low_voltage = &electrics.low_voltage;
    let lights = &mut electrics.lights;
    let light = &mut lights.compartments;
    let by_hand = definition.fiz.control.starts.compartment_lights == Start::Manual;
    // once lit they stay on without the switch, until switched off by the other one
    light.active =
        low_voltage.is_available() && !light.disabled && (light.active || !by_hand || light.enabled);
    let supply = if low_voltage.power_110v {
        1.0
    } else if low_voltage.power_24v {
        0.5
    } else {
        0.0
    };
    let lit = if light.active { 1.0_f32 } else { 0.0 };
    lights.compartment_intensity = lit * supply * lights.compartment_dimming;
}

/// [`crate::VehicleCommand::CompartmentLightsSwitch`]. Automatic lights ignore it, and don't pass it on.
pub fn compartment_lights_switch(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    if turn.definition().fiz.control.starts.compartment_lights == Start::Automatic {
        return Ok(false);
    }
    let lights = &mut turn.state_mut().electrics.lights.compartments;
    let before = std::mem::replace(&mut lights.enabled, on);
    let value = f64::from(u8::from(on));
    notify(turn, scope, WireCommand::CompartmentLightsSwitch, value);
    Ok(turn.state().electrics.lights.compartments.enabled != before)
}

/// [`crate::VehicleCommand::CompartmentLightsSwitchOff`]. Automatic lights ignore it, and don't pass it on.
pub fn compartment_lights_switch_off(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    if turn.definition().fiz.control.starts.compartment_lights == Start::Automatic {
        return Ok(false);
    }
    let lights = &mut turn.state_mut().electrics.lights.compartments;
    let before = std::mem::replace(&mut lights.disabled, on);
    let value = f64::from(u8::from(on));
    notify(turn, scope, WireCommand::CompartmentLightsSwitchOff, value);
    Ok(turn.state().electrics.lights.compartments.disabled != before)
}

/// The last position of the dimmer, None for a dimmer without positions.
fn last_dimmer(definition: &VehicleDefinition) -> Option<i32> {
    i32::try_from(definition.fiz.lights.dimmer.len())
        .ok()
        .and_then(|count| (count > 0).then_some(count - 1))
}

/// The nearest position the dimmer has, 0 without any (`clampDimmerPosition`).
pub fn clamp_dimmer_position(definition: &VehicleDefinition, position: i32) -> i32 {
    last_dimmer(definition).map_or(0, |last| position.clamp(0, last))
}

/// What the dimmer does to the headlights in its position now; nothing in one it hasn't (`currentDimPosition`).
pub fn dimmer_position(definition: &VehicleDefinition, state: &VehicleState) -> DimmerPosition {
    usize::try_from(state.electrics.lights.dimmer)
        .ok()
        .and_then(|position| definition.fiz.lights.dimmer.get(position))
        .cloned()
        .unwrap_or_default()
}

/// [`crate::VehicleCommand::StepDimmerPosition`]. Past its ends a dimmer which goes round comes to the other one.
pub fn step_dimmer_position(turn: &mut Turn<'_, '_>, step: i32) -> CommandResult {
    let Own {
        definition, state, ..
    } = turn.own();
    let Some(last) = last_dimmer(definition) else {
        return Ok(false);
    };
    let position = &mut state.electrics.lights.dimmer;
    let current = clamp_dimmer_position(definition, *position);
    let mut next = current.saturating_add(step);
    if !(0..=last).contains(&next) {
        next = match (definition.fiz.lights.dimmer_cycles, next < 0) {
            (false, _) => current,
            (true, true) => last,
            (true, false) => 0,
        };
    }
    Ok(std::mem::replace(position, next) != next)
}

/// What a preset of the lights does to the light of the cab (`lights_preset_cablight`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CabLight {
    /// It lights it.
    pub on: bool,
    /// Dimmed.
    pub dimmed: bool,
}

/// What the position of the switch of the lights, counted from 1, does to the light of the cab. None for one which leaves it to
/// its own switch (`LightsPresetCabLight`).
pub fn preset_cab_light(definition: &VehicleDefinition, position: i32) -> Option<CabLight> {
    let row = usize::try_from(position).ok()?.checked_sub(1)?;
    let flags = definition.fiz.lights.presets.get(row)?.cab_light?;
    (flags >= 0).then_some(CabLight {
        on: flags & 1 != 0,
        dimmed: flags & 2 != 0,
    })
}
