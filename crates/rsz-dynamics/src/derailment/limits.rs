// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/derailment.cpp
//! The speed limits of the tracks, trusted or too high for their curves.
//!
//! Some tracks of the sceneries allow more speed than a vehicle survives in their curves: the curve and the cant alone
//! derail the vehicle at the [`trusted_speed`]. On such a track a vehicle runs as the scenery tells its driver to: the limit
//! is the defect, not the driving, so under the trusted speed the vehicle stays on the rails and the log tells of the track,
//! whatever the curve, the cant and the forces of its couplings bring about. Over the trusted speed the driver went too
//! fast, and the verdict goes. A verdict a buckle, the damage flags or the unevenness of the track bring about goes at any
//! speed, and so does every verdict on a track whose limit the curve takes.

use super::monitor::{Outcome, Verdict, report, track_or_none};
use super::{
    CLIMBING_LIMIT, Suspension, TrackState, VehicleState, body_acceleration, contact_spacing, curved,
    flange_forces, unloading_ratio,
};
use crate::num::min;
use rsz_core::math;
use rsz_core::{ByEnd, GRAVITY};

/// The speed limit of a track is trusted up to limit * factor + margin: the overspeed a driver keeps to.
pub const TRUSTED_LIMIT_FACTOR: f64 = 1.1;
/// And a margin for the slow limits, km/h.
pub const TRUSTED_LIMIT_MARGIN: f64 = 5.0;

/// No vehicle is looked at past this speed above the one the cant balances: a definition may ask for any, m/s.
const FASTEST_LOOKED_AT: f64 = 10_000.0;

/// The lowest speed \[m/s\] from the one the cant of the track balances at which the criterion holds; `None` when it doesn't
/// up to the fastest \[m/s\].
pub(super) fn lowest_speed(track: &TrackState, fastest: f64, holds: impl Fn(f64) -> bool) -> Option<f64> {
    // from the speed the cant balances, where the vehicle starts to lean on the outer rail
    let balancing = if curved(track.radius) {
        (GRAVITY * track.radius.abs() * math::sin(track.cant.abs())).sqrt()
    } else {
        0.0
    };
    if holds(balancing) {
        return Some(balancing);
    }
    // in steps of 1 m/s up to the first speed it holds at, which needn't hold above it, then halving the step
    let steps = min((fastest - balancing).ceil(), FASTEST_LOOKED_AT) as u32;
    for step in 0..steps {
        let mut low = balancing + f64::from(step);
        let mut high = min(low + 1.0, fastest);
        if !holds(high) {
            continue;
        }
        for _ in 0..30 {
            let middle = 0.5 * (low + high);
            if holds(middle) {
                high = middle;
            } else {
                low = middle;
            }
        }
        return Some(high);
    }
    None
}

/// The speed \[km/h\] up to which the speed limit \[km/h\] of a track is trusted; `None` for a track without a limit (a
/// negative one): there the drivers go by the signals and the timetable, and the criteria decide.
pub fn trusted_speed(limit: f64) -> Option<f64> {
    if limit < 0.0 {
        return None;
    }
    Some(limit * TRUSTED_LIMIT_FACTOR + TRUSTED_LIMIT_MARGIN)
}

/// The curve and the cant of the track, without a buckle, damage flags and unevenness.
fn plain_track(track: &TrackState) -> TrackState {
    TrackState {
        radius: track.radius,
        cant: track.cant,
        gauge: track.gauge,
        ..TrackState::default()
    }
}

/// The vehicle without the forces of its couplings.
fn alone(vehicle: &VehicleState) -> VehicleState {
    VehicleState {
        ends: ByEnd::default(),
        ..*vehicle
    }
}

/// Whether the criterion of the outcome holds for the vehicle on the track at the speed \[m/s\].
fn criterion_holds(outcome: Outcome, vehicle: &VehicleState, track: &TrackState, velocity: f64) -> bool {
    match outcome {
        Outcome::Overturned => {
            unloading_ratio(
                body_acceleration(vehicle, track, velocity),
                vehicle.centre_of_gravity,
                contact_spacing(track.gauge),
                &Suspension::default(),
            ) >= 1.0
        }
        Outcome::OffRails => flange_forces(vehicle, track, velocity).ratio() >= CLIMBING_LIMIT,
        Outcome::None => false,
    }
}

/// Whether the vehicle overturns or its flange climbs on the track at the speed \[m/s\].
fn derails_on(vehicle: &VehicleState, track: &TrackState, velocity: f64) -> bool {
    criterion_holds(Outcome::Overturned, vehicle, track, velocity)
        || criterion_holds(Outcome::OffRails, vehicle, track, velocity)
}

