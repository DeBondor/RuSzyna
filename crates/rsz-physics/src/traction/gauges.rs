// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/traction.cpp (ShowCurrent, ShowCurrentP, ShowEngineRotation, FuseFlagCheck, ResistorsFlagCheck), physics/components/drive.cpp (ShowCurrent)
//! What the gauges and the lamps of a cab show of the traction, also in a cab without motors, of the vehicle it controls.

use rsz_core::{End, VehicleId};
use rsz_vehicle_def::fiz::{Couplings, DynamicBrakeKind, EngineKind, TrainKind};

use crate::controllers::rows::resistors;
use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::state::VehicleState;
use crate::traction::circuits::CircuitView;

/// From which power on \[kW\] a vehicle counts as one with motors.
const WITH_MOTORS: f64 = 0.01;

fn vehicle<'t>(turn: &'t Turn<'_, '_>, id: VehicleId) -> Option<(&'t VehicleDefinition, &'t VehicleState)> {
    turn.other(id)
        .map(|vehicle| (&**vehicle.definition(), &vehicle.state))
}

/// The vehicle with motors joined with an end of another one by the control cable.
fn powered_neighbour(turn: &Turn<'_, '_>, of: VehicleId, end: End) -> Option<VehicleId> {
    let (_, state) = vehicle(turn, of)?;
    let coupler = &state.couplers[end];
    let next = coupler
        .coupled
        .filter(|_| coupler.couplings.has(Couplings::CONTROL))?;
    let (definition, _) = vehicle(turn, next.vehicle)?;
    (definition.power() > WITH_MOTORS).then_some(next.vehicle)
}

/// The vehicle whose motors a cab shows: its own ones, or those of the one coupled with it, of two the one at the rear end.
/// None without any.
fn shown(turn: &Turn<'_, '_>) -> Option<VehicleId> {
    let id = turn.id();
    if turn.definition().power() > WITH_MOTORS {
        return Some(id);
    }
    [End::Rear, End::Front]
        .into_iter()
        .find_map(|end| powered_neighbour(turn, id, end))
}

/// The current an ammeter of the cab shows \[A\]: 0 the whole of it, from 1 on that of a branch of the motors (`ShowCurrent`).
pub fn show_current(turn: &Turn<'_, '_>, ammeter: i32) -> f64 {
    let (definition, state) = (turn.definition(), turn.state());
    if let Some(current) = drive_current(definition, state, ammeter) {
        return current;
    }
    let Some((definition, state)) = shown(turn).and_then(|id| vehicle(turn, id)) else {
        return 0.0;
    };
    match drive_current(definition, state, ammeter) {
        // in whole amperes, from another vehicle
        Some(current) => current.trunc(),
        None => branch_current(definition, state, ammeter),
    }
}

/// The current by the kind of the drive, where that isn't the one of series motors: also of a vehicle without power.
fn drive_current(definition: &VehicleDefinition, state: &VehicleState, ammeter: i32) -> Option<f64> {
    let traction = &state.traction;
    match (definition.engine(), ammeter) {
        (EngineKind::DieselElectric, _) => Some(match CircuitView::in_charge(definition, state) {
            Some(circuit) => circuit.ammeter_current(ammeter),
            None => traction.motor_current.abs(),
        }),
        // the first ammeters of an induction drive show its force, on a scale the `WindingRes` of its definition gives
        (EngineKind::ElectricInductionMotor, 1) => {
            // the share of the resistors gets to none in a vehicle with the keys of it, where the newer original shows nothing
            let share = traction.resistor_share;
            let scale = definition.fiz.series.winding_resistance;
            Some(if share != 0.0 {
                scale * traction.motor_moment / share
            } else {
                0.0
            })
        }
        (EngineKind::ElectricInductionMotor, 2) => {
            let share = traction.induction.as_ref().map_or(0.0, |motor| motor.force_share);
            Some(share * definition.fiz.series.winding_resistance)
        }
        _ => None,
    }
}

/// The current of a branch of the motors, or of all of them (`ShowCurrentP`).
fn branch_current(definition: &VehicleDefinition, state: &VehicleState, ammeter: i32) -> f64 {
    let traction = &state.traction;
    if ammeter <= 0 {
        return traction.total_current.abs().floor();
    }
    let dynamic = &definition.fiz.brakes.dynamic;
    let branches = if dynamic.kind == DynamicBrakeKind::Automatic && state.air.brakes.electrodynamic.on {
        dynamic.ammeters
    } else {
        resistors(definition, state.controllers.main_actual).branches
    };
    // an ET22 changing the connection of its motors has one branch out
    let changing = state.controllers.waits_on_first && definition.train_kind() == TrainKind::Et22;
    if branches < ammeter || (changing && ammeter == branches - 1) {
        0.0
    } else {
        traction.motor_current.abs().floor()
    }
}

/// The revolutions of the engine a tachometer of the cab shows \[1/s\]: 1 of this vehicle, 2 of the next one, 3 of the one
/// behind it (`ShowEngineRotation`).
pub fn show_engine_rotation(turn: &Turn<'_, '_>, tachometer: i32) -> f64 {
    let revolutions = |id: VehicleId| vehicle(turn, id).map(|(_, state)| state.traction.revolutions.abs());
    let id = turn.id();
    let found = match tachometer {
        1 => revolutions(id),
        2 => End::BOTH
            .into_iter()
            .find_map(|end| powered_neighbour(turn, id, end))
            .and_then(revolutions),
        // the third one is looked for behind the same end of the second one, as in the original: one of three which stands the
        // other way round isn't found
        3 => End::BOTH
            .into_iter()
            .find_map(|end| powered_neighbour(turn, powered_neighbour(turn, id, end)?, end))
            .and_then(revolutions),
        _ => None,
    };
    found.unwrap_or(0.0)
}

/// Whether the overload relay of the motors tripped (`FuseFlagCheck`).
pub fn fuse_flag_check(turn: &Turn<'_, '_>) -> bool {
    lamp(turn, |state| state.traction.fuse_blown)
}

/// Whether the motors run on their resistors (`ResistorsFlagCheck`).
pub fn resistors_flag_check(turn: &Turn<'_, '_>) -> bool {
    lamp(turn, |state| state.traction.resistors_on)
}

/// A lamp of the vehicle whose motors the cab shows.
fn lamp(turn: &Turn<'_, '_>, lit: impl Fn(&VehicleState) -> bool) -> bool {
    shown(turn)
        .and_then(|id| vehicle(turn, id))
        .is_some_and(|(_, state)| lit(state))
}

#[cfg(test)]
mod tests;
