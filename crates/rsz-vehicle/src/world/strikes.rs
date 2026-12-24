// SPDX-License-Identifier: MPL-2.0
//! Trains which run into one another machine moves.
//!
//! Each machine sees the other train a moment late and has the forces of its own only, so two machines would reckon two hits. So the
//! hit isn't left to the springs of the buffers: it is told as a [`Strike`] in the report, with all a session needs to decide it once
//! for both, and whatever is decided is done to a train by [`VehicleWorld::take_strike`]. A gentle touch, as in shunting, stays with the
//! springs: the train of the other machine is a wall to them.

use rsz_core::{End, VehicleId};
use rsz_physics::Neighbour;
use rsz_physics::collisions::{Blow, struck};
use rsz_physics::couplers::fitted;
use rsz_vehicle_def::fiz::Couplings;
use serde::{Deserialize, Serialize};

use super::{VehicleWorld, WorldVehicle};

/// Slower than this the ends only touch \[m/s\].
const SOFT: f64 = 0.5;
/// So long after a hit the same two ends don't hit each other again \[s\]: what one sees of the other isn't of after it yet.
const SAME: f64 = 1.5;
/// Ends less deep in each other than this are left to their springs again \[m\].
const TOUCHING: f32 = -0.05;

/// The end of a train here runs into the end of a train another machine moves.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Strike {
    /// The vehicle of this machine.
    pub vehicle: VehicleId,
    /// Its end.
    pub end: End,
    /// The vehicle of the other one.
    pub other: VehicleId,
    /// And its end.
    pub other_end: End,
    /// How fast they close in \[m/s\].
    pub closing: f64,
    /// Of the whole train of this machine \[kg\].
    pub mass: f64,
    /// Of the other one.
    pub other_mass: f64,
    /// What pushes each of them away from its end, by the masses, the speeds and the buffers \[N s\]. Nothing of it is done yet.
    pub impulse: f64,
}

/// Two ends which hit each other lately. Their springs don't act meanwhile, or the train would feel the hit twice.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Met {
    vehicle: VehicleId,
    end: End,
    other: VehicleId,
    /// Till then they don't hit again \[s\].
    until: f64,
    /// The damage is done.
    damaged: bool,
    /// They are in each other.
    inside: bool,
}

impl Met {
    fn is_of(&self, own: (VehicleId, End), other: VehicleId) -> bool {
        (self.vehicle, self.end, self.other) == (own.0, own.1, other)
    }
}

impl VehicleWorld {
    /// The whole train of a vehicle, each with whether it is turned as that is, and its mass \[kg\].
    fn weighed_train(&self, id: VehicleId) -> (Vec<(VehicleId, bool)>, f64) {
        let train = self.train(id, End::Front, Couplings::COUPLER);
        let masses = train.iter().filter_map(|(id, _)| self.fleet.vehicle(*id));
        let mass = masses.map(|body| body.state.body.mass.total).sum();
        (train, mass)
    }

    /// How two trains hit each other which close in so fast \[m/s\], seen from the first end. None: a vehicle isn't there, or they don't
    /// close in. The machine which decides a hit asks for it whoever moves the trains.
    pub fn strike_between(
        &self,
        (vehicle, end): (VehicleId, End),
        (other, other_end): (VehicleId, End),
        closing: f64,
    ) -> Option<Strike> {
        let (own, there) = (self.fleet.vehicle(vehicle)?, self.fleet.vehicle(other)?);
        if !(closing > 0.0 && closing.is_finite()) || vehicle == other {
            return None;
        }
        let (mass, other_mass) = (self.weighed_train(vehicle).1, self.weighed_train(other).1);
        if !(mass > 0.0 && other_mass > 0.0) {
            return None;
        }
        // the share of the energy the buffers take, as between two vehicles of one machine
        let loss: f64 =
            0.5 * (fitted(own.definition(), end).beta + fitted(there.definition(), other_end).beta);
        let bounce = (1.0 - loss.clamp(0.0, 1.0)).sqrt();
        Some(Strike {
            vehicle,
            end,
            other,
            other_end,
            closing,
            mass,
            other_mass,
            impulse: mass * other_mass / (mass + other_mass) * closing * (1.0 + bounce),
        })
    }

