// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/collisions.cpp (crush_hit, note_meeting, buffer_stop_of, record_hit)
//! The hit past the buffers with `physics.collisions new`: the ends crush, the draw gears tear off, one vehicle climbs onto the
//! other.

use rsz_core::{End, VehicleId};
use rsz_dynamics::collision::{
    CRUSH_MARK, DRAW_GEAR_CRUSH, EndState, HIT_WINDOW, HitInput, INSIDE_MARGIN, OverrideInput,
    anticlimber_of, buffer_capacity, hit, override_of,
};
use rsz_dynamics::coupler::{CouplerType, Stop, impact_force, solid_hit_loss};
use rsz_dynamics::derailment::Outcome;
use rsz_vehicle_def::fiz::Couplings;

use super::compression_at;
use super::crush::{buffer_height_at, collision_kind, crush_curve_at, running_gear_crush};
use super::derail::derail_in_collision;
use crate::couplers::damage::damage_coupler;
use crate::couplers::state::CouplerState;
use crate::couplers::{fitted, kind, physical_at, velocity_difference};
use crate::definition::VehicleDefinition;
use crate::event::{Event, MessageKind};
use crate::fleet::Turn;
use crate::offtrack::show_crush;
use crate::settings::CollisionModel;
use crate::state::VehicleState;
use crate::types::{CouplingSet as _, Damage, DerailReason, facing_sign, pull_sign};

/// A vehicle which doesn't move, whatever hits it \[kg\].
const IMMOVABLE: f64 = 1e12;

/// What one vehicle of the pair is before the hit.
pub(super) struct Side {
    id: VehicleId,
    end: End,
    /// \[kg\].
    mass: f64,
    /// Without what its wheels turn with \[kg\].
    body_mass: f64,
    derailed: bool,
    outcome: Outcome,
    /// How deep its end is crushed \[m\].
    pub(super) crush: f64,
    /// \[m\].
    buffer_height: f64,
    anticlimber: bool,
    /// The energy its buffers take in \[J\].
    capacity: f64,
    /// Its coupler has no buffers at the side.
    central: bool,
}

impl Side {
    /// The energy its buffers take in \[J\]; an automatic coupler has none at the side.
    pub(super) fn capacity(&self) -> f64 {
        if self.central { 0.0 } else { self.capacity }
    }

    pub(super) fn new(id: VehicleId, definition: &VehicleDefinition, state: &VehicleState, end: End) -> Self {
        let coupler = &state.couplers[end];
        let vehicle_kind = collision_kind(definition);
        let made = &definition.couplers[end].crush;
        Self {
            id,
            end,
            mass: state.body.mass.total,
            body_mass: state.body.mass.total - definition.fiz.body.rotating_mass,
            derailed: state.body.damage.has(Damage::DERAILED),
            outcome: state.derailment.outcome,
            crush: coupler.crush,
            buffer_height: buffer_height_at(definition, state, end),
            anticlimber: anticlimber_of(made, vehicle_kind),
            capacity: buffer_capacity(made, vehicle_kind),
            central: kind(definition, coupler, end) == CouplerType::Automatic || coupler.adapter.is_some(),
        }
    }
}

/// Off the rails it sits lower, unless it got off them climbing onto another vehicle: then this end of it is up there or still on
/// its bogie on the rails.
fn sits_lower(state: &VehicleState) -> bool {
    state.body.damage.has(Damage::DERAILED) && state.derailment.collision != DerailReason::CollisionOverride
}

/// The steel parts of both ends in series \[N/m\] (`steel_stiffness`).
fn steel_stiffness(first: &CouplerState, second: &CouplerState) -> f64 {
    let first = first.parameters.link_stiffness.max(1.0);
    let second = second.parameters.link_stiffness.max(1.0);
    first * second / (first + second)
}

/// How far the ends of a pair go into each other at the stop of their buffers, the crush of both ends with it \[m\]
/// (`buffer_stop_of`).
fn buffer_stop_of(
    first: (&VehicleDefinition, &CouplerState, End),
    second: (&VehicleDefinition, &CouplerState, End),
) -> f64 {
    let made = fitted(first.0, first.2).buffer_travel + fitted(second.0, second.2).buffer_travel;
    let physical = first.1.parameters.buffers.travel + second.1.parameters.buffers.travel;
    made.max(physical) + first.1.crush + second.1.crush
}

/// The hit of the pair in the step, for the push off the track: the peak force and how long it acted (`record_hit`).
fn record_hit(coupler: &mut CouplerState, force: f64, duration: f64) {
    coupler.hit_force = coupler.hit_force.max(force);
    coupler.hit_duration = coupler.hit_duration.max(duration);
}

