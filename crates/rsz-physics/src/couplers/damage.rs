// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/collisions.cpp (damage_coupler, repair_coupler, restore_end)
//! A coupler which breaks, and one which is repaired.

use rsz_core::End;
use rsz_dynamics::coupler::CouplerType;
use rsz_vehicle_def::fiz::Couplings;

use super::state::CouplerState;
use super::{kind, physical_at};
use crate::event::{Event, MessageKind};
use crate::fleet::Turn;
use crate::state::VehicleState;
use crate::types::Damage;

/// Breaks the coupler of an end and everything joined there (`damage_coupler`). An articulated one never breaks.
pub fn damage_coupler(turn: &mut Turn<'_, '_>, end: End) {
    let coupler = &turn.state().couplers[end];
    if kind(turn.definition(), coupler, end) == CouplerType::Articulated {
        return;
    }
    let coupled = coupler.coupled;
    // the torn hose empties the brake pipe
    let hose_torn = coupler.couplings.has(Couplings::BRAKE_HOSE);
    let physical = physical_at(turn, end);

    let state = turn.state_mut();
    let first = state.body.damage.insert(Damage::COUPLING);
    state.air.brakes.alarm_chain |= hose_torn;
    let coupler = &mut state.couplers[end];
    coupler.couplings = Couplings(0);
    coupler.broken = true;
    if let Some(coupled) = coupled {
        turn.on(coupled.vehicle, |other| {
            let state = other.state_mut();
            let coupler = &mut state.couplers[coupled.end];
            coupler.couplings = Couplings(0);
            // it broke between the two, so either end can be repaired
            coupler.broken = true;
            // the pipe of the other part of the train empties through the torn hose as well
            state.air.brakes.alarm_chain |= hose_torn && physical;
        });
    }
    if first {
        turn.emit(Event::OutOfTheOrdinary);
    }
    turn.emit(Event::CouplerBroke { end });
    turn.message(
        MessageKind::BadDriving,
        "physics.couplers.broke",
        &[],
        coupled.map(|coupled| coupled.vehicle),
    );
}

/// The end as it was built: not crushed, and nothing of a contact or a hit kept (`restore_end`).
pub fn restore_end(coupler: &mut CouplerState) {
    coupler.crush = 0.0;
    coupler.contact.reset();
    coupler.hit_handled = false;
    coupler.hit_force = 0.0;
    coupler.hit_duration = 0.0;
    coupler.since_crush = f64::INFINITY;
    coupler.crush_monitored = false;
    coupler.inside_reported = false;
    coupler.met = None;
}

/// The coupler as good as new, its end with it; the vehicle without the damage, and the emergency braking of the torn hose,
/// once neither of its couplers is broken.
fn repair(state: &mut VehicleState, end: End) {
    let coupler = &mut state.couplers[end];
    coupler.broken = false;
    coupler.stretch_duration = 0.0;
    coupler.pair.couple();
    restore_end(coupler);
    if End::BOTH.into_iter().any(|end| state.couplers[end].broken) {
        return;
    }
    state.body.damage.remove(Damage::COUPLING);
    // either vehicle of the pair may have been braking through the torn hose
    state.air.brakes.alarm_chain = false;
}

/// Repairs the coupler the one of an end was joined with, if that is broken.
pub(crate) fn repair_other_half(turn: &mut Turn<'_, '_>, end: End) {
    if let Some(coupled) = turn.state().couplers[end].coupled {
        turn.on(coupled.vehicle, |other| {
            if other.state().couplers[coupled.end].broken {
                repair(other.state_mut(), coupled.end);
            }
        });
    }
}

/// Repairs the broken coupler of an end, and the one it was joined with (`repair_coupler`). Returns whether it was broken.
pub fn repair_coupler(turn: &mut Turn<'_, '_>, end: End) -> bool {
    if !turn.state().couplers[end].broken {
        return false;
    }
    repair(turn.state_mut(), end);
    repair_other_half(turn, end);
    turn.message(MessageKind::Information, "physics.couplers.repaired", &[], None);
    true
}
