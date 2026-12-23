// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/bufferstops.cpp
//! The ends of a vehicle against the buffer stops at the free ends of the tracks (`physics.bufferstops`). The model is
//! [`rsz_dynamics::bufferstop`]; the stop is lent to the vehicle for the frame in [`TrackEndState::installation`].

use rsz_core::End;
use rsz_dynamics::bufferstop::{
    ContactInput, ContactResult, Installation, StopNotice, StopOutcome, contact as stop_contact,
};
use rsz_dynamics::collision::{CRUSH_MARK, DRAW_GEAR_CRUSH, EndState, anticlimber_of, buffer_capacity};
use rsz_dynamics::coupler::CouplerType;

use super::crush::{buffer_height_at, collision_kind, crush_curve_at};
use super::derail::derail_in_collision;
use super::state::TrackEndState;
use crate::couplers::damage::damage_coupler;
use crate::couplers::kind;
use crate::definition::VehicleDefinition;
use crate::event::{Event, MessageKind};
use crate::fleet::Turn;
use crate::offtrack::show_crush;
use crate::settings::{BufferStops, CollisionModel};
use crate::state::VehicleState;
use crate::types::{CouplingSet as _, Damage, DerailReason};

/// The vehicle went on, off the stop, by more than this: its next touch is another hit \[m\].
const APART_MARGIN: f64 = 0.1;
/// With `physics.collisions monitor` the hit is followed for so many steps at most: 20 s.
const MONITOR_STEPS: u32 = 2000;
/// Of this length \[s\].
const MONITOR_STEP: f64 = 0.01;

/// Whether the end is apart from its stop, or the stop holds nothing any more: the hit and the stop are left as that has them
/// (`restsApart`).
fn rests_apart(contact: &mut TrackEndState, stop: &mut Installation, gap: f64) -> bool {
    if gap > APART_MARGIN {
        // off the stop: the next touch is another hit
        contact.touching = false;
        contact.reported = false;
        contact.worst = StopOutcome::None;
        contact.vehicle_crush = 0.0;
    }
    if gap < 0.0 && !stop.now.is_spent() {
        return false;
    }
    // apart, the stop as it stands: the absorber extended again, the buffers unloaded
    if !stop.now.is_spent() {
        stop.now.absorber = 0.0;
        stop.now.elastic.reset();
        stop.now.absorbed = 0.0;
        stop.now.sliding = false;
    }
    true
}

/// The end of the vehicle as the stop meets it (`contactInput`).
fn contact_input(
    definition: &VehicleDefinition,
    state: &VehicleState,
    end: End,
    closing: f64,
    gap: f64,
    dt: f64,
) -> ContactInput {
    let coupler = &state.couplers[end];
    let vehicle_kind = collision_kind(definition);
    let made = &definition.couplers[end].crush;
    let curve = crush_curve_at(definition, end);
    // an automatic coupler (or its adapter) has no buffers at the side: its draft gear takes in what its springs do
    let central = kind(definition, coupler, end) == CouplerType::Automatic || coupler.adapter.is_some();
    ContactInput {
        closing,
        penetration: -gap,
        mass: state.body.mass.total,
        vehicle_end: EndState {
            curve,
            crush: coupler.crush,
        },
        buffers: coupler.parameters.buffers,
        vehicle_capacity: if central {
            0.0
        } else {
            buffer_capacity(made, vehicle_kind)
        },
        vehicle_height: buffer_height_at(definition, state, end),
        anticlimber: anticlimber_of(made, vehicle_kind),
        zone: curve.densify,
        stiffness: coupler.parameters.link_stiffness.max(1.0),
        dt,
        ..ContactInput::default()
    }
}

/// What is told of a hit after its speed: how deep the stop is deformed \[m\], its peak force \[kN\], how far it slid \[m\], how far
/// the end is crushed in it \[m\] (`stop_report`).
fn stop_report(stop: &Installation, vehicle_crush: f64) -> [f64; 4] {
    [
        stop.now.crush,
        stop.now.peak_force / 1000.0,
        stop.now.slid,
        vehicle_crush,
    ]
}

/// With `physics.collisions monitor` the vehicle runs off the end as in the original; it is told what the whole hit would be
/// (`logMonitoredHit`).
fn tell_monitored_hit(turn: &mut Turn<'_, '_>, end: End, stop: &Installation, mut input: ContactInput) {
    let contact = &mut turn.state_mut().track_ends[end];
    let speed = input.closing * 3.6;
    if contact.reported || input.closing <= 0.0 {
        return;
    }
    contact.reported = true;
    let mut would = StopOutcome::None;
    let mut vehicle_crush = 0.0;
    let mut copy = stop.clone();
    input.dt = MONITOR_STEP;
    for _ in 0..MONITOR_STEPS {
        let step = stop_contact(&copy.stop, &mut copy.now, &input);
        would = would.worse(step.outcome);
        vehicle_crush += step.vehicle_crush;
        input.closing = step.velocity;
        input.penetration += step.travel;
        input.vehicle_end.crush += step.vehicle_crush;
        if copy.now.is_spent() || step.climbed || (step.touched && step.velocity <= 0.0) {
            break;
        }
    }
    let text = match would {
        StopOutcome::None | StopOutcome::Held => "physics.bufferstop.monitor_held",
        StopOutcome::Damaged => "physics.bufferstop.monitor_damaged",
        StopOutcome::RodeUp => "physics.bufferstop.monitor_rode_up",
        StopOutcome::Demolished => "physics.bufferstop.monitor_demolished",
        StopOutcome::Overrun => "physics.bufferstop.monitor_overrun",
    };
    let [crush, force, slid, vehicle_crush] = stop_report(&copy, vehicle_crush);
    let numbers = [speed, crush, force, slid, vehicle_crush];
    turn.message(MessageKind::Information, text, &numbers, None);
}

