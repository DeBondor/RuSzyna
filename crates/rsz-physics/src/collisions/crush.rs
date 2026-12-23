// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/collisions.cpp (collision_kind, crush_curve_at, buffer_height_at, EndGivesAt, CrushEnd)
//! What the ends of a vehicle crush like past their buffers.

use rsz_core::End;
use rsz_dynamics::collision::{CrushCurve, VehicleKind, buffer_height, crush_of, running_gear_reach};
use rsz_vehicle_def::fiz::EngineKind;

use crate::commands::{CommandError, CommandResult};
use crate::definition::VehicleDefinition;
use crate::event::{Event, MessageKind};
use crate::fleet::Turn;
use crate::offtrack::contact::BUFFER_LENGTH;
use crate::state::VehicleState;

/// What kind of a body it is, for the figures its definition doesn't give (`collision_kind`).
pub fn collision_kind(definition: &VehicleDefinition) -> VehicleKind {
    let powered = !matches!(definition.engine(), EngineKind::None | EngineKind::Dumb);
    let passengers = definition
        .fiz
        .load
        .accepted
        .iter()
        .any(|load| load.name.to_ascii_lowercase().starts_with("passenger"));
    // a coach heats its compartments; the crash zone is a matter of each end
    let passenger = definition.is_multiple_unit()
        || passengers
        || (!powered && definition.fiz.heating.power > 0.0);
    VehicleKind::of(powered, passenger, false)
}

/// How an end gives as it crushes (`crush_curve_at`).
pub fn crush_curve_at(definition: &VehicleDefinition, end: End) -> CrushCurve {
    crush_of(&definition.couplers[end].crush, collision_kind(definition))
}

/// The height of the buffers of an end over the rail with the load the vehicle has \[m\] (`buffer_height_at`).
pub fn buffer_height_at(definition: &VehicleDefinition, state: &VehicleState, end: End) -> f64 {
    let most = definition.fiz.load.max;
    let share = if most > 0.0 {
        f64::from(state.load.amount / most)
    } else {
        0.0
    };
    buffer_height(
        &definition.couplers[end].crush,
        collision_kind(definition),
        share,
    )
}

/// The force an end gives at now \[N\] (`EndGivesAt`).
pub fn end_gives_at(definition: &VehicleDefinition, state: &VehicleState, end: End) -> f64 {
    crush_curve_at(definition, end).force(state.couplers[end].crush)
}

/// How deep the end crushes before it reaches the running gear \[m\]: the outer axle, of the bogie or of a two-axle vehicle, the
/// buffers in front of the headstock left out. None where the dimensions of its definition don't place the running gear behind
/// the crush zone of the end (`running_gear_crush`).
pub(super) fn running_gear_crush(definition: &VehicleDefinition, end: End) -> Option<f64> {
    let wheels = &definition.fiz.wheels;
    running_gear_reach(
        definition.length(),
        wheels.bogie_distance,
        wheels.bogie_axle_distance,
        BUFFER_LENGTH,
        crush_curve_at(definition, end).densify,
    )
}

/// [`crate::VehicleCommand::CrushEnd`]: the end of a car crushed deeper in a road collision (`CrushEnd`).
pub fn crush_end(turn: &mut Turn<'_, '_>, end: End, depth: f64, _why: &str) -> CommandResult {
    if !depth.is_finite() {
        return Err(CommandError::OutOfRange("depth of the crush".into()));
    }
    let limit = crush_curve_at(turn.definition(), end).limit;
    let crush = &mut turn.state_mut().couplers[end].crush;
    let crushed = (*crush + depth.max(0.0)).min(limit);
    if crushed <= *crush {
        return Ok(false);
    }
    *crush = crushed;
    turn.emit(Event::Crushed {
        end,
        depth: crushed,
        other: None,
    });
    turn.message(
        MessageKind::BadDriving,
        "physics.collision.crushed_on_road",
        &[crushed],
        None,
    );
    Ok(true)
}
