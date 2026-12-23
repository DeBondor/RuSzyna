// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/collisions.cpp (Derail, derail, derail_in_collision, derail_forked, derail_at_switch, DerailFlank, pull_off, WreckOnRoad, check_derailment, DerailmentState, centre_of_gravity, leaves_track)
//! The ways a vehicle leaves the rails.
//!
//! With `physics.derailment new` and in the physical collisions it stays upright or falls on its side and slides on, see
//! [`Outcome`]. By the model of the original it is stopped at once, whatever its speed, and [`Outcome::None`] marks it.

use std::cmp::Ordering;

use rsz_core::{End, math};
use rsz_dynamics::adhesion::WheelsetAdhesion;
use rsz_dynamics::collision::CARRIED_CLOSING;
use rsz_dynamics::derailment::{
    self, Outcome, Reason, TrackState, VehicleClass, Verdict, default_centre_of_gravity, limit_answers_for,
    limited_verdict, line_curvature, loaded_centre_of_gravity,
};
use rsz_vehicle_def::fiz::{Couplings, EngineKind};

use crate::body::kinematic::change_train_velocity;
use crate::commands::CommandResult;
use crate::definition::VehicleDefinition;
use crate::electrics;
use crate::event::{Event, MessageKind};
use crate::fleet::Turn;
use crate::input::{TrackShape, TrackSurface};
use crate::offtrack::LeavingCause;
use crate::settings::{CollisionModel, DerailmentModel, Settings};
use crate::state::VehicleState;
use crate::types::{Damage, DerailReason, Scope};

/// What the scenery is told of a derailment the way of the original or in a collision (`reason_of`).
fn told_reason(reason: DerailReason) -> Reason {
    match reason {
        DerailReason::EndOfTrack => Reason::EndOfTrack,
        DerailReason::TooFast => Reason::Overspeed,
        DerailReason::GaugeMismatch => Reason::TrackGauge,
        DerailReason::WrongTrackType => Reason::TrackType,
        DerailReason::Collision => Reason::Collision,
        DerailReason::TrailedSwitch => Reason::TrailedSwitch,
        DerailReason::CollisionOverride => Reason::Overriding,
        DerailReason::CollisionPushedOff => Reason::PushedOff,
        DerailReason::None => Reason::Other,
    }
}

/// The text of a derailment the way of the original, if it has one (`log_derailment`).
fn text_of(reason: DerailReason) -> Option<(MessageKind, &'static str)> {
    use MessageKind::{BadDriving, Fault, Information};
    match reason {
        DerailReason::EndOfTrack => Some((BadDriving, "physics.derailment.end_of_track")),
        DerailReason::TooFast => Some((BadDriving, "physics.derailment.too_fast")),
        // a mistake of the scenery, both of them
        DerailReason::GaugeMismatch => Some((Fault, "physics.derailment.wrong_gauge")),
        DerailReason::WrongTrackType => Some((Fault, "physics.derailment.wrong_track")),
        // the collision has a text of its own
        DerailReason::Collision => Some((Information, "physics.derailment.collision")),
        DerailReason::TrailedSwitch => Some((BadDriving, "physics.derailment.trailed_switch")),
        _ => None,
    }
}

/// How a vehicle leaves the rails, which differs from one way to another.
struct Leaving {
    outcome: Outcome,
    cause: LeavingCause,
    acceleration: f64,
    side: i32,
    /// None where the original tells the scenery nothing.
    reason: Option<Reason>,
    /// A slow one stops its axles.
    stops_axles: bool,
    tears_hoses: bool,
    forgets_push: bool,
    forgets_criteria: bool,
}

impl Default for Leaving {
    /// Upright: the flange climbed the rail, it slides on the sleepers.
    fn default() -> Self {
        Self {
            outcome: Outcome::OffRails,
            cause: LeavingCause::OffRails,
            acceleration: 0.0,
            side: 0,
            reason: None,
            stops_axles: true,
            tears_hoses: true,
            forgets_push: false,
            forgets_criteria: true,
        }
    }
}

/// A derailed vehicle tears its brake hoses: the brake pipe vents and the rest of the train brakes in emergency
/// (`tear_brake_hoses`).
fn tear_brake_hoses(state: &mut VehicleState) {
    if End::BOTH
        .into_iter()
        .any(|end| state.couplers[end].couplings.has(Couplings::BRAKE_HOSE))
    {
        state.air.brakes.alarm_chain = true;
    }
}

