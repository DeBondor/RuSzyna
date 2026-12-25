// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/vehicletable.cpp (update_off_track_contacts, contact_body_of)
//! Derailed vehicles which run into the others.

use std::f64::consts::FRAC_PI_2;

use rsz_core::glam::DVec3;
use rsz_core::{VehicleId, math};
use rsz_dynamics::derailment::{CLIMBING_LIMIT, WINDOW};
use rsz_physics::offtrack::contact::{
    CONTACT_CORRECTION, CONTACT_RESTITUTION, CONTACT_SLOP, Contact, ContactBody, Footprint, collide,
    contact_impulse,
};
use rsz_physics::offtrack::departure::pull_ratio;
use rsz_physics::settings::DerailmentModel;
use rsz_physics::types::Damage;
use rsz_physics::{VehicleCommand, VehicleState};
use rsz_track::Network;

use super::surroundings::Terrain;
use super::{VehicleWorld, WorldVehicle};
use crate::num::left_of;

/// Pushed across so many times harder than a flange climbs at, the wheels jump the rail at once.
const JUMP: f64 = 3.0;

/// How deep the vehicles off the track are in each other and in the others.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Overlap {
    /// Of the two deepest in each other \[m\].
    pub depth: f64,
    /// Those two.
    pub pair: Option<(VehicleId, VehicleId)>,
    /// All which are off the track have come to rest.
    pub resting: bool,
}

impl WorldVehicle {
    /// It as a body in a contact (`contact_body_of`): on the rails it goes along them only.
    fn contact_body(&self, state: &VehicleState) -> ContactBody {
        let motion = &state.off_track;
        let mass = state.body.mass.total;
        if motion.active {
            return ContactBody {
                mass,
                base: motion.position,
                velocity: motion.velocity(),
                yaw_rate: motion.yaw_rate,
                gyration: motion.yaw_gyration,
                guide: None,
            };
        }
        let guide = self.state.frame.level_front();
        ContactBody {
            mass,
            base: self.state.frame.position,
            velocity: guide * state.body.velocity,
            yaw_rate: 0.0,
            gyration: 1.0,
            guide: Some(guide),
        }
    }
}

impl VehicleWorld {
    fn is_off_the_track(&self, id: VehicleId) -> bool {
        self.fleet
            .vehicle(id)
            .is_some_and(|body| body.state.off_track.active)
    }

    /// The two bodies which are deepest in each other \[m\], of those off the track and the others, and whether all off it rest. For the
    /// log of a test: a contact leaves only a little of it. None: nobody is off the track.
    pub fn deepest_overlap(&self) -> Option<Overlap> {
        let off_track: Vec<_> = (self.ids().into_iter())
            .filter(|id| self.is_off_the_track(*id))
            .collect();
        if off_track.is_empty() {
            return None;
        }
        let mut result = Overlap {
            resting: true,
            ..Overlap::default()
        };
        let print = |id: VehicleId| {
            let (vehicle, body) = (self.vehicle(id)?, self.fleet.vehicle(id)?);
            let on_road = !body.state.off_track.active && self.is_road_target(id);
            Some(if on_road {
                vehicle.contact_print(rsz_core::ByEnd::default())
            } else {
                vehicle.body_print(&body.state)
            })
        };
        for id in &off_track {
            let (Some(body), Some(own)) = (self.fleet.vehicle(*id), print(*id)) else {
                continue;
            };
            result.resting &= body.state.off_track.is_at_rest();
            for other in self.vehicles().filter(|other| other.state.enabled) {
                let is_known = other.id < *id && self.is_off_the_track(other.id);
                if other.id == *id || is_known {
                    continue;
                }
                let hit = print(other.id).and_then(|theirs| collide(&own, &theirs));
                if let Some(hit) = hit.filter(|hit| hit.depth > result.depth) {
                    result.depth = hit.depth;
                    result.pair = Some((*id, other.id));
                }
            }
        }
        Some(result)
    }

    /// The bodies of the vehicles off the track against all the others in a frame \[s\] (`update_off_track_contacts`).
    pub(super) fn update_off_track_contacts(&mut self, network: &Network, terrain: &dyn Terrain, time: f64) {
        if self.fleet.settings().derailment != DerailmentModel::Physical || time <= 0.0 {
            return;
        }
        let enabled = |id: &VehicleId| self.vehicle(*id).is_some_and(|vehicle| vehicle.state.enabled);
        let all: Vec<_> = self.ids().into_iter().filter(enabled).collect();
        let off_track: Vec<_> = all
            .iter()
            .copied()
            .filter(|id| self.is_off_the_track(*id))
            .collect();
        for id in off_track {
            let (Some(vehicle), Some(body)) = (self.vehicle(id), self.fleet.vehicle(id)) else {
                continue;
            };
            // of the vehicle as it is at the start: the contacts before move it a little
            let print = vehicle.body_print(&body.state);
            let reach = math::hypot(print.half_length, print.half_width);
            for other in all.iter().copied().filter(|other| *other != id) {
                // each pair of two off the track once
                if other < id && self.is_off_the_track(other) {
                    continue;
                }
                self.meet_off_track((id, &print), other, reach, (network, terrain), time);
            }
        }
    }