/// Changes the couplers of both vehicles of the pair the same way.
fn both(turn: &mut Turn<'_, '_>, end: End, other: (VehicleId, End), change: impl Fn(&mut CouplerState)) {
    change(&mut turn.state_mut().couplers[end]);
    turn.on(other.0, |turn| change(&mut turn.state_mut().couplers[other.1]));
}

/// The end met the neighbour from outside, so what they do inside each other is a hit (`note_meeting`).
pub fn note_meeting(turn: &mut Turn<'_, '_>, end: End, dt: f64) {
    let Some(neighbour) = turn.state().neighbours[end] else {
        return;
    };
    let Some(other) = turn.neighbour(end) else {
        return;
    };
    let coupler = &turn.state().couplers[end];
    let closing = coupler.closing.max(0.0);
    let stop = buffer_stop_of(
        (turn.definition(), coupler, end),
        (other.definition, other.coupler(), other.end),
    );
    if -f64::from(neighbour.distance) > stop + INSIDE_MARGIN + closing * dt {
        return;
    }
    let (id, other_id, other_end) = (turn.id(), other.id, other.end);
    turn.state_mut().couplers[end].met = Some(other_id);
    turn.on(other_id, |other| {
        other.state_mut().couplers[other_end].met = Some(id);
    });
}