/// Whether the speed limit \[km/h\] of the track is too high for its curve, a defect of the scenery: the curve and the cant
/// alone, for the vehicle without the forces of its couplings on the track without a buckle, damage flags and unevenness,
/// overturn it or let its flange climb at the trusted speed of the limit, or at the speed \[m/s\] it runs at. Never for a
/// track without a limit.
pub fn limit_too_high(vehicle: &VehicleState, track: &TrackState, velocity: f64, limit: f64) -> bool {
    let Some(trusted) = trusted_speed(limit) else {
        return false;
    };
    let vehicle = alone(vehicle);
    let track = plain_track(track);
    derails_on(&vehicle, &track, trusted / 3.6) || derails_on(&vehicle, &track, velocity)
}

/// The lowest speed \[m/s\] from the one the cant balances at which the vehicle, without the forces of its couplings,
/// overturns or its flange climbs the rail on the curve and the cant of the track (without a buckle, damage flags and
/// unevenness); `None` when it doesn't at the fastest \[m/s\].
///
/// A curve without a limit leaves the speed to the driver, and the timetable may ask for more than the curve takes; an AI
/// driver keeps there to the limit the scenery should have given ([`curve_limit`]). A player is left to the criteria, as on
/// any track.
pub fn curve_speed(vehicle: &VehicleState, track: &TrackState, fastest: f64) -> Option<f64> {
    let vehicle = alone(vehicle);
    let track = plain_track(track);
    let derails = |velocity| derails_on(&vehicle, &track, velocity);
    // most curves take the vehicle as fast as it goes, and one look tells
    if !derails(fastest) {
        return None;
    }
    lowest_speed(&track, fastest, derails)
}

/// The speed limit \[km/h\] whose trusted speed is the speed \[km/h\] a curve takes ([`curve_speed`]), in whole km/h; `None`
/// when it would be 0 or less (no train gets round such a curve, and the criteria decide as before).
pub fn curve_limit(curve_speed: f64) -> Option<f64> {
    let limit = ((curve_speed - TRUSTED_LIMIT_MARGIN) / TRUSTED_LIMIT_FACTOR).floor();
    if limit <= 0.0 { None } else { Some(limit) }
}

/// Whether the criterion of the verdict holds as well on the track without a buckle, damage flags and unevenness: the curve,
/// the cant and the forces of the couplings give it. The condition at the step of the verdict; the window it held over is the
/// verdict's.
pub fn without_track_faults(
    verdict: &Verdict,
    vehicle: &VehicleState,
    track: &TrackState,
    velocity: f64,
) -> bool {
    criterion_holds(verdict.outcome, vehicle, &plain_track(track), velocity)
}

/// Both of the above: the verdict is one the speed limit of the track answers for, held back under its trusted speed.
pub fn limit_answers_for(
    verdict: &Verdict,
    vehicle: &VehicleState,
    track: &TrackState,
    velocity: f64,
    limit: f64,
) -> bool {
    verdict.outcome != Outcome::None
        && without_track_faults(verdict, vehicle, track, velocity)
        && limit_too_high(vehicle, track, velocity, limit)
}

/// The verdict that goes with the speed limits trusted, at the speed \[m/s\] on a track with the limit \[km/h\]: the given one,
/// or one with no outcome (and the values of the given one) when the limit answers for it (`held`, [`limit_answers_for`])
/// and the speed is under the trusted one.
pub fn limited_verdict(verdict: &Verdict, held: bool, velocity: f64, limit: f64) -> Verdict {
    match trusted_speed(limit) {
        Some(trusted) if held && verdict.outcome != Outcome::None => {
            if velocity.abs() * 3.6 > trusted {
                *verdict
            } else {
                Verdict {
                    outcome: Outcome::None,
                    ..*verdict
                }
            }
        }
        _ => *verdict,
    }
}

/// What the log tells of a verdict held back, after the name of the vehicle: "held on the rails on track t1 under its
/// trusted speed of 159 km/h (speed limit 140 km/h, too high for the curve: a defect of the scenery): " and the report.
pub fn held_back_report(
    verdict: &Verdict,
    vehicle: &VehicleState,
    track: &TrackState,
    velocity: f64,
    limit: f64,
    track_name: &str,
) -> String {
    format!(
        "held on the rails on track {} under its trusted speed of {:.0} km/h (speed limit {:.0} km/h, too high for the \
         curve: a defect of the scenery): {}",
        track_or_none(track_name),
        trusted_speed(limit).unwrap_or(0.0),
        limit,
        report(verdict, vehicle, track, velocity, track_name)
    )
}
