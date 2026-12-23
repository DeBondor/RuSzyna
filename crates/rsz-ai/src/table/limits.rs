// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/speedtable.cpp (latch_point_limit, update_point_limits, apply_point_limits)
//! The limits at a point (`PointVelocity`): what the sign said as the head passed it holds until the head is past the point.
//!
//! They are kept apart from the table, which is filled anew on a change of the direction, of the train or of the driver, and
//! are measured by the movement in the world: stopping, going back and on between the sign and the point keeps them.

use rsz_core::glam::DVec3;
use rsz_core::{ByEnd, End, VehicleId};
use serde::{Deserialize, Serialize};

use super::scan::are_ends;
use super::{PointFlags, SpeedPoint};
use crate::driver::Driver;
use crate::math::lerp;
use crate::scene::{Scene, SignId};

/// A longer way between two looks isn't driving: the train was put elsewhere \[m\].
const LONGEST_STEP: f64 = 200.0;

/// A limit kept (`point_limit`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PointLimit {
    /// The sign.
    pub source: SignId,
    /// What it said \[km/h\], -1 none.
    pub velocity: f64,
    /// How far the head has to go to the point \[m\].
    pub distance: f64,
    /// From the sign to the point \[m\].
    pub from_sign: f64,
    /// The way to the point, in the world; zero while it isn't known.
    pub heading: DVec3,
    /// How far the end of the train that way was ahead of the vehicle measured by, at the last look \[m\].
    pub end: Option<f64>,
}

/// The limits kept, and the train they are measured by.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PointLimits {
    /// The limits.
    pub limits: Vec<PointLimit>,
    /// The vehicle whose movement moves them.
    vehicle: Option<VehicleId>,
    /// Where it was at the last look.
    position: DVec3,
    /// The ends of the train then.
    ends: Option<ByEnd<VehicleId>>,
    /// Its length then \[m\].
    length: f64,
}

impl PointLimits {
    /// Whether what a sign said is kept already.
    pub fn has(&self, sign: SignId) -> bool {
        self.limits.iter().any(|limit| limit.source == sign)
    }

    /// The vehicle came to another place (`movePointLimits`).
    fn follow(&mut self, position: DVec3) {
        let movement = position - self.position;
        let length = movement.length();
        if length >= LONGEST_STEP {
            self.limits.clear();
        } else if length > 0.0 {
            let step = movement / length;
            for limit in &mut self.limits {
                if limit.heading.length() < 0.5 {
                    limit.heading = step;
                }
                let along = step.dot(limit.heading);
                limit.distance += if along >= 0.0 { -length } else { length };
                // the way follows the line, step by step; a jolt aside doesn't turn it
                if along.abs() > 0.5 {
                    limit.heading = if along >= 0.0 { step } else { -step };
                }
            }
        }
    }
}

impl Driver {
    /// The way the train goes, along the vehicle of the driver; zero while it isn't known (`travel_direction`).
    pub(crate) fn travel_direction(&self, scene: &Scene<'_, '_>) -> DVec3 {
        let Some(vehicle) = scene
            .vehicle(self.vehicle)
            .filter(|_| self.assignment.direction != 0)
        else {
            return DVec3::ZERO;
        };
        let along = vehicle.end(End::Front) - vehicle.end(End::Rear);
        if along.length() < 0.001 {
            return DVec3::ZERO;
        }
        along.normalize() * f64::from(self.assignment.direction.signum())
    }

    /// How far the end of the train farthest along a heading is ahead of the vehicle of the driver \[m\] (`point_limit_end`).
    fn end_along(&self, scene: &Scene<'_, '_>, heading: DVec3) -> f64 {
        let origin = scene.position(self.vehicle);
        let ends = self.train.ends.0.iter().filter_map(|id| scene.vehicle(*id));
        ends.flat_map(|vehicle| End::BOTH.map(|end| (vehicle.end(end) - origin).dot(heading)))
            .reduce(f64::max)
            .unwrap_or(0.0)
    }

    /// Keeps what a sign says as the head passes it (`latch_point_limit`).
    fn keep_point_limit(&mut self, scene: &Scene<'_, '_>, point: &SpeedPoint) {
        let Some(source) = point.event().filter(|event| !self.point_limits.has(*event)) else {
            return;
        };
        let heading = self.travel_direction(scene);
        self.point_limits.limits.push(PointLimit {
            source,
            velocity: point.velocity,
            distance: point.distance + point.beyond,
            from_sign: point.beyond,
            heading,
            end: None,
        });
    }

    /// Moves the limits kept by the movement of the train, and drops those which are over (`update_point_limits`).
    pub(crate) fn update_point_limits(&mut self, scene: &Scene<'_, '_>) {
        let position = scene.position(self.vehicle);
        let same_vehicle = self.point_limits.vehicle == Some(self.vehicle);
        if same_vehicle {
            self.point_limits.follow(position);
        }
        let before = self.point_limits.position;
        let ends = self.train.ends;
        let train_changed = (self.point_limits.ends)
            .is_none_or(|old| !are_ends(&old, ends[End::Front], ends[End::Rear]))
            || (self.train.length - self.point_limits.length).abs() > 0.5;
        self.point_limits.vehicle = Some(self.vehicle);
        self.point_limits.position = position;
        self.point_limits.ends = Some(ends);
        self.point_limits.length = self.train.length;
        // vehicles coupled at the end towards the point bring the head nearer to it. Only then the end is looked at: in curves it
        // shifts by itself. Measured by another vehicle, the end is taken over to its place
        let mut limits = std::mem::take(&mut self.point_limits.limits);
        for limit in limits.iter_mut().filter(|limit| limit.heading.length() >= 0.5) {
            let end = self.end_along(scene, limit.heading);
            if let Some(old) = limit.end.filter(|_| train_changed) {
                let old = if same_vehicle {
                    old
                } else {
                    old + (before - position).dot(limit.heading)
                };
                limit.distance -= end - old;
            }
            limit.end = Some(end);
        }
        let travel = self.travel_direction(scene);
        limits.retain(|limit| !self.is_over(limit, travel));
        self.point_limits.limits = limits;
    }