/// The original has a stopped vehicle spin its axles for ever after a collision otherwise.
fn stop_axles(state: &mut VehicleState) {
    if state.body.speed < 5.0 {
        let wheels = &mut state.body.wheels;
        wheels.revolutions = 0.0;
        wheels.slipping = false;
        wheels.wheelsets = WheelsetAdhesion::default();
    }
}

/// What derailed it, and how fast it went (`noteDerailment`).
fn note(state: &mut VehicleState, reason: Reason) {
    state.derailment.reason = reason;
    state.derailment.speed = state.body.velocity.abs() * 3.6;
}

/// Opens the line breaker of a vehicle which derailed. Whether it was closed doesn't matter.
fn open_line_breaker(turn: &mut Turn<'_, '_>) {
    let _ = electrics::main_switch(turn, false, Scope::Local);
}

/// Tells the world.
fn tell(turn: &mut Turn<'_, '_>, reason: Reason, speed: f64) {
    let outcome = turn.state().derailment.outcome;
    turn.emit(Event::OutOfTheOrdinary);
    turn.emit(Event::Derailed {
        reason,
        outcome,
        speed,
    });
}

/// Returns whether the vehicle left the rails; not one which is off them already.
fn leave(turn: &mut Turn<'_, '_>, leaving: &Leaving) -> bool {
    let state = turn.state_mut();
    if !state.body.damage.insert(Damage::DERAILED) {
        return false;
    }
    let derailment = &mut state.derailment;
    derailment.outcome = leaving.outcome;
    derailment.cause = leaving.cause;
    derailment.acceleration = leaving.acceleration;
    derailment.side = leaving.side;
    if let Some(reason) = leaving.reason {
        note(state, reason);
    }
    let speed = state.body.velocity.abs() * 3.6;
    open_line_breaker(turn);
    let state = turn.state_mut();
    if leaving.stops_axles {
        stop_axles(state);
    }
    if leaving.tears_hoses {
        tear_brake_hoses(state);
    }
    if leaving.forgets_criteria {
        state.derailment.monitor.reset();
    }
    if leaving.forgets_push {
        state.derailment.pushed_off.reset();
    }
    tell(turn, leaving.reason.unwrap_or(Reason::None), speed);
    true
}

/// The vehicle climbs onto the one it ran into, loses its running gear, or is pushed off the track (`derail_in_collision`).
/// Upright, it slides on the sleepers and keeps passing the forces on. Returns whether it did.
pub(super) fn derail_in_collision(turn: &mut Turn<'_, '_>, reason: DerailReason) -> bool {
    let left = leave(
        turn,
        &Leaving {
            cause: LeavingCause::Collision,
            reason: Some(told_reason(reason)),
            forgets_push: true,
            ..Leaving::default()
        },
    );
    if left {
        turn.state_mut().derailment.collision = reason;
    }
    left
}

/// [`crate::VehicleCommand::DerailForked`]: it runs forked on a switch, its ends on two tracks (`derail_forked`).
pub fn derail_forked(turn: &mut Turn<'_, '_>, side: i32, why: &str) -> CommandResult {
    at_switch(turn, side, None, "physics.derailment.forked", why)
}

/// [`crate::VehicleCommand::DerailAtSwitch`]: it leaves the track to the side the other way of the switch lies on
/// (`derail_at_switch`).
pub fn derail_at_switch(turn: &mut Turn<'_, '_>, side: i32, reason: Reason, why: &str) -> CommandResult {
    let reason = (reason != Reason::None).then_some(reason);
    at_switch(turn, side, reason, "physics.derailment.at_switch", why)
}

fn at_switch(
    turn: &mut Turn<'_, '_>,
    side: i32,
    reason: Option<Reason>,
    text: &'static str,
    why: &str,
) -> CommandResult {
    let left = leave(
        turn,
        &Leaving {
            side,
            reason,
            ..Leaving::default()
        },
    );
    if left {
        let speed = turn.state().body.speed;
        turn.message_because(MessageKind::BadDriving, text, &[speed], None, why);
    }
    Ok(left)
}

