// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/collision.cpp, physics/components/collisions.cpp (ComputeCollision)
//! What a collision of two vehicles does to them past their buffers, as plain functions of the vehicles and the hit.
//!
//! * **Crush** ([`hit`]): once the buffers of the pair are pressed all the way, the underframes carry the rest of the
//!   hit, up to the force the weaker end gives at. Only the energy the hit brings past what the buffers of EN 15551 of
//!   both ends take in can crush them ([`ContactEnergy`]): a hit the buffers would take, or the push of a train at a
//!   stand, never does. Past it the end crushes for good: a short peak of force, then a lower plateau as the structure
//!   folds, then it packs down and stiffens (the force-crush curves of the full scale tests of the FRA: Tyrell et al.,
//!   IMECE2002-33247). The hit is an impulse limited to that force over the step, so the force never goes past it and
//!   the depth of the crush is the same with any step; the depth stays with the end.
//! * **Override** ([`override_of`]): an end crushed deep enough no longer holds the other one down: the lighter of the
//!   two vehicles, or the one with its buffers higher, climbs onto the other one and leaves the rails.
//! * **Pushed off the track** ([`pushed_forces`], [`PushedMonitor`]): the force pressing a vehicle's end acts at an
//!   angle to it, the more in a curve and the deeper the end is crushed, which gives a lateral force on its wheels;
//!   acting off the height of the centre of the vehicle it lifts its leading wheels.
//!
//! A hit which crushes nothing is the plain exchange of momentum of [`elastic_hit`].

mod climb;
mod contact;
mod crush;
mod push;

pub use climb::{
    DERAILED_DROP, OVERRIDE_CRUSH, OVERRIDE_HEIGHT, OVERRIDE_MASS_RATIO, OverrideInput, OverrideResult,
    override_of,
};
pub use contact::{ContactEnergy, ContactStep, HIT_WINDOW, INSIDE_MARGIN};
pub use crush::{
    BufferCategory, BufferRating, CrushCurve, EndDefinition, VehicleKind, anticlimber_of, buffer_capacity,
    buffer_curve, buffer_height, crush_of, running_gear_reach,
};
pub use push::{
    CLIMB_DISTANCE, CRUSH_ANGLE, ECCENTRICITY, LIFT_TIME, PushedEnd, PushedMonitor, PushedVehicle,
    PushedWheel, STRAIGHT_ANGLE, pushed_forces, pushed_ratio,
};

use crate::num::{clamp, lerp, max, min, reduced_mass};
use serde::{Deserialize, Serialize};

/// The hit is integrated in slices of this length at most, s.
const SLICE: f64 = 0.0005;
/// And in no more than so many of them.
const SLICES_MAX: f64 = 200.0;

/// A crush of an end deeper than this is a damage worth the log, m.
pub const CRUSH_MARK: f64 = 0.05;
/// The draw gear sits behind the headstock: crushed this deep, the coupling of the end is torn off, m.
pub const DRAW_GEAR_CRUSH: f64 = 0.15;
/// A vehicle that climbed (or whose end crushed back to its running gear) is carried along the line by the underframe
/// it rides on while the pair still closes in faster than this; then it goes its own way off the track, m/s.
pub const CARRIED_CLOSING: f64 = 0.5;

/// The velocities of two vehicles after an exchange of momentum.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ElasticHit {
    /// Of the first vehicle, m/s.
    pub velocity1: f64,
    /// Of the second one, m/s.
    pub velocity2: f64,
    /// The momentum exchanged as the original counts it, for the damage of the coupler, N s.
    pub impulse: f64,
}

