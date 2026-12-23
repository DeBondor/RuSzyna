// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/collisions.cpp (rerail, repair_damage)
//! A vehicle put back on the rails, and one repaired.

use rsz_core::End;
use rsz_dynamics::derailment::{Outcome, Reason};

use crate::body::sleep;
use crate::collisions::state::DerailmentState;
use crate::couplers::damage::restore_end;
use crate::fleet::Turn;
use crate::offtrack;
use crate::types::{Damage, DerailReason, Faults, WakeCause};

/// Puts the vehicle back on the rails (`rerail`). What derailed it before has no say in how it leaves the track the next time.
pub fn rerail(turn: &mut Turn<'_, '_>) {
    let own = turn.own();
    let state = own.state;
    state.body.damage.remove(Damage::DERAILED);
    state.off_track = offtrack::initial();
    let before = &state.derailment;
    state.derailment = DerailmentState {
        outcome: Outcome::None,
        reason: Reason::None,
        collision: DerailReason::None,
        // the counts of the reports go on
        reports: before.reports,
        crush_reports: before.crush_reports,
        ..DerailmentState::default()
    };
    // back on the axis of the track, which the derailment shifted the vehicle off; a road vehicle keeps its place on the road
    if own.definition.is_rail() {
        state.body.offset_across = 0.0;
        state.body.offset_up = 0.0;
    }
    // a derailed vehicle which stopped sleeps with the friction of the derailment: it wakes for that of the rails
    sleep::switch_physics(turn, true, WakeCause::Command);
}

/// Repairs all the damage of the vehicle, its crushed ends too, and puts it back on the rails (`repair_damage`). The original
/// lets its broken couplers be.
pub fn repair_damage(turn: &mut Turn<'_, '_>) {
    let state = turn.state_mut();
    state.body.damage = Damage::NONE;
    state.body.faults = Faults::NONE;
    state.body.wheels.flat = 0.0;
    state.air.brakes.alarm_chain = false;
    state.air.supply.compressor.faulty = false;
    for end in End::BOTH {
        restore_end(&mut state.couplers[end]);
    }
    rerail(turn);
}
