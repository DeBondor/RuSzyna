// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/tractioncut.h (TractionCut), physics/vehicle.h (ShuntDriveOn, CurrentSwitchOn), vehicle/multipletraction.cpp
//! The traction of induction motors cut off over a speed (in the newer original only, feat/gama-physics): over the one of the
//! vehicle, over the one of its shunting mode and over the one on its generator set, each only with its key. Only the demand
//! of the traction is taken away, so the force goes and comes back at the rate of the drive, and the electrodynamic brake
//! works as without it.

use rsz_core::math;

use rsz_core::{End, VehicleId};
use rsz_vehicle_def::fiz::Couplings;

use super::switches::max_current_switch;
use crate::definition::VehicleDefinition;
use crate::electrics;
use crate::electrics::sources::genset_selected;
use crate::fleet::{Own, Turn};
use crate::state::VehicleState;
use crate::types::Scope;

/// The most vehicles in multiple, should their couplings go round in a circle.
const LONGEST_TRAIN: usize = 300;

/// The drive has a shunting mode (`HasShuntMode`): `ShuntVmax`.
pub fn has_shunt_mode(definition: &VehicleDefinition) -> bool {
    definition.fiz.induction.traction_cut.shunt_speed > 0.0
}

/// The shunting mode of the drive is on (`ShuntDriveOn`). It is set by the switch of the high threshold of the overload relay.
pub fn shunt_drive_on(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    has_shunt_mode(definition) && state.traction.high_overload_threshold
}

/// The switch of the motor currents is on (`CurrentSwitchOn`): of the shunting mode where the drive has none of its own, as
/// long as it is allowed, otherwise of the high threshold of the overload relay.
pub fn current_switch_on(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    if state.controllers.shunt_mode_allowed && !has_shunt_mode(definition) {
        state.controllers.shunt_mode
    } else {
        state.traction.high_overload_threshold
    }
}

/// Slow enough for the traction to come back once the driver asks for no power (`WaitsForZero`).
pub fn waits_for_zero(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    let cut = &definition.fiz.induction.traction_cut;
    state.traction.cut_by_speed && cut.reset_at_zero && state.body.speed <= cut.reset_speed
}

/// The driver looks after the drives of every engine in multiple with this one (`multiple_traction::drives_wait_for_zero`):
/// switches their shunting mode off, which would hold the train at the speed of shunting, and says whether one of them waits for
/// him to ask for no power, for its traction to come back.
pub fn drives_wait_for_zero(turn: &mut Turn<'_, '_>) -> bool {
    let mut waits = false;
    for id in in_multiple(turn) {
        let asks = turn.on(id, |engine| {
            let Own {
                definition, state, ..
            } = engine.own();
            if shunt_drive_on(definition, state) {
                // a switch has no number to be wrong
                let _ = max_current_switch(engine, false, Scope::Local);
            }
            // one with no power in its main circuit doesn't take the zero, and isn't to hold the others back
            waits_for_zero(engine.definition(), engine.state()) && electrics::main_circuit_powered(engine)
        });
        waits |= asks.unwrap_or(false);
    }
    waits
}

/// The vehicles worked by the control cable with this one, itself first (`for_each_controlled`).
fn in_multiple(turn: &Turn<'_, '_>) -> Vec<VehicleId> {
    let mut vehicles = vec![turn.id()];
    for side in End::BOTH {
        let (mut here, mut end) = (turn.id(), side);
        while vehicles.len() < LONGEST_TRAIN {
            let next = turn.other(here).and_then(|vehicle| {
                let coupler = &vehicle.state.couplers[end];
                coupler
                    .coupled
                    .filter(|_| coupler.couplings.has(Couplings::CONTROL))
            });
            let Some(next) = next else { break };
            vehicles.push(next.vehicle);
            (here, end) = (next.vehicle, next.end.other());
        }
    }
    vehicles
}

/// The speed and whether the driver asks for no power noted (`Follow`), in every step: the driver may have both behind them at
/// the speed of the return, with the brake on or the line breaker open.
pub(super) fn follow(definition: &VehicleDefinition, state: &mut VehicleState, powered: bool) {
    let cut = &definition.fiz.induction.traction_cut;
    if cut.speed <= 0.0 {
        return;
    }
    // without the main circuit, or cut off by the train protection, the demand is 0 whatever the driver asks for
    let released = state.controllers.integrated.effective <= 0.0
        && powered
        && !state.security.protection.atp.demand().traction_cut_off;
    if state.body.speed > cut.speed {
        state.traction.cut_by_speed = true;
    } else if state.body.speed <= cut.reset_speed && (!cut.reset_at_zero || released) {
        state.traction.cut_by_speed = false;
    }
}

/// What is left of the demand of the traction, 0 to 1 (`Allow`).
pub(super) fn allow(definition: &VehicleDefinition, state: &VehicleState, demand: f64) -> f64 {
    let cut = &definition.fiz.induction.traction_cut;
    let speed = state.body.speed;
    let shunting = shunt_drive_on(definition, state);
    let on_genset = genset_selected(state) && cut.genset_speed > 0.0;
    if state.traction.cut_by_speed
        || (shunting && speed > cut.shunt_speed)
        || (on_genset && speed > cut.genset_speed)
    {
        return 0.0;
    }
    if !shunting {
        return demand;
    }
    // the demand which gives its share of the force: by the logarithmic characteristic that is ln(1 + 4 demand) / ln(5)
    let logarithmic = definition.induction.as_ref().is_some_and(|drive| drive.log_force);
    if logarithmic {
        0.25 * (math::pow(1.0 + 4.0 * demand, cut.shunt_force_ratio) - 1.0)
    } else {
        demand * cut.shunt_force_ratio
    }
}