    fn meet_off_track(
        &mut self,
        (id, print): (VehicleId, &Footprint),
        other: VehicleId,
        reach: f64,
        (network, terrain): (&Network, &dyn Terrain),
        time: f64,
    ) {
        let (Some(vehicle), Some(theirs)) = (self.vehicle(id), self.vehicle(other)) else {
            return;
        };
        // the bounding circles first
        let apart = theirs.state.frame.position - vehicle.state.frame.position;
        let made = &theirs.stock.definition.fiz.body;
        let other_reach = 0.5 * made.length + made.width.max(made.height);
        if DVec3::new(apart.x, 0.0, apart.z).length() > reach + other_reach + 1.0 {
            return;
        }
        let (Some(body), Some(other_body)) = (self.fleet.vehicle(id), self.fleet.vehicle(other)) else {
            return;
        };
        let other_off = other_body.state.off_track.active;
        let on_road = !other_off && self.is_road_target(other);
        let other_print = if on_road {
            theirs.contact_print(rsz_core::ByEnd::default())
        } else {
            theirs.body_print(&other_body.state)
        };
        let Some(hit) = collide(print, &other_print) else {
            return;
        };
        if on_road {
            // a road vehicle on its lane: by the rules of the road collisions
            self.hit_road_vehicle((id, print), other, &hit, network, terrain);
            return;
        }
        let (body, other_body) = (
            vehicle.contact_body(&body.state),
            theirs.contact_body(&other_body.state),
        );
        let impulse = contact_impulse(&hit, &body, &other_body, CONTACT_RESTITUTION);
        // the one off the track: kicked, and moved out of the other one, half of the way when both are off it
        let share = if other_off { 0.5 } else { 1.0 };
        let correction = share * (CONTACT_CORRECTION * (hit.depth - CONTACT_SLOP).max(0.0));
        self.throw(id, &body, -impulse, &hit, -hit.normal * correction);
        if other_off {
            self.throw(other, &other_body, impulse, &hit, hit.normal * correction);
        } else {
            // a wreck of another machine is pushed on there, and lies in the way here till that is told
            let is_theirs = self.vehicle(id).is_some_and(WorldVehicle::is_replica);
            let is_own = self.vehicle(other).is_some_and(|other| !other.is_replica());
            if is_theirs && is_own && !self.is_hit_anew(id) {
                return;
            }
            let sliding = (body.velocity_at(hit.point) - other_body.velocity).length() * time;
            self.strike(other, &other_body, impulse, sliding, time);
        }
    }

    /// A vehicle off the track takes an impulse, and is moved out of the other body.
    fn throw(&mut self, id: VehicleId, body: &ContactBody, impulse: DVec3, hit: &Contact, out: DVec3) {
        if impulse.length() > 0.0 {
            let (velocity, yaw_rate) = body.impulse_change(impulse, hit.point);
            self.kick(id, velocity, yaw_rate);
        }
        if out != DVec3::ZERO {
            self.nudge(id, out);
        }
    }

    /// One on the rails takes an impulse: along them into its speed, across them on its wheels, as a coupling pulls them off. The
    /// bodies slid along each other by so much \[m\] in the frame \[s\].
    fn strike(&mut self, id: VehicleId, body: &ContactBody, impulse: DVec3, sliding: f64, time: f64) {
        let Some(guide) = body.guide else { return };
        self.push(id, impulse.dot(guide) / body.mass.max(1.0));
        let Some(struck) = self.fleet.vehicle(id) else {
            return;
        };
        if struck.state.body.damage.has(Damage::DERAILED) {
            return;
        }
        let made = &struck.definition().fiz;
        let mass = struck.state.body.mass.total - made.body.rotating_mass;
        let across = impulse.dot(left_of(guide)) / time;
        let ratio = pull_ratio(across.abs(), FRAC_PI_2, mass, made.wheels.axles);
        // held over the window of the climbing as the bodies slide along each other, or a hit three times as hard at once: the
        // wheels jump the rail
        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        let climbed = vehicle
            .state
            .struck
            .update(ratio >= CLIMBING_LIMIT, sliding, WINDOW);
        if climbed || ratio >= JUMP * CLIMBING_LIMIT {
            vehicle.state.struck.reset();
            self.harm(
                id,
                VehicleCommand::PullOff {
                    side: if across >= 0.0 { 1 } else { -1 },
                    acceleration: if mass > 0.0 { across.abs() / mass } else { 0.0 },
                    why: "a vehicle off the track ran into it".to_owned(),
                },
            );
        }
    }
}