/// [`crate::VehicleCommand::DerailFlank`]: hit from the side it is pushed over the rail to that side (`DerailFlank`).
pub fn derail_flank(turn: &mut Turn<'_, '_>, side: i32, acceleration: f64, why: &str) -> CommandResult {
    let left = leave(
        turn,
        &Leaving {
            cause: LeavingCause::PulledOff,
            acceleration,
            side,
            reason: Some(Reason::FlankCollision),
            forgets_push: true,
            ..Leaving::default()
        },
    );
    if left {
        let speed = turn.state().body.speed;
        turn.message_because(
            MessageKind::BadDriving,
            "physics.derailment.flank",
            &[speed],
            None,
            why,
        );
    }
    Ok(left)
}

/// [`crate::VehicleCommand::PullOff`]: the coupling of a vehicle off the track pulls it over the rail, with
/// `physics.derailment new` only (`pull_off`).
pub fn pull_off(turn: &mut Turn<'_, '_>, side: i32, acceleration: f64, why: &str) -> CommandResult {
    if turn.settings().derailment != DerailmentModel::Physical {
        return Ok(false);
    }
    let left = leave(
        turn,
        &Leaving {
            cause: LeavingCause::PulledOff,
            acceleration,
            side,
            reason: Some(Reason::PulledOff),
            stops_axles: false,
            ..Leaving::default()
        },
    );
    if left {
        turn.message_because(
            MessageKind::BadDriving,
            "physics.derailment.pulled_off",
            &[],
            None,
            why,
        );
    }
    Ok(left)
}

/// [`crate::VehicleCommand::WreckOnRoad`]: a car hit another one harder than its bumpers take (`WreckOnRoad`). It leaves its lane
/// with `physics.derailment new`, and stops in it otherwise.
pub fn wreck_on_road(turn: &mut Turn<'_, '_>, why: &str) -> CommandResult {
    let physical = turn.settings().derailment == DerailmentModel::Physical;
    let before = &turn.state().derailment;
    let (outcome, cause) = if physical {
        (Outcome::OffRails, LeavingCause::Road)
    } else {
        (before.outcome, before.cause)
    };
    let left = leave(
        turn,
        &Leaving {
            outcome,
            cause,
            reason: Some(Reason::RoadCollision),
            stops_axles: false,
            tears_hoses: false,
            forgets_push: true,
            ..Leaving::default()
        },
    );
    if left {
        let speed = turn.state().derailment.speed;
        turn.message_because(
            MessageKind::BadDriving,
            "physics.derailment.road_wreck",
            &[speed],
            None,
            why,
        );
    }
    Ok(left)
}

/// A wreck of a road collision (`RoadWreck`).
pub fn is_road_wreck(state: &VehicleState) -> bool {
    state.body.damage.has(Damage::DERAILED) && state.derailment.reason == Reason::RoadCollision
}

/// The vehicle derails by the model of the original, for a reason without forces or by its dice. Nothing for one which is derailed
/// already (`Derail`).
pub fn derail(turn: &mut Turn<'_, '_>, reason: DerailReason) {
    let state = turn.state_mut();
    if !state.body.damage.insert(Damage::DERAILED) {
        return;
    }
    let told = told_reason(reason);
    note(state, told);
    let speed = state.derailment.speed;
    open_line_breaker(turn);

    let rail = turn.definition().is_rail();
    let body = &mut turn.state_mut().body;
    let before = body.velocity;
    body.acceleration *= 0.65;
    body.velocity *= 0.65;
    let change = body.velocity - before;
    // with the physical collisions the vehicles coupled to it lose the speed with it. the cut in a step stands for the train
    // coming to a stop with the vehicle; the coupled ones keeping their speed would run into it at a third of the speed of the
    // train, and crush their ends for a hit no train had
    if turn.settings().collisions == CollisionModel::Physical && rail {
        change_train_velocity(turn, change);
    }
    let physical = turn.settings().derailment == DerailmentModel::Physical;
    let state = turn.state_mut();
    state.body.shape.radius = 0.0;
    stop_axles(state);
    // off the end of the track the vehicle runs on straight on its wheels, sliding on the ground as the vehicles the criteria
    // derail do, and its brake hoses tear
    if reason == DerailReason::EndOfTrack && physical && rail {
        let derailment = &mut state.derailment;
        derailment.outcome = Outcome::OffRails;
        derailment.cause = LeavingCause::EndOfTrack;
        derailment.acceleration = 0.0;
        derailment.side = 0;
        tear_brake_hoses(state);
    }
    tell(turn, told, speed);
    if let Some((kind, text)) = text_of(reason) {
        turn.message(kind, text, &[speed], None);
    }
}