    /// Pushes a train away from an end of one of its vehicles by an impulse \[N s\], below 0 towards it, as a whole: its couplers aren't
    /// asked to pass on in a step what takes a train a second. The first time for a hit the end is damaged as well. Whoever decided the
    /// hit tells its impulse, less what was done here for it already. False: the vehicle isn't here, or another machine moves it.
    pub fn take_strike(&mut self, strike: &Strike, impulse: f64) -> bool {
        let Strike {
            vehicle,
            end,
            other,
            other_end,
            closing,
            ..
        } = *strike;
        if self.vehicle(vehicle).is_none_or(|own| own.is_replica()) || !impulse.is_finite() {
            return false;
        }
        let (train, mass) = self.weighed_train(vehicle);
        if mass <= 0.0 {
            return false;
        }
        // away from the front is backwards
        let change = -end.sign() * impulse / mass;
        for (id, same_way) in train {
            self.fleet.with_turn(id, |turn| {
                let state = turn.state_mut();
                state.body.velocity += if same_way { change } else { -change };
                state.body.speed = state.body.velocity.abs() * 3.6;
                state.body.awake = true;
                state.body.since_switching = 0.0;
            });
        }
        let until = self.time + SAME;
        let known = self.met.iter_mut().find(|met| met.is_of((vehicle, end), other));
        let damaged = match known {
            Some(met) => std::mem::replace(&mut met.damaged, true),
            None => {
                self.met.push(Met {
                    vehicle,
                    end,
                    other,
                    until,
                    damaged: true,
                    inside: false,
                });
                false
            }
        };
        let there = self.fleet.vehicle(other).map(|body| {
            let beta = fitted(body.definition(), other_end).beta;
            (body.state.body.mass.total, beta)
        });
        if let (false, Some((other_mass, beta))) = (damaged, there) {
            let trains = [mass, strike.other_mass];
            self.fleet.with_turn(vehicle, |turn| {
                let loss = 0.5 * (fitted(turn.definition(), end).beta + beta);
                let blow = Blow {
                    closing,
                    other_mass,
                    trains,
                    other,
                    loss,
                };
                struck(turn, end, &blow);
            });
        }
        true
    }

    /// Finds the ends which run into trains of another machine in a frame so long \[s\], and keeps the springs of those out of it.
    pub(super) fn meet_replicas(&mut self, ids: &[VehicleId], frame: f64) {
        if !self.vehicles().any(WorldVehicle::is_replica) {
            self.met.clear();
            return;
        }
        for met in &mut self.met {
            met.inside = false;
        }
        for id in ids {
            let Some(body) = self
                .fleet
                .vehicle(*id)
                .filter(|_| self.vehicle(*id).is_some_and(|vehicle| !vehicle.is_replica()))
            else {
                continue;
            };
            let velocity = body.state.body.velocity;
            let free = End::BOTH.map(|end| body.state.couplers[end].coupled.is_none());
            let mut neighbours = body.state.neighbours;
            let mut is_hidden = false;
            for end in End::BOTH {
                let Some(found) = neighbours[end].filter(|_| free[end.index()]) else {
                    continue;
                };
                let is_theirs = self.vehicle(found.vehicle).is_some_and(WorldVehicle::is_replica);
                if is_theirs && self.meet((*id, end), velocity, &found, frame) {
                    neighbours[end] = None;
                    is_hidden = true;
                }
            }
            if is_hidden {
                self.fleet.set_neighbours(*id, neighbours);
            }
        }
        let now = self.time;
        self.met.retain(|met| met.inside || met.until > now);
    }

    /// An end with a vehicle of another machine before it. True: its springs don't act.
    fn meet(&mut self, own: (VehicleId, End), velocity: f64, found: &Neighbour, frame: f64) -> bool {
        if !self.settings.replicas_collide {
            return true;
        }
        let their = self
            .fleet
            .vehicle(found.vehicle)
            .map_or(0.0, |other| other.state.body.velocity);
        let closing = velocity * own.1.sign() + their * found.end.sign();
        let now = self.time;
        let known = self.met.iter().position(|met| met.is_of(own, found.vehicle));
        let is_recent = known.is_some_and(|at| self.met[at].until > now);
        let meets = f64::from(found.distance) <= closing.max(0.0) * frame;
        if meets && closing > SOFT && !is_recent {
            if let Some(strike) = self.strike_between(own, (found.vehicle, found.end), closing) {
                self.met.retain(|met| !met.is_of(own, found.vehicle));
                self.met.push(Met {
                    vehicle: own.0,
                    end: own.1,
                    other: found.vehicle,
                    until: now + SAME,
                    damaged: false,
                    inside: true,
                });
                self.report.strikes.push(strike);
                return true;
            }
        }
        // after a hit the two are in each other for a moment: springs so far gone would hurl them apart
        let Some(met) = known.and_then(|at| self.met.get_mut(at)) else {
            return false;
        };
        met.inside = found.distance < TOUCHING;
        met.inside || (is_recent && meets)
    }
}