    /// Whether a limit kept is passed, left behind, or read anew by the table (`isPointLimitDone`).
    fn is_over(&self, limit: &PointLimit, travel: DVec3) -> bool {
        let counts = PointFlags::ENABLED
            .with(PointFlags::EVENT)
            .with(PointFlags::POINT_SPEED);
        limit.distance < 0.0
            // the head is back before the sign
            || limit.distance > limit.from_sign + 1.0
            // the sign is ahead again, and the train goes towards it
            || (travel.dot(limit.heading) > 0.0
                && (self.table.points.iter()).any(|point| {
                    point.event() == Some(limit.source) && point.flags.has(counts) && point.distance > 0.0
                }))
    }

    /// From how far before its point a limit is held to \[m\] (`point_limit_approach`): the braking curve alone would leave a slow
    /// train over it.
    pub(crate) fn point_limit_approach(&self, scene: &Scene<'_, '_>) -> f64 {
        let speed = scene.body(self.vehicle).map_or(0.0, |body| body.speed());
        self.margins.farthest + speed / 3.6 * 5.0
    }

    /// The limits kept, taken as the places of the table are (`apply_point_limits`).
    pub(super) fn apply_point_limits(&mut self, scene: &Scene<'_, '_>) {
        let travel = self.travel_direction(scene);
        let Some(speed) = scene.body(self.vehicle).map(|body| body.speed()) else {
            return;
        };
        let approach = self.point_limit_approach(scene);
        for limit in self.point_limits.limits.clone() {
            // not those which limit nothing, nor what the train goes away from
            if limit.velocity < 0.0 || limit.distance <= 0.0 || travel.dot(limit.heading) <= 0.0 {
                continue;
            }
            let (velocity, distance) = (limit.velocity, limit.distance);
            let mut acceleration = (velocity * velocity - speed * speed) / (25.92 * distance);
            if speed < velocity {
                acceleration = self.with_room_to_brake(scene, acceleration, velocity, distance);
            }
            if distance < approach && velocity < self.speeds.desired {
                self.speeds.desired = velocity;
            }
            if acceleration <= self.speeds.acceleration
                && (velocity < self.speeds.next || self.speeds.next < 0.0)
            {
                self.speeds.acceleration = acceleration;
                self.speeds.next = velocity;
                self.speeds.distance = distance;
                self.speeds.next_is_stop = false;
            }
        }
    }

    /// An acceleration towards a place, more with room enough to brake: smoothly up to the one the driver likes.
    pub(super) fn with_room_to_brake(
        &self,
        scene: &Scene<'_, '_>,
        acceleration: f64,
        velocity: f64,
        distance: f64,
    ) -> f64 {
        let braking = 1.2 * self.braking.distance * self.braking_distance_factor(scene, velocity);
        if braking > 0.0 {
            let share = ((distance - braking) / braking).clamp(0.0, 1.0);
            lerp(acceleration, self.speeds.preferred_acceleration, share)
        } else {
            acceleration
        }
    }

    /// A place with a limit at a point (`tableUpdatePointLimit`). Returns true when it is done with.
    pub(super) fn update_point_limit(&mut self, scene: &Scene<'_, '_>, point: &mut SpeedPoint) -> bool {
        if point.distance + point.beyond < 0.0 {
            point.clear();
            return true;
        }
        if point.distance < 0.0 {
            if point.event().is_some_and(|event| self.point_limits.has(event)) {
                // a table filled anew found the sign under the train
                point.clear();
                return true;
            }
            if point.velocity != 0.0 {
                // what it says now holds, whatever becomes of the table. A stop stays there, for its cell may still lift it
                self.keep_point_limit(scene, point);
                point.clear();
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(distance: f64) -> PointLimits {
        PointLimits {
            limits: vec![PointLimit {
                source: SignId::Event(rsz_core::EventId(1)),
                velocity: 20.0,
                distance,
                from_sign: 100.0,
                heading: DVec3::ZERO,
                end: None,
            }],
            ..PointLimits::default()
        }
    }

    #[test]
    fn a_limit_comes_nearer_forwards_and_goes_away_backwards() {
        let mut limits = kept(90.0);
        limits.position = DVec3::new(0.0, 0.0, 10.0);
        limits.follow(DVec3::new(0.0, 0.0, 30.0));
        // the first step tells the way
        assert_eq!(
            (limits.limits[0].distance, limits.limits[0].heading),
            (70.0, DVec3::Z)
        );
        limits.position = DVec3::new(0.0, 0.0, 30.0);
        limits.follow(DVec3::new(0.0, 0.0, 25.0));
        assert_eq!(
            (limits.limits[0].distance, limits.limits[0].heading),
            (75.0, DVec3::Z)
        );
        // a jolt aside counts as a way, and turns nothing
        limits.position = DVec3::ZERO;
        limits.follow(DVec3::new(0.1, 0.0, 0.0));
        assert_eq!(limits.limits[0].heading, DVec3::Z);
    }

    #[test]
    fn a_train_put_elsewhere_forgets_them() {
        let mut limits = kept(90.0);
        limits.follow(DVec3::new(0.0, 0.0, 200.0));
        assert!(limits.limits.is_empty());
    }
}