/// The height of the centre of gravity over the rail with the load the vehicle has \[m\] (`centre_of_gravity`).
pub fn centre_of_gravity(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    let made = &definition.fiz.body;
    let class = if definition.engine() == EngineKind::None {
        VehicleClass::Unpowered
    } else {
        VehicleClass::Powered
    };
    let empty = if made.centre_of_gravity > 0.0 {
        made.centre_of_gravity
    } else {
        default_centre_of_gravity(made.height, class)
    };
    let load = state.body.mass.total - made.empty_mass - made.rotating_mass;
    let most = definition.fiz.load.max;
    let share = if most > 0.0 {
        f64::from(state.load.amount / most)
    } else {
        1.0
    };
    loaded_centre_of_gravity(
        empty,
        made.empty_mass,
        load,
        share,
        f64::from(made.floor),
        made.height,
    )
}

/// How many axles the criteria reckon with: four where the definition gives none.
pub(super) fn axles_of(definition: &VehicleDefinition) -> u32 {
    u32::try_from(definition.fiz.wheels.axles)
        .ok()
        .filter(|axles| *axles > 0)
        .unwrap_or(4)
}

/// The distance of the axles in a bogie, or of the two axles of a vehicle without bogies \[m\].
pub(super) fn axle_base_of(definition: &VehicleDefinition) -> f64 {
    let wheels = &definition.fiz.wheels;
    if wheels.bogie_axle_distance > 0.0 {
        wheels.bogie_axle_distance
    } else {
        wheels.bogie_distance
    }
}

/// The vehicle for the criteria of a derailment, without the forces at its ends (`DerailmentState`).
pub fn derailment_state(definition: &VehicleDefinition, state: &VehicleState) -> derailment::VehicleState {
    derailment::VehicleState {
        mass: state.body.mass.total - definition.fiz.body.rotating_mass,
        axles: axles_of(definition),
        length: definition.length(),
        axle_base: axle_base_of(definition),
        centre_of_gravity: centre_of_gravity(definition, state),
        ..derailment::VehicleState::default()
    }
}

/// The criteria of the derailment on the track of this frame, over the distance since they were last checked \[m\]
/// (`check_derailment`).
pub fn check_derailment(turn: &mut Turn<'_, '_>, shape: &TrackShape, track: &TrackSurface, distance: f64) {
    let settings = turn.settings();
    let rail = turn.definition().is_rail();
    let state = turn.state_mut();
    if state.body.damage.has(Damage::DERAILED) || !rail || settings.debug {
        state.derailment.monitor.reset();
        return;
    }
    // standing still, with nothing held over a distance: the criteria have nothing to go on
    if distance == 0.0 && state.derailment.monitor.is_idle() {
        return;
    }
    let mut vehicle = derailment_state(turn.definition(), turn.state());
    for end in End::BOTH {
        let Some(other) = turn.neighbour(end) else {
            continue;
        };
        // the force of the coupling, or of the buffers touching, along this vehicle: forwards at the front pulls
        let sign = if end == End::Front { -1.0 } else { 1.0 };
        let ends = &mut vehicle.ends[end];
        ends.compression = sign * turn.state().couplers[end].force;
        ends.other_length = other.definition.length();
    }
    let on = TrackState {
        radius: shape.radius,
        cant: shape.superelevation,
        gauge: turn.definition().gauge(),
        uneven_curvature: shape.uneven_curvature,
        uneven_cross: shape.uneven_cross,
        buckle_curvature: shape.buckle_curvature,
        damage: track.damage,
    };
    let state = turn.state_mut();
    let velocity = state.body.velocity;
    let verdict = state.derailment.monitor.update(&vehicle, &on, velocity, distance);
    if verdict.outcome == Outcome::None {
        return;
    }
    let physical = settings.derailment == DerailmentModel::Physical;
    // on a track whose limit the curve alone doesn't take, a defect of the scenery, the curve and the couplings derail nothing
    // under its trusted speed
    let trusted = physical && is_trusted(settings, &verdict, &vehicle, &on, velocity, track.max_speed);
    if physical && !trusted {
        derail_by(turn, &verdict, &on);
        return;
    }
    // the dice of the original decide, and it is told what the criteria would do; or the verdict is held back. once on a track
    if state.derailment.reported_track == Some(track.id) {
        return;
    }
    state.derailment.reported_track = Some(track.id);
    state.derailment.reports = state.derailment.reports.saturating_add(1);
    let text = match (trusted, verdict.outcome) {
        (true, _) => "physics.derailment.held_back",
        (false, Outcome::Overturned) => "physics.derailment.monitor_overturned",
        (false, _) => "physics.derailment.monitor_off_rails",
    };
    let numbers = report(&verdict, &on, velocity);
    turn.message(MessageKind::Information, text, &numbers, None);
}