/// The end of the vehicle crushed for good, the body shorter by it off the track; crushed past the draw gear, its coupler is gone
/// (`crushEnd`).
fn crush_end(turn: &mut Turn<'_, '_>, end: End, by: f64) {
    let state = turn.state_mut();
    let speed = state.track_ends[end].speed;
    state.track_ends[end].vehicle_crush += by;
    let coupler = &mut state.couplers[end];
    let before = coupler.crush;
    coupler.crush += by;
    let after = coupler.crush;
    let gone = after >= DRAW_GEAR_CRUSH && !coupler.broken && coupler.couplings.is_none();
    show_crush(state);
    if before < CRUSH_MARK && after >= CRUSH_MARK {
        turn.emit(Event::Crushed {
            end,
            depth: after,
            other: None,
        });
        turn.message(
            MessageKind::BadDriving,
            "physics.bufferstop.crushed",
            &[speed, after],
            None,
        );
    }
    if gone {
        damage_coupler(turn, end);
    }
}

/// The hit is over: the log and the scenery are told of it (`reportHit`).
fn report_hit(turn: &mut Turn<'_, '_>, end: End, stop: &Installation) {
    let vehicle = turn.vehicle().name().to_owned();
    let contact = &mut turn.state_mut().track_ends[end];
    contact.reported = true;
    let (outcome, speed) = (contact.worst, contact.speed);
    let [crush, force, slid, vehicle_crush] = stop_report(stop, contact.vehicle_crush);
    let (kind, text) = match outcome {
        StopOutcome::Held => (MessageKind::Information, "physics.bufferstop.held"),
        StopOutcome::None => (MessageKind::BadDriving, "physics.bufferstop.held"),
        StopOutcome::Damaged => (MessageKind::BadDriving, "physics.bufferstop.damaged"),
        StopOutcome::RodeUp => (MessageKind::BadDriving, "physics.bufferstop.rode_up"),
        StopOutcome::Demolished => (MessageKind::BadDriving, "physics.bufferstop.demolished"),
        StopOutcome::Overrun => (MessageKind::BadDriving, "physics.bufferstop.overrun"),
    };
    let notice = StopNotice {
        vehicle,
        track: stop.track.clone(),
        outcome,
        velocity: speed,
    };
    contact.pending = Some(notice.clone());
    turn.emit(Event::BufferStop { end, notice });
    turn.message(kind, text, &[speed, crush, force, slid, vehicle_crush], None);
}

/// The vehicle takes the step of the hit of its end on the stop (`takeHit`).
fn take_hit(turn: &mut Turn<'_, '_>, end: End, stop: &Installation, result: &ContactResult, closing: f64) {
    let direction = end.sign();
    let state = turn.state_mut();
    let contact = &mut state.track_ends[end];
    if !contact.touching {
        // a new hit
        contact.touching = true;
        contact.reported = false;
        contact.speed = closing * 3.6;
        contact.worst = StopOutcome::None;
        contact.vehicle_crush = 0.0;
    }
    contact.worst = contact.worst.worse(result.outcome);
    // the hit changes the velocity alone, as a collision of a pair does
    state.body.velocity = direction * result.velocity;
    if result.vehicle_crush > 0.0 {
        crush_end(turn, end, result.vehicle_crush);
    }
    if result.climbed {
        // it rode up onto the stop: off the rails, with what the stop left it of its speed
        derail_in_collision(turn, DerailReason::CollisionOverride);
        turn.state_mut().body.velocity = direction * result.residual;
    }
    // the hit is over once the vehicle stopped or bounced off, or went on past the stop: the log and the scenery are told of it
    // once
    if !turn.state().track_ends[end].reported
        && (result.velocity <= 0.0 || result.climbed || stop.now.is_spent())
    {
        report_hit(turn, end, stop);
    }
}

/// The buffer stops ahead of the ends press back, crush and stop the vehicle (`buffer_stop_contact`).
pub fn buffer_stop_contact(turn: &mut Turn<'_, '_>, dt: f64) {
    let settings = turn.settings();
    if settings.buffer_stops == BufferStops::Off
        || settings.collisions == CollisionModel::Old
        || !turn.definition().is_rail()
    {
        return;
    }
    for end in End::BOTH {
        if turn.state().body.damage.has(Damage::DERAILED) {
            continue;
        }
        // the stop is out of the state while it is worked on, and goes back in every case
        let Some(mut stop) = turn.state_mut().track_ends[end].installation.take() else {
            continue;
        };
        meet_stop(turn, end, &mut stop, dt);
        turn.state_mut().track_ends[end].installation = Some(stop);
    }
}

fn meet_stop(turn: &mut Turn<'_, '_>, end: End, stop: &mut Installation, dt: f64) {
    let state = turn.state_mut();
    let direction = end.sign();
    let contact = &mut state.track_ends[end];
    // the gap now: the one found at the start of the frame, and the move of the vehicle since, as for the gap to a neighbour
    let gap = contact.gap - direction * state.body.moved;
    if rests_apart(contact, stop, gap) {
        return;
    }
    let closing = direction * state.body.velocity;
    let input = contact_input(turn.definition(), turn.state(), end, closing, gap, dt);
    if turn.settings().collisions == CollisionModel::Monitor {
        tell_monitored_hit(turn, end, stop, input);
        return;
    }
    let result = stop_contact(&stop.stop, &mut stop.now, &input);
    if result.touched {
        take_hit(turn, end, stop, &result, closing);
    }
}
