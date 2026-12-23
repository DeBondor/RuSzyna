// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/collisions.cpp (check_pushed_off)
//! A vehicle pushed off the track by the force pressing its ends in.

use rsz_core::End;
use rsz_dynamics::collision::{PushedEnd, PushedVehicle, pushed_forces};
use rsz_dynamics::derailment::CLIMBING_LIMIT;

use super::compression_at;
use super::derail::{axle_base_of, axles_of, derail_in_collision};
use crate::event::MessageKind;
use crate::fleet::Turn;
use crate::settings::CollisionModel;
use crate::types::{Damage, DerailReason};

/// The ends pressing on each other lift the wheels over the rail, in a step of a distance \[m\] (`check_pushed_off`).
pub fn check_pushed_off(turn: &mut Turn<'_, '_>, dt: f64, distance: f64) {
    let settings = turn.settings();
    if settings.collisions != CollisionModel::Physical
        || !settings.crash_damage
        || turn.state().body.damage.has(Damage::DERAILED)
        || !turn.definition().is_rail()
        || settings.debug
    {
        turn.state_mut().derailment.pushed_off.reset();
        return;
    }
    let definition = turn.definition();
    let state = turn.state();
    let vehicle = PushedVehicle {
        mass: state.body.mass.total - definition.fiz.body.rotating_mass,
        axles: axles_of(definition),
        length: definition.length(),
        pivots: definition.fiz.wheels.bogie_distance,
        axle_base: axle_base_of(definition),
    };
    let radius = state.body.shape.radius;
    let mut climbs = false;
    let mut rolled = 0.0_f64;
    let mut lifted = false;
    let mut duration = 0.0_f64;
    let (mut worst, mut worst_force) = (0.0, 0.0);
    for end in End::BOTH {
        let Some(other) = turn.neighbour(end) else {
            continue;
        };
        let coupler = &state.couplers[end];
        // the steady push of the springs over the step, or the peak of a hit for as long as it lasted: the flange climbs over the
        // distance the wheels rolled meanwhile, a wheel lifted off the rail goes in a short time, rolling or not
        for (force, time) in [
            (compression_at(coupler, end), dt),
            (coupler.hit_force, coupler.hit_duration),
        ] {
            let pushed = PushedEnd {
                force,
                other_length: other.definition.length(),
                crush: coupler.crush,
            };
            let wheel = pushed_forces(&vehicle, &pushed, radius);
            let ratio = wheel.ratio();
            if ratio < CLIMBING_LIMIT {
                continue;
            }
            climbs = true;
            rolled = rolled.max(distance * (time / dt.max(1e-9)).clamp(0.0, 1.0));
            if wheel.lifted() {
                lifted = true;
                duration = duration.max(time);
            }
            if ratio > worst {
                worst = ratio;
                worst_force = force;
            }
        }
    }
    let state = turn.state_mut();
    if !state
        .derailment
        .pushed_off
        .update(climbs, rolled, lifted, duration)
    {
        return;
    }
    let speed = state.body.speed;
    if derail_in_collision(turn, DerailReason::CollisionPushedOff) {
        let text = if lifted {
            "physics.collision.lifted_off"
        } else {
            "physics.collision.pushed_off"
        };
        turn.message(
            MessageKind::BadDriving,
            text,
            &[worst_force / 1000.0, speed, radius.abs(), worst.min(99.0)],
            None,
        );
    }
}
