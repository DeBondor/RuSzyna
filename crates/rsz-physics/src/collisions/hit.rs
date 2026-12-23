// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/collisions.cpp (CollisionDetect, legacyHitDamage)
//! The hit of two vehicles by the exchange of their momentum, and the damage the original has it do.

use rsz_core::End;
use rsz_dynamics::collision::elastic_hit;
use rsz_dynamics::coupler::solid_hit_loss;
use rsz_dynamics::derailment::Outcome;

use super::crush_hit::crush_hit;
use super::derail::{derail, wreck_on_road};
use crate::couplers::damage::damage_coupler;
use crate::couplers::force::{light_pair, stop_hit};
use crate::couplers::{collision_speed, fitted, gap_change, physical_at};
use crate::event::MessageKind;
use crate::fleet::Turn;
use crate::settings::CollisionModel;
use crate::state::VehicleState;
use crate::types::{CouplingSet as _, Damage, DerailReason, SAFE_COLLISION_SPEED, chance, facing_sign};

/// The hit of an end whose springs went solid ([`crate::couplers::state::CouplerState::collides`]): it changes the speeds and the
/// accelerations of both vehicles, and may crush, break and derail (`CollisionDetect`).
pub fn collision_detect(turn: &mut Turn<'_, '_>, end: End, dt: f64) {
    let settings = turn.settings();
    let Some(other) = turn.neighbour(end) else {
        return;
    };
    let (other_id, other_end) = (other.id, other.end);
    let other_rail = other.definition.is_rail();
    let own_rail = turn.definition().is_rail();
    let physical = physical_at(turn, end);
    // with the physical collisions the ends of rail vehicles crush past the buffers; a hit the steel takes stays the one of the
    // original, and so do the collisions of the road vehicles
    let rails = own_rail && other_rail;
    let crushing = settings.collisions == CollisionModel::Physical && rails;
    // two road vehicles on a lane, one running into the other: a bump keeps the exchange of the momentum, a hit past the safe
    // speed makes wrecks of both
    let roads = settings.collisions == CollisionModel::Physical
        && settings.road_collisions
        && !own_rail
        && !other_rail;
    if crushing && (turn.state().couplers[end].hit_handled || crush_hit(turn, end, dt)) {
        return;
    }
    // the collision of the original follows, it is only told what the crush would be
    if settings.collisions == CollisionModel::Monitor && rails {
        crush_hit(turn, end, dt);
    }
    if physical && !stop_hit(turn, end) {
        return;
    }
    let light = light_pair(turn, end).is_some();
    let Some(other) = turn.neighbour(end) else {
        return;
    };
    let own = turn.state();
    if light {
        // The original hits a coupled pair in every step it is past the travel, also one on its way back, which throws it out
        // again. A heavy pair hardly notices it.
        let opening = gap_change(own, end, own.body.velocity, other.state.body.velocity);
        if opening * own.couplers[end].deflection <= 0.0 {
            return;
        }
    }
    // the share of the energy of the relative motion the hit takes: in the physical model the springs gone solid give for good,
    // rather than spring back as the model of the original has it
    let loss = if physical {
        solid_hit_loss(&own.couplers[end].parameters, &other.coupler().parameters)
    } else {
        (fitted(turn.definition(), end).beta + fitted(other.definition, other_end).beta) / 2.0
    };
    // the velocities along the axis of this vehicle
    let facing = facing_sign(end, other_end);
    let own_velocity = own.body.velocity;
    let other_velocity = other.state.body.velocity * facing;
    let (own_mass, other_mass) = (own.body.mass.total, other.state.body.mass.total);
    let coupled = !own.couplers[end].couplings.is_none();
    let (after, other_after, impulse) = match end {
        End::Front => {
            let hit = elastic_hit(own_velocity, other_velocity, own_mass, other_mass, loss, !coupled);
            (hit.velocity1, hit.velocity2, hit.impulse)
        }
        End::Rear => {
            let hit = elastic_hit(other_velocity, own_velocity, other_mass, own_mass, loss, !coupled);
            (hit.velocity2, hit.velocity1, hit.impulse)
        }
    };

    // the physical collisions crush the ends and derail the vehicles by the crush
    if settings.crash_damage && !crushing {
        hit_damage(turn, end, impulse / dt, physical, roads);
    }

    // the physical model changes the velocities alone: the integration of the next step would carry a quarter of an acceleration
    // spike over into the velocity once more, and the vehicles would bounce off the stop faster than they hit it
    // (and the hits of a hand trolley on the end of a train would throw it farther each time)
    let spike = if physical || light { 0.0 } else { 1.0 };
    let coupled = !turn.state().couplers[end].couplings.is_none();
    let give = |state: &mut VehicleState, velocity: f64| {
        if is_wall(state, crushing, coupled) {
            return;
        }
        let body = &mut state.body;
        body.acceleration += (velocity - body.velocity) / dt * spike;
        body.velocity = velocity;
    };
    give(turn.state_mut(), after);
    // back along the axis of the other vehicle
    turn.on(other_id, |other| give(other.state_mut(), other_after * facing));
}

/// Derailed the way of the original a vehicle is a wall, off the rails by the new criteria it slides on and takes the hit. With
/// the crush, the vehicles coupled to the wall push it on.
fn is_wall(state: &VehicleState, crushing: bool, coupled: bool) -> bool {
    state.body.damage.has(Damage::DERAILED)
        && (!crushing || (state.derailment.outcome == Outcome::None && !coupled))
}

/// The damage of a hit of a force \[N\] by the rule of the original: the coupler smashed by chance, the vehicles derailed by the
/// difference of their velocities weighed by their masses, or the road vehicles made wrecks (`legacyHitDamage`).
fn hit_damage(turn: &mut Turn<'_, '_>, end: End, force: f64, physical: bool, roads: bool) {
    let coupler = &turn.state().couplers[end];
    let made = fitted(turn.definition(), end);
    let (travel, strength) = (made.buffer_travel, made.buffer_force);
    // the physical model breaks the coupling and crushes the buffers by the force of the hit
    if !physical
        && -coupler.deflection >= travel
        && turn.chance(force.abs(), 5.0 * (strength + 1.0), chance::COUPLER_DAMAGE)
    {
        damage_coupler(turn, end);
    }
    let Some(other) = turn.neighbour(end) else {
        return;
    };
    let id = other.id;
    let own = turn.state();
    let derailed = |state: &VehicleState| state.body.damage.has(Damage::DERAILED);
    // vehicles of one train don't derail each other this way
    let outside = own.couplers[end].couplings.is_none() || derailed(other.state);
    let difference = if outside {
        collision_speed(own, end, other.state, other.end)
    } else {
        0.0
    };
    if difference <= SAFE_COLLISION_SPEED {
        return;
    }
    let (own_mass, other_mass) = (own.body.mass.total, other.state.body.mass.total);
    if !derailed(own) || !derailed(other.state) {
        turn.message(
            MessageKind::BadDriving,
            "physics.collision.collided",
            &[difference],
            Some(id),
        );
    }
    if roads {
        // whether they were wrecks already doesn't matter
        let _ = wreck_on_road(turn, "");
        turn.on(id, |other| wreck_on_road(other, ""));
        return;
    }
    // a crude estimate: a derailment by a difference of more than 15 km/h, adjusted by the ratio of the masses
    if difference > SAFE_COLLISION_SPEED * (own_mass / other_mass) {
        derail(turn, DerailReason::Collision);
    }
    if difference > SAFE_COLLISION_SPEED * (other_mass / own_mass) {
        turn.on(id, |other| derail(other, DerailReason::Collision));
    }
}
