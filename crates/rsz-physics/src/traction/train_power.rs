// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/trainpower.cpp
//! The most power a train of units with induction motors in multiple takes from the line (`TrainPmax`), shared out over its
//! powered vehicles.

use std::f64::consts::PI;

use rsz_vehicle_def::fiz::Couplings;

use crate::air::blending::line;
use crate::electrics;
use crate::electrics::sources::genset_selected;
use crate::fleet::Turn;
use crate::numbers::{max, min};
use crate::types::End;

/// What a vehicle which keeps to the limit has, in kW.
struct Share {
    /// The limit itself.
    limit: f64,
    /// The traction power of its working inverters (`WorkingTractionPower`).
    working: f64,
    /// What it takes from the line without driving, its motors cut out or not.
    no_load: f64,
}

/// What a vehicle has of that; none for one without the limit, and for one on its generator set, which takes nothing from the
/// line.
fn share(turn: &Turn<'_, '_>) -> Option<Share> {
    let (definition, state) = (turn.definition(), turn.state());
    let config = definition.drive(state.traction.supply_system)?;
    let limit = definition.fiz.induction.traction.train_max_power;
    if limit <= 0.0 || genset_selected(state) {
        return None;
    }
    let active = state
        .traction
        .induction
        .as_ref()
        .map_or(0, |motor| motor.active_inverters());
    let working = match config.inverter_count {
        0 => 0.0,
        count => config.max_power(state.body.speed) * active as f64 / f64::from(count),
    };
    let no_load = if electrics::main_circuit_powered(turn) {
        0.001 * state.traction.engine_voltage * config.converter.no_load_current
    } else {
        0.0
    };
    Some(Share {
        limit,
        working,
        no_load,
    })
}

/// The most power of the traction of this vehicle, at the wheels and with all its inverters working \[kW\]: its part of what the
/// train may take from the line, over what its vehicles take with no load, through the losses of the drive. None without a limit
/// (`TrainTractionPowerLimit`).
pub(super) fn limit(turn: &mut Turn<'_, '_>) -> Option<f64> {
    let own = share(turn).filter(|own| own.working > 0.0)?;
    let me = turn.id();
    let mut others = Vec::new();
    for end in [End::Front, End::Rear] {
        let (beyond, _) = line(turn, me, end, Couplings::CONTROL);
        let comes_round = beyond.iter().skip(1).position(|vehicle| *vehicle == me);
        others.extend(beyond.iter().skip(1).take(comes_round.unwrap_or(usize::MAX)));
        if comes_round.is_some() {
            break;
        }
    }
    let (mut lowest, mut available, mut no_load) = (own.limit, own.working, own.no_load);
    for vehicle in others {
        if let Some(theirs) = turn.on(vehicle, |turn| share(turn)).flatten() {
            lowest = min(lowest, theirs.limit);
            available += theirs.working;
            no_load += theirs.no_load;
        }
    }
    let (definition, state) = (turn.definition(), turn.state());
    let config = definition.drive(state.traction.supply_system)?;
    let winding = &config.winding;
    // of the wheels to the line, as in the limit of the most current
    let efficiency = 2.0 * PI * winding.torque_per_current / winding.pole_pairs / winding.volts_per_hertz;
    let from_line = max(0.0, lowest - no_load) * own.working / available;
    let working_share = own.working / config.max_power(state.body.speed);
    Some(from_line * efficiency / working_share)
}