/// The exchange of momentum of two vehicles whose springs are at the end of their travel. The loss (`beta` of the
/// vehicle definition, or [`crate::coupler::solid_hit_loss`]) is the share of the energy of the relative motion taken by
/// the hit, all of it at 1 and past it. With `only_closing` vehicles moving apart, the second one faster than the first,
/// are left alone.
pub fn elastic_hit(
    velocity1: f64,
    velocity2: f64,
    mass1: f64,
    mass2: f64,
    loss: f64,
    only_closing: bool,
) -> ElasticHit {
    if velocity1 < velocity2 && only_closing {
        return ElasticHit {
            velocity1,
            velocity2,
            impulse: 0.0,
        };
    }
    let sum = mass1 + mass2;
    let bounced1 = (mass2 * velocity2 * 2.0 + velocity1 * (mass1 - mass2)) / sum;
    let bounced2 = (mass1 * velocity1 * 2.0 + velocity2 * (mass2 - mass1)) / sum;
    // the bounce loses energy in the velocities relative to the centre of mass only, the pair keeps its momentum
    let centre = (mass1 * velocity1 + mass2 * velocity2) / sum;
    let loss = min(loss, 1.0);
    let restitution = (1.0 - loss).sqrt();
    ElasticHit {
        velocity1: lerp(centre, bounced1, restitution),
        velocity2: lerp(centre, bounced2, restitution),
        impulse: mass1 * (bounced2 - bounced1) * (1.0 - loss),
    }
}

/// An end of the pair, as the hit sees it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EndState {
    pub curve: CrushCurve,
    /// The depth it's crushed to already, m.
    pub crush: f64,
}

/// What a hit goes by.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HitInput {
    /// The pair closes in on the stop at, m/s.
    pub velocity: f64,
    /// Of the first vehicle, kg.
    pub mass1: f64,
    /// Of the second one, kg.
    pub mass2: f64,
    /// Coefficient of restitution of the elastic rest of the hit.
    pub restitution: f64,
    /// Of the steel parts of both ends in series, past the springs, N/m.
    pub stiffness: f64,
    /// The force the springs of the pair carry at the stop over the step, N.
    pub springs: f64,
    /// The length of the step, s.
    pub dt: f64,
    /// The closing velocity the pair started the step with, before the forces of the step, m/s; without it the velocity
    /// with what the springs took off it over the step. One of 0 or less counts as not given.
    pub start_velocity: Option<f64>,
    /// The energy the crush may take at most, J ([`ContactEnergy::budget`]); none left, the hit stays elastic, and the
    /// crush stops once it took it, the rest springs back as the buffers would have taken it.
    pub budget: f64,
}

impl Default for HitInput {
    fn default() -> Self {
        Self {
            velocity: 0.0,
            mass1: 0.0,
            mass2: 0.0,
            restitution: 0.2,
            stiffness: 1.0e8,
            springs: 0.0,
            dt: 0.01,
            start_velocity: None,
            budget: f64::INFINITY,
        }
    }
}

/// A hit which crushed an end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    /// The hit adds to the forces of the step, pushing the vehicles apart, N s.
    pub impulse: f64,
    /// The closing velocity after the step, m/s, negative as they part.
    pub velocity: f64,
    /// The peak force between the ends, with the springs, N.
    pub force: f64,
    /// How long that force acted over the step, s.
    pub duration: f64,
    /// Added to the end of the first vehicle, m.
    pub crush1: f64,
    /// Added to the one of the second, m.
    pub crush2: f64,
    /// The crush took, J.
    pub work: f64,
    /// The crush stopped at the budget.
    pub spent: bool,
}