fn is_trusted(
    settings: &Settings,
    verdict: &Verdict,
    vehicle: &derailment::VehicleState,
    track: &TrackState,
    velocity: f64,
    limit: f64,
) -> bool {
    settings.derailment_trust_limits && {
        let held = limit_answers_for(verdict, vehicle, track, velocity, limit);
        limited_verdict(verdict, held, velocity, limit).outcome == Outcome::None
    }
}

/// The numbers of the text of a verdict: the speed \[km/h\], the radius \[m\], the cant \[mm\], the lateral acceleration \[m/s2\], the
/// unloading of the wheels and the Y/Q.
fn report(verdict: &Verdict, track: &TrackState, velocity: f64) -> [f64; 6] {
    [
        velocity.abs() * 3.6,
        track.radius.abs(),
        1000.0 * derailment::contact_spacing(track.gauge) * math::sin(track.cant.abs()),
        verdict.acceleration,
        verdict.unloading,
        verdict.flange_ratio,
    ]
}

/// The criteria derail it (`derail`).
fn derail_by(turn: &mut Turn<'_, '_>, verdict: &Verdict, track: &TrackState) {
    let velocity = turn.state().body.velocity;
    let overturned = verdict.outcome == Outcome::Overturned;
    // a buckle under it is what derailed it, whichever way it went
    let reason = if track.buckle_curvature != 0.0 {
        Reason::Buckle
    } else if overturned {
        Reason::Overturned
    } else {
        Reason::FlangeClimb
    };
    // out of the curve; a buckle bending the line against the curve more than the curve does throws it into the curve
    let into_curve = track.radius.abs() > 1e-3 && line_curvature(track) < 0.0;
    let left = leave(
        turn,
        &Leaving {
            outcome: verdict.outcome,
            cause: if overturned {
                LeavingCause::Overturned
            } else {
                LeavingCause::OffRails
            },
            acceleration: if into_curve {
                -verdict.acceleration
            } else {
                verdict.acceleration
            },
            reason: Some(reason),
            stops_axles: false,
            forgets_criteria: false,
            ..Leaving::default()
        },
    );
    if !left {
        return;
    }
    let text = if overturned {
        "physics.derailment.overturned"
    } else {
        "physics.derailment.off_rails"
    };
    let numbers = report(verdict, track, velocity);
    turn.message(MessageKind::BadDriving, text, &numbers, None);
    let text = match track.buckle_curvature.partial_cmp(&0.0) {
        Some(Ordering::Greater) => "physics.derailment.buckled_with_curve",
        Some(Ordering::Less) => "physics.derailment.buckled_against_curve",
        _ => return,
    };
    let radius = 1.0 / track.buckle_curvature.abs();
    turn.message(MessageKind::BadDriving, text, &[radius], None);
}

/// Whether the vehicle leaves its track now, for the caller to begin its motion on the ground ([`crate::offtrack::begin`]): it
/// derailed by the physical criteria and isn't on the ground yet (`leaves_track`).
pub fn leaves_track(turn: &Turn<'_, '_>) -> bool {
    let state = turn.state();
    let derailment = &state.derailment;
    if turn.settings().derailment != DerailmentModel::Physical
        || !state.body.damage.has(Damage::DERAILED)
        || derailment.outcome == Outcome::None
        || state.off_track.active
    {
        return false;
    }
    // of the road vehicles only the wrecks of the road collisions leave their lanes
    if !turn.definition().is_rail() {
        return derailment.cause == LeavingCause::Road;
    }
    // one that climbed onto another one (or got its body torn off its bogie) is carried along the line by the underframe it
    // rides on for as long as the ends of the pair crush on: it goes its own way once nothing closes in on a crushed end. a body
    // off the track meets the others as a rigid one, which would stop it within a metre
    let crushing = |end: End| {
        let coupler = &state.couplers[end];
        state.neighbours[end].is_some_and(|neighbour| !neighbour.off_track)
            && coupler.crush > 0.0
            && coupler.closing > CARRIED_CLOSING
    };
    derailment.collision != DerailReason::CollisionOverride || !End::BOTH.into_iter().any(crushing)
}