/// The hit of the step past the buffers. Returns whether it was one which crushed; the hit of the original follows otherwise.
pub(super) fn crush_hit(turn: &mut Turn<'_, '_>, end: End, dt: f64) -> bool {
    let settings = turn.settings();
    let Some(neighbour) = turn.state().neighbours[end] else {
        return false;
    };
    let Some(other) = turn.neighbour(end) else {
        return false;
    };
    let pair = (other.id, other.end);
    let physical = physical_at(turn, end);
    let coupler = &turn.state().couplers[end];
    let other_coupler = other.coupler();
    // the buffers pressed all the way, not the draw gear pulled all the way, and the pair still closing in
    let buffers = if physical {
        coupler.pair.stop == Stop::Buffers
    } else {
        coupler.deflection < 0.0
    };
    let closing = -velocity_difference(turn.state(), end, other.state, other.end) * pull_sign(end);
    if !settings.crash_damage || !buffers || closing <= 0.0 {
        // the hit is over, the next one is another one for the monitor
        both(turn, end, pair, |coupler| coupler.crush_monitored = false);
        return false;
    }
    // put down by the scenery inside each other: pressed past the stop of the buffers and the crush of the ends by more than a
    // hit takes them in a step. the hit of the original pushes them apart; their springs, the stops at both ends and the
    // neighbours found at either end there make up any closing velocity, not a hit.
    // ends that crushed in the last second are in a hit, not put down: the distance to the neighbour lags the movement by the
    // steps of a frame. the crush left from an earlier hit doesn't count: a vehicle put down against a crushed end later is
    // inside it. nor is a pair that met from outside put down, however far in it went after. both ends keep it: a repair rebuilds
    // the ends of the repaired vehicle alone, and a pair which one of them forgot is put down inside each other again, whichever
    // of the two looks at it first
    let stop = buffer_stop_of(
        (turn.definition(), coupler, end),
        (other.definition, other_coupler, other.end),
    );
    let overlap = -f64::from(neighbour.distance);
    let in_hit = coupler.since_crush < HIT_WINDOW || other_coupler.since_crush < HIT_WINDOW;
    let met = coupler.met == Some(other.id) && other_coupler.met == Some(turn.id());
    if !in_hit && !met && overlap > stop + INSIDE_MARGIN + closing * dt {
        let reported = coupler.inside_reported;
        // nor is what their springs took in pressed past the stop and back a hit, for as long as the buffers touch
        both(turn, end, pair, |coupler| {
            coupler.contact.inside();
            coupler.inside_reported = true;
        });
        if !reported {
            turn.message(
                MessageKind::Fault,
                "physics.collision.inside",
                &[overlap - stop],
                Some(pair.0),
            );
        }
        return false;
    }
    // parting at the start of the step: what closes the pair in now is the knock of a hit of either vehicle in the step, not a hit
    // of this pair. the hit of the original takes it; a pair still closing in at the start of the next step is a hit
    if coupler.closing < 0.0 {
        return false;
    }
    let own = Side::new(turn.id(), turn.definition(), turn.state(), end);
    let far = Side::new(other.id, other.definition, other.state, other.end);
    // a vehicle derailed the way of the original stays where it is, whatever hits it from outside its train. the vehicles coupled
    // to it push it on, as the train behind a derailed vehicle does
    let coupled = !coupler.couplings.is_none();
    let is_wall = |side: &Side| !coupled && side.derailed && side.outcome == Outcome::None;
    let (wall, other_wall) = (is_wall(&own), is_wall(&far));
    if wall && other_wall {
        return false;
    }
    let mass = if wall { IMMOVABLE } else { own.mass };
    let other_mass = if other_wall { IMMOVABLE } else { far.mass };
    let loss = if physical {
        solid_hit_loss(&coupler.parameters, &other_coupler.parameters)
    } else {
        (fitted(turn.definition(), end).beta + fitted(other.definition, other.end).beta) / 2.0
    };
    let first = EndState {
        curve: crush_curve_at(turn.definition(), end),
        crush: own.crush,
    };
    let second = EndState {
        curve: crush_curve_at(other.definition, other.end),
        crush: far.crush,
    };
    let springs = compression_at(coupler, end);
    let monitor = settings.collisions == CollisionModel::Monitor;
    // the crush takes only what the hit brings past what the buffers of EN 15551 of both ends take in. an automatic coupler (or its
    // adapter) has no buffers at the side: its draft gear takes in what its springs do
    let reduced = mass * other_mass / (mass + other_mass);
    let capacity = if own.central || far.central {
        0.0
    } else {
        own.capacity + far.capacity
    };
    let input = HitInput {
        velocity: closing,
        mass1: mass,
        mass2: other_mass,
        restitution: (1.0 - loss).max(0.0).sqrt(),
        stiffness: steel_stiffness(coupler, other_coupler),
        springs,
        // the monitor takes the whole hit at once, over a second, longer than the crush of any hit lasts
        dt: if monitor { 1.0 } else { dt },
        start_velocity: Some(coupler.closing),
        budget: coupler
            .contact
            .budget(reduced, closing.max(coupler.closing), capacity),
    };
    let result = hit(&first, &second, &input);
    let monitored = coupler.crush_monitored;
    // the override, by the crush of both ends
    let climbing_of = |lower: [bool; 2], crush1: f64, crush2: f64| OverrideInput {
        crush1,
        crush2,
        mass1: own.body_mass,
        mass2: far.body_mass,
        height1: own.buffer_height,
        height2: far.buffer_height,
        derailed1: lower[0],
        derailed2: lower[1],
        anticlimber1: own.anticlimber,
        anticlimber2: far.anticlimber,
        zone1: first.curve.densify,
        zone2: second.curve.densify,
    };
    let lower = [sits_lower(turn.state()), sits_lower(other.state)];
    if monitor {
        if let Some(result) = result
            && !monitored
        {
            both(turn, end, pair, |coupler| coupler.crush_monitored = true);
            let reports = &mut turn.state_mut().derailment.crush_reports;
            *reports = reports.saturating_add(1);
            let (crush1, crush2) = (own.crush + result.crush1, far.crush + result.crush2);
            let climbed = override_of(&climbing_of(lower, crush1, crush2));
            let text = match (climbed.first, climbed.second) {
                (true, true) => "physics.collision.monitor_both_leave",
                (true, false) => "physics.collision.monitor_rides_up",
                (false, true) => "physics.collision.monitor_ridden_over",
                (false, false) => "physics.collision.monitor_both_stay",
            };
            let numbers = [closing * 3.6, crush1, crush2, result.force / 1000.0];
            turn.message(MessageKind::Information, text, &numbers, Some(pair.0));
        }
        return false;
    }
    let Some(result) = result else {
        // the steel takes it, the hit of the original follows; its peak, under the force an end gives at, for the push off the
        // track
        let weaker = first
            .curve
            .force(first.crush)
            .min(second.curve.force(second.crush));
        let peak = (springs + impact_force(closing, input.stiffness, mass, other_mass)).min(weaker);
        let duration = dt.min((1.0 + input.restitution) * (reduced / input.stiffness).sqrt());
        both(turn, end, pair, |coupler| record_hit(coupler, peak, duration));
        return false;
    };

    // the hit at the force the weaker end gives at pushes the vehicles apart: the velocities alone change, along the axis of this
    // vehicle
    let apart = if end == End::Front { -1.0 } else { 1.0 };
    let facing = facing_sign(end, far.end);
    if !wall {
        turn.state_mut().body.velocity += apart * result.impulse / mass;
    }
    if !other_wall {
        turn.on(far.id, |other| {
            other.state_mut().body.velocity -= apart * result.impulse / other_mass * facing;
        });
    }
    both(turn, end, pair, |coupler| {
        // the other vehicle doesn't take it again in this step
        coupler.hit_handled = true;
        // the pair is in its hit, for the check of the vehicles put down inside each other
        coupler.since_crush = 0.0;
        record_hit(coupler, result.force, result.duration);
        // the energy the crush took, for the count of the contact of both vehicles
        coupler.contact.crushed(result.work);
    });
    let hit = Crushed {
        speed: closing * 3.6,
        force: result.force / 1000.0,
    };
    let crush1 = deepen(turn, &own, result.crush1, &hit, far.id);
    let crush2 = turn
        .on(far.id, |other| deepen(other, &far, result.crush2, &hit, own.id))
        .unwrap_or(far.crush);
    tear_draw_gear(turn, end, &far, crush1, crush2);

    // the end crushed deep enough lets one vehicle climb onto the other one
    let climbed = override_of(&climbing_of(lower, crush1, crush2));
    let numbers = [hit.speed, crush1 + crush2, own.buffer_height, far.buffer_height];
    if climbed.first {
        climb(turn, &numbers, far.id);
    }
    if climbed.second {
        let numbers = [numbers[0], numbers[1], numbers[3], numbers[2]];
        turn.on(far.id, |other| climb(other, &numbers, own.id));
    }
    lose_running_gear(turn, end, &hit);
    turn.on(far.id, |other| lose_running_gear(other, far.end, &hit));
    true
}