/// The hit of the step: the steel takes the hit elastically up to the force the weaker end gives at, past that the end
/// crushes at that force until the pair closes in no faster than the steel takes back. The motion over the step is
/// integrated in short slices, with the springs slowing the pair as well, so the crush doesn't depend on the step.
///
/// `None` when nothing is crushed: the hit is that of [`elastic_hit`].
pub fn hit(first: &EndState, second: &EndState, input: &HitInput) -> Option<Hit> {
    if input.velocity <= 0.0 || input.mass1 <= 0.0 || input.mass2 <= 0.0 || input.dt <= 0.0 {
        return None;
    }
    let mass = reduced_mass(input.mass1, input.mass2);
    let restitution = clamp(input.restitution, 0.0, 0.95);
    // the elastic hit on the steel at the closing velocity adds root * velocity to the force of the springs
    let root = (max(input.stiffness, 1.0) * mass).sqrt();
    let springs = max(input.springs, 0.0);
    // the closing velocity the step started with: the springs slow the pair over the step as well, the hit adds what
    // they don't carry of the force the end gives at
    let mut velocity = match input.start_velocity {
        Some(start) if start > 0.0 => max(start, input.velocity),
        _ => input.velocity + springs * input.dt / mass,
    };
    // where the forces of the step alone would take the pair
    let unhit = velocity - springs * input.dt / mass;

    let mut crush1 = first.crush;
    let mut crush2 = second.crush;
    let elastic_limit = |force: f64| max(0.0, force - springs) / root;
    let force = min(first.curve.force(crush1), second.curve.force(crush2));
    let has_budget = input.budget > 0.0;
    if !force.is_finite() || velocity <= elastic_limit(force) || !has_budget {
        // the steel takes it all
        return None;
    }

    let mut result = Hit::default();
    let slices = clamp((input.dt / SLICE).ceil(), 1.0, SLICES_MAX);
    let length = input.dt / slices;
    let mut time = 0.0;
    let mut rebound = false;
    let mut crush_time = 0.0;
    let mut work = 0.0;
    // the force the crush went at last
    let mut cap = 0.0;
    while input.dt - time > 1e-12 {
        let force1 = first.curve.force(crush1);
        let force2 = second.curve.force(crush2);
        let force = min(force1, force2);
        if !force.is_finite() || velocity <= elastic_limit(force) {
            // both ends crushed all the way, or the pair slowed down to what the steel takes back
            rebound = true;
            break;
        }
        let limit = elastic_limit(force);
        let mut step = min(length, input.dt - time);
        let mut change = force * step / mass;
        if velocity - change < limit {
            step = (velocity - limit) * mass / force;
            change = velocity - limit;
        }
        let mut crush = (velocity - 0.5 * change) * step;
        let mut spent = false;
        if work + force * crush > input.budget {
            // the energy of the hit past the buffers runs out in the slice: the crush goes as far as it takes, the
            // buffers of EN 15551 would take in the rest
            let share = clamp((input.budget - work) / max(force * crush, 1e-12), 0.0, 1.0);
            step *= share;
            change *= share;
            crush *= share;
            spent = true;
        }
        work += force * crush;
        cap = force;
        // the weaker end gives, both alike when they're alike
        if (force1 - force2).abs() <= 1e-9 * force {
            crush1 += 0.5 * crush;
            crush2 += 0.5 * crush;
        } else if force1 < force2 {
            crush1 += crush;
        } else {
            crush2 += crush;
        }
        velocity -= change;
        time += step;
        crush_time += step;
        result.force = max(result.force, force);
        if spent {
            result.spent = true;
            rebound = true;
            break;
        }
    }

    let mut after = velocity;
    let mut duration = crush_time;
    if rebound {
        // the steel springs back with the restitution, the springs push the pair apart over the rest of the step under
        // the force the weaker end gives at, as the slices stopped there. a crush stopped at the budget: the buffers of
        // EN 15551 would have taken in the rest, its force no more than what crushes the end
        let elastic = springs + velocity * root;
        result.force = max(
            result.force,
            if result.spent { min(elastic, cap) } else { elastic },
        );
        if velocity > 0.0 {
            duration += (1.0 + restitution) * velocity * mass / max(velocity * root, 1.0);
        }
        after = -restitution * velocity - springs * (input.dt - time) / mass;
    }
    result.velocity = after;
    result.impulse = mass * (unhit - after);
    result.duration = min(duration, input.dt);
    result.crush1 = crush1 - first.crush;
    result.crush2 = crush2 - second.crush;
    result.work = work;
    Some(result)
}

#[cfg(test)]
mod tests;
