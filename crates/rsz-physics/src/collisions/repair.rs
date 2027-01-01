// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/collisions.cpp (rerail, repair_damage)
//! A vehicle put back on the rails, and one repaired.

use rsz_core::End;
use rsz_dynamics::derailment::{Outcome, Reason};

use crate::body::damage::set_equipment_faults;
use crate::body::sleep;
use crate::collisions::state::DerailmentState;
use crate::couplers::damage::{repair_other_half, restore_end};
use crate::fleet::Turn;
use crate::offtrack;
use crate::types::{Damage, DerailReason, Faults, WakeCause};

/// Puts the vehicle back on the rails (`rerail`). What derailed it before has no say in how it leaves the track the next time.
pub fn rerail(turn: &mut Turn<'_, '_>) {
    let own = turn.own();
    let state = own.state;
    state.body.damage.remove(Damage::DERAILED);
    // the brake hoses its derailment tore are whole again; those of a broken coupler wait for its repair
    // (MaSzyna-EU07/maszyna#1347)
    let broken = End::BOTH.into_iter().any(|end| state.couplers[end].broken);
    if state.derailment.outcome != Outcome::None && !broken {
        state.air.brakes.alarm_chain = false;
    }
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

/// Repairs all the damage of the vehicle, its crushed ends and its torn couplers too, and puts it back on the rails
/// (`repair_damage`). Since MaSzyna-EU07/maszyna#1347 the original repairs the couplers as well, with the other half of each:
/// the vehicle that is on may be in the part of the train which isn't repaired, and the two wouldn't couple again.
pub fn repair_damage(turn: &mut Turn<'_, '_>) {
    turn.state_mut().body.damage = Damage::NONE;
    set_equipment_faults(turn, Faults::NONE);
    let state = turn.state_mut();
    state.body.wheels.flat = 0.0;
    state.air.brakes.alarm_chain = false;
    for end in End::BOTH {
        if turn.state().couplers[end].broken {
            repair_other_half(turn, end);
        }
        let coupler = &mut turn.state_mut().couplers[end];
        restore_end(coupler);
        coupler.broken = false;
        coupler.stretch_duration = 0.0;
    }
    rerail(turn);
}