/// What is told of a hit.
pub(super) struct Crushed {
    /// \[km/h\].
    pub(super) speed: f64,
    /// \[kN\].
    pub(super) force: f64,
}

/// Crushes an end deeper for good. Returns how deep it is \[m\].
pub(super) fn deepen(turn: &mut Turn<'_, '_>, side: &Side, by: f64, hit: &Crushed, other: VehicleId) -> f64 {
    let state = turn.state_mut();
    let crush = &mut state.couplers[side.end].crush;
    let before = *crush;
    *crush += by;
    let after = *crush;
    // the body shorter by it, off the track
    show_crush(state);
    if before < CRUSH_MARK && after >= CRUSH_MARK {
        turn.emit(Event::Crushed {
            end: side.end,
            depth: after,
            other: Some(other),
        });
        turn.message(
            MessageKind::BadDriving,
            "physics.collision.crushed",
            &[hit.speed, after, hit.force],
            Some(other),
        );
    }
    after
}

/// The crushed headstock tears off the draw gear, with the brake hose: both parts of the train brake in emergency. The coupler of
/// an end not coupled is gone as well, it doesn't couple any more.
fn tear_draw_gear(turn: &mut Turn<'_, '_>, end: End, far: &Side, crush1: f64, crush2: f64) {
    let coupler = &turn.state().couplers[end];
    if coupler.couplings.is_none() {
        if crush1 >= DRAW_GEAR_CRUSH && !coupler.broken {
            damage_coupler(turn, end);
        }
        turn.on(far.id, |other| {
            if crush2 >= DRAW_GEAR_CRUSH && !other.state().couplers[far.end].broken {
                damage_coupler(other, far.end);
            }
        });
    } else if crush1.max(crush2) >= DRAW_GEAR_CRUSH {
        let hose = coupler.couplings.has(Couplings::BRAKE_HOSE);
        damage_coupler(turn, end);
        if hose {
            turn.on(far.id, |other| {
                other.state_mut().air.brakes.alarm_chain = true;
            });
        }
    }
}

/// The vehicle rides up onto the other one, unless it is off the rails already.
fn climb(turn: &mut Turn<'_, '_>, numbers: &[f64], other: VehicleId) {
    if derail_in_collision(turn, DerailReason::CollisionOverride) {
        turn.message(
            MessageKind::BadDriving,
            "physics.collision.rode_up",
            numbers,
            Some(other),
        );
    }
}

/// An end crushed back to its running gear tears the body off its bogie, off the rails it lifts or sinks to.
pub(super) fn lose_running_gear(turn: &mut Turn<'_, '_>, end: End, hit: &Crushed) {
    let crush = turn.state().couplers[end].crush;
    let Some(reach) = running_gear_crush(turn.definition(), end).filter(|reach| crush >= *reach) else {
        return;
    };
    if derail_in_collision(turn, DerailReason::CollisionOverride) {
        turn.message(
            MessageKind::BadDriving,
            "physics.collision.body_torn",
            &[hit.speed, crush, reach],
            None,
        );
    }
}
