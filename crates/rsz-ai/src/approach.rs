// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/speed.cpp (adjust_desired_speed_for_target_speed, adjust_desired_speed_for_braking_curve, adjust_desired_speed_for_final_approach, adjust_desired_speed_for_current_speed, brake_response_horizon)
//! The acceleration he asks for: on the way to the next lower speed or to a stop, and by the speed he has.

use rsz_core::End;
use rsz_vehicle_def::fiz::{BrakeSystem, LocalBrakeKind};

use crate::braking_curve::{
    Approach, demand, fill_run, fill_time, is_brake_acting, shaped_demand, stops_where_it_is,
};
use crate::driver::Driver;
use crate::math::within;
use crate::orders::Orders;
use crate::scene::Scene;
use crate::state::{NO_ACCELERATION, NO_MOVEMENT, UPHILL_GRAVITY, least_speed};

/// What a heavy goods train is let accelerate with at least, whatever its couplers take \[m/s2\] (`HeavyCargoTrainAcceleration`).
const LEAST_ACCELERATION: f64 = 0.10;
/// A gradient over this one goes down by \[m/s2\].
const DOWNHILL: f64 = 0.025;

/// The way in which the gradient alone brings a train rolling uphill to a stand \[m\] (`uphill_stopping_distance`).
pub(crate) fn uphill_stopping_distance(speed: f64, gravity: f64) -> f64 {
    (speed / 3.6) * (speed / 3.6) / (2.0 * (-gravity).max(0.01))
}

/// The speed from which it does so over a distance \[km/h\] (`uphill_coasting_speed`).
fn uphill_coasting_speed(distance: f64, gravity: f64) -> f64 {
    3.6 * (2.0 * (-gravity).max(0.01) * distance.max(0.0)).sqrt()
}

impl Driver {
    /// How long the acceleration of now lasts whatever is done with the handle \[s\] (`brake_response_horizon`): half the time the
    /// air brake takes to apply, or to release with an acceleration under 0; at least what he has always looked ahead.
    pub(crate) fn response_horizon(&self, scene: &Scene<'_, '_>, acceleration: f64, first: f64) -> f64 {
        let horizon = (1.0 - first) * 30.0 / 3.6;
        if self.braking.system != BrakeSystem::Pneumatic {
            return horizon;
        }
        horizon.max(0.5 * self.brake_delay(scene, acceleration >= 0.0))
    }

    /// The time of the brake of his vehicle to apply or to release \[s\], by its setting (`BrakeDelay`).
    pub(crate) fn brake_delay(&self, scene: &Scene<'_, '_>, applying: bool) -> f64 {
        let Some(own) = scene.body(self.vehicle) else {
            return 0.0;
        };
        // two for the faster settings, two for G
        let fast = own.state.air.brakes.delay_setting.bits() > rsz_brakes::BrakeDelays::G.bits();
        let index = if fast { 0 } else { 2 } + usize::from(applying);
        own.state.individual.brake_delay(own.definition, index)
    }

    /// The highest speed of his vehicle, by which the table of the brake goes \[km/h\].
    fn table_speed(&self, scene: &Scene<'_, '_>) -> f64 {
        scene
            .body(self.vehicle)
            .map_or(0.0, |own| own.definition.fiz.body.max_speed)
    }

    /// Follows the braking curve down to the speed ahead (`adjust_desired_speed_for_braking_curve`).
    fn follow_braking_curve(&mut self, scene: &Scene<'_, '_>, speed: f64) {
        self.speeds.acceleration = self.speeds.preferred_acceleration;
        self.creep_up(scene);
        let crawl = if self.speeds.distance > 10.0 { 10.0 } else { 5.0 };
        if speed <= least_speed(crawl, self.speeds.desired) {
            return;
        }
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let (next, distance) = (self.speeds.next, self.speeds.distance);
        let factor = self.braking_distance_factor(scene, next);
        let braking = self.braking.distance * factor;
        let orders = self.assignment.list.current();
        let slowing = if own.definition.category_flag() == 2 {
            // a car stops on a dime
            braking
        } else {
            braking.max(if orders.any(Orders::CONNECT) { 25.0 } else { 100.0 })
        };
        if braking + slowing.max(self.margins.farthest) < distance - self.margins.farthest {
            return;
        }
        let as_train = self.is_train(scene) && orders.any(Orders::OBEY_TRAIN);
        let offset = if next == 0.0 && as_train {
            // the same point as that of the final approach
            self.stopping_margin()
        } else {
            next * factor
        };
        let gravity = self.train.gravity;
        // to a stop of passengers only the time the brake takes to fill
        let first = self.braking.table.first[0];
        let filling_first = if self.speeds.next_is_stop { 1.0 } else { first };
        let independent = match own.definition.fiz.brakes.local {
            LocalBrakeKind::Pneumatic | LocalBrakeKind::Hydraulic => own.state.air.brakes.levers.independent,
            _ => 0.0,
        };
        let approach = Approach {
            speed,
            target: next,
            distance,
            offset,
            gravity,
            acceleration: self.train.acceleration,
            brake_applied: is_brake_acting(self.braking.handle, independent),
            speedup_horizon: self.response_horizon(scene, self.train.acceleration, first),
            fill_horizon: self.response_horizon(scene, 1.0, filling_first),
        };
        let table = (self.braking.system == BrakeSystem::Pneumatic)
            .then_some((&self.braking.table, self.table_speed(scene)));
        let deceleration = demand(&approach, table);
        self.speeds.acceleration = self.speeds.acceleration.min(deceleration);
        if speed <= next {
            return;
        }
        if deceleration < gravity - 0.001 {
            // no power above the speed being braked for
            self.speeds.acceleration = self.speeds.acceleration.min(NO_ACCELERATION);
        } else if gravity < UPHILL_GRAVITY
            && orders.any(Orders::OBEY_TRAIN)
            && !self.is_braked_for_good_uphill(scene, speed)
            && distance - uphill_stopping_distance(speed, gravity) > offset
        {
            // the gradient alone slows it down more than is asked for: it goes on at this speed until that changes
            self.speeds.acceleration = self.speeds.preferred_acceleration.min(0.0);
            self.speeds.desired = least_speed(
                self.speeds.desired,
                uphill_coasting_speed(distance - offset, gravity),
            );
        }
    }

    /// Shunting locomotives in multiple up to a stop he goes no faster than the train brake still stops them from.
    ///
    /// The original doesn't: under 10 km/h it takes power again, up to 10 km/h and more, until 12 m before the signal. An
    /// engine alone stops there by its independent brake. The train brake takes longer to act than that way lasts, so two
    /// locomotives in multiple stood before the signal or passed it by the moment his look fell on.
    fn creep_up(&mut self, scene: &Scene<'_, '_>) {
        // onto vehicles he goes at a speed of its own
        let to_a_stop = self.speeds.next == 0.0 && self.obstacle.distance >= 50.0;
        if !self.creeps_up() || !to_a_stop || !self.assignment.list.current().any(Orders::SHUNT) {
            return;
        }
        let time = self.response_horizon(scene, 1.0, self.braking.table.first[0]);
        let room = (self.speeds.distance - self.margins.nearest).max(0.0);
        // he takes power only so much under the speed he wants, and has to get there
        let speed = (3.6 * room / time).max(self.margins.under + 1.0);
        self.speeds.desired = least_speed(self.speeds.desired, speed);
    }

    /// Whether he shunts locomotives in multiple by the train brake, and so comes up to a stop slowly ([`Self::creep_up`]).
    fn creeps_up(&self) -> bool {
        let in_multiple = self.train.vehicles > 1 && self.train.engines == self.train.vehicles;
        in_multiple && self.braking.system == BrakeSystem::Pneumatic
    }

    /// From how far the last metres to a stop begin \[m\] (`final_approach_range`). For shunting the range is some 10 m, which at
    /// 10 km/h is gone before an independent brake worked by time acts, and REF ran past the signal (pull request 1222).
    fn final_approach_range(&self, scene: &Scene<'_, '_>, speed: f64) -> f64 {
        let farthest = self.margins.farthest;
        let Some(own) = scene.body(self.vehicle) else {
            return farthest;
        };
        let brakes = &own.state.air.brakes;
        let shunts = self.is_train(scene) && self.assignment.list.current().any(Orders::SHUNT);
        let by_time = brakes.independent_handle.base().timed;
        // braked by the train brake it has no use for it: it stops short of the signal and creeps on. Onto vehicles it coasts
        let by_train_brake =
            self.braking.system != BrakeSystem::Individual && !self.brakes_as_light_engine(scene);
        // locomotives in multiple are slow already when they get there, which those of the original aren't: with the longer range
        // they stood short of the signal and moved off again
        let slow_already = by_train_brake || self.creeps_up();
        if !shunts || !by_time || slow_already || self.obstacle.distance < 50.0 {
            return farthest;
        }
        let fill = fill_time(own.definition.fiz.brakes.max_cylinder_pressure.local);
        farthest + fill_run(speed, brakes.levers.independent > 0.0, fill)
    }

    /// The last metres to a stop (`adjust_desired_speed_for_final_approach`).
    fn draw_up(&mut self, scene: &Scene<'_, '_>, speed: f64) {
        if !self.is_train(scene) {
            self.speeds.desired = least_speed(self.speeds.desired, 5.0);
            return;
        }
        let orders = self.assignment.list.current();
        if orders.any(Orders::SHUNT.with(Orders::CONNECT)) && self.obstacle.distance < 50.0 {
            // sidings are filled up closely
            self.speeds.desired = least_speed(5.0, self.speeds.desired);
            return;
        }
        let (next, distance) = (self.speeds.next, self.speeds.distance);
        if !orders.any(Orders::OBEY_TRAIN) {
            self.speeds.desired = next;
            let room = distance + 0.1 - 0.5 * self.margins.nearest;
            let deceleration = (next * next - speed * speed) / (25.92 * room);
            self.speeds.acceleration = deceleration.min(self.braking.threshold);
            return;
        }
        // to the middle of the window it is to stop in, and no harder than that takes
        let gravity = self.train.gravity;
        let margin = self.stopping_margin();
        let room = (distance - margin).max(0.5);
        let by_air = self.braking.system == BrakeSystem::Pneumatic;
        self.speeds.acceleration = if by_air {
            shaped_demand(
                speed,
                next,
                room,
                gravity,
                &self.braking.table,
                self.table_speed(scene),
            )
        } else {
            (next * next - speed * speed) / (25.92 * room)
        };
        if gravity < UPHILL_GRAVITY
            && self.speeds.acceleration >= gravity - 0.001
            && !self.is_braked_for_good_uphill(scene, speed)
            && distance - uphill_stopping_distance(speed, gravity) > margin
        {
            // the gradient alone would stop it short
            self.speeds.acceleration = self.speeds.preferred_acceleration.min(0.0);
            self.speeds.desired = least_speed(
                self.speeds.desired,
                uphill_coasting_speed(distance - margin, gravity),
            );
        }
        if by_air && stops_where_it_is(speed, distance - margin, gravity) {
            self.speeds.desired = 0.0;
        }
    }

    /// The acceleration towards the next place (`adjust_desired_speed_for_target_speed`).
    pub(crate) fn adjust_speed_for_target(&mut self, scene: &Scene<'_, '_>, range: f64) {
        let preferred = self.speeds.preferred_acceleration;
        self.speeds.acceleration = if self.speeds.desired != 0.0 {
            preferred
        } else {
            -0.01
        };
        self.speeds.gravity_part = 0.0;
        let speed = self.directional_speed(scene);
        let (next, distance) = (self.speeds.next, self.speeds.distance);
        if !(next >= 0.0 && distance <= range && speed >= next) {
            return;
        }
        let (nearest, farthest) = (self.margins.nearest, self.margins.farthest);
        if speed > NO_MOVEMENT {
            if distance > nearest {
                // only a stop has a final approach; for a lower speed the curve goes on to where that begins
                if next == 0.0 && distance < self.final_approach_range(scene, speed) {
                    self.draw_up(scene, speed);
                } else {
                    self.follow_braking_curve(scene, speed);
                }
                self.speeds.acceleration = self.speeds.acceleration.min(preferred);
                return;
            }
            if next == 0.0 {
                self.speeds.desired = next;
            } else if speed <= next + self.margins.over {
                self.speeds.acceleration = preferred.max(0.0);
            }
            self.character.reaction_time = 0.1;
        } else if next > 0.0 {
            self.speeds.acceleration = preferred;
        } else {
            let on_road = self.is_car(scene);
            // it stands with some way to go: on to the signal
            let has_way = distance > if on_road { nearest } else { farthest };
            if has_way && preferred > 0.0 {
                self.speeds.acceleration = preferred;
            } else {
                self.speeds.desired = 0.0;
            }
        }
    }

    /// The acceleration by the speed of now (`adjust_desired_speed_for_current_speed`).
    pub(crate) fn adjust_speed_for_current_speed(&mut self, scene: &Scene<'_, '_>) {
        let speed = self.directional_speed(scene);
        if !self.is_train(scene) {
            let harder = -self.braking.table.first[0] * 0.5;
            self.slow_down(speed, -0.9, harder);
            return;
        }
        self.slow_down(speed, -0.85, -0.05 + self.braking.threshold);
        if self.train.gravity > DOWNHILL {
            self.hold_speed_downhill(scene, speed);
        }
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        // a goods train isn't jerked: its couplers would break
        let end = if own.state.controllers.direction_absolute >= 0 {
            End::Rear
        } else {
            End::Front
        };
        let mut most = 0.5 * own.definition.fiz.couplers[end].draw_force / self.train.mass;
        if self.train.vehicles > self.train.engines {
            most *= (speed * 0.025).clamp(0.2, 1.0);
        }
        let most = within(most, LEAST_ACCELERATION, self.speeds.preferred_acceleration);
        self.speeds.acceleration = self.speeds.acceleration.min(most);

        let next = self.speeds.next;
        if speed < self.speeds.desired {
            let threshold = if !self.train.ready || next > speed - 40.0 {
                self.braking.table.first[0] * 0.8
            } else {
                -self.braking.threshold
            };
            let least = threshold / (1.2 * self.braking_distance_factor(scene, next));
            if -self.speeds.acceleration * self.brake_factor(scene) < least {
                self.speeds.acceleration = self.speeds.acceleration.max(NO_ACCELERATION);
            }
        }
    }

    /// Over the speed he wants: to stand he brakes hard, over the margin by `harder`, under it he only takes the power off.
    fn slow_down(&mut self, speed: f64, to_stand: f64, harder: f64) {
        let desired = self.speeds.desired;
        if speed <= desired {
            return;
        }
        let limit = if desired == 0.0 {
            to_stand
        } else if speed > desired + self.margins.over {
            harder
        } else {
            self.speeds.preferred_acceleration.max(0.0)
        };
        self.speeds.acceleration = self.speeds.acceleration.min(limit);
    }

    /// Down a gradient the train is held a little under its limit, by the speed it will have once the brake has responded.
    fn hold_speed_downhill(&mut self, scene: &Scene<'_, '_>, speed: f64) {
        let (gravity, desired, next) = (self.train.gravity, self.speeds.desired, self.speeds.next);
        let by_air = self.braking.system == BrakeSystem::Pneumatic;
        let first = self.braking.table.first[0];
        let horizon = self.response_horizon(scene, self.train.acceleration, first);
        let expected = speed + 3.6 * horizon * self.train.acceleration;
        let mut limit = desired;
        if next > 0.0
            && next < limit
            && speed <= next + self.margins.over
            && self.speeds.distance < f64::max(2.0 * self.braking.distance, 500.0)
        {
            // already under a lower limit ahead it doesn't speed up towards that
            limit = next;
        }
        // the steeper, the harder the train pulls away once the brake eases
        let band = if by_air {
            (gravity * 15.0).clamp(1.0, 3.0)
        } else {
            (gravity * 7.5).clamp(1.0, 1.5)
        };
        // made up over the time the brake takes, not at once: that would come as a deep application
        let gain = f64::min(0.04, 1.0 / (3.6 * horizon.max(1.0)));
        if expected > desired && desired == 0.0 {
            self.speeds.acceleration = self.speeds.acceleration.min(-0.85);
        } else {
            let demand = NO_ACCELERATION - gain * (expected - (limit - band));
            let demand = rsz_brakes::flow::clamp(
                demand,
                -0.05 + self.braking.threshold,
                self.speeds.preferred_acceleration.max(NO_ACCELERATION),
            );
            self.speeds.acceleration = self.speeds.acceleration.min(demand);
            if self.train.cargo && first > 0.2 && expected > limit {
                // over the threshold of its brake
                self.speeds.acceleration -= (first - 0.2).clamp(0.0, 0.15);
            }
        }
        if speed > NO_MOVEMENT {
            // from here on it is what the brake alone has to give, the gradient added back where it is compared
            self.speeds.acceleration -= gravity;
            self.speeds.gravity_part = gravity;
            self.speeds.acceleration -= 0.15 * (speed - desired).clamp(0.0, 5.0);
        }
    }

    /// How much harder he brakes than the deceleration he wants, by what is missing of it and how near the place is
    /// (`BrakeAccFactor`).
    pub(crate) fn brake_factor(&self, scene: &Scene<'_, '_>) -> f64 {
        let speed = scene.body(self.vehicle).map_or(0.0, |own| own.speed());
        let (wanted, threshold) = (self.speeds.acceleration, self.braking.threshold);
        // a train under the speed asked for at the place ahead has nothing left to lose before it: the factor grows without bound as
        // the place comes near, and one held down a gradient was braked far too hard (pull request 263; REF had it so)
        let near = (self.speeds.distance > self.margins.nearest && speed > self.speeds.next)
            || speed > self.speeds.desired + self.margins.over;
        if threshold == 0.0 || wanted >= 0.0 || !near {
            return 1.0;
        }
        let late = if self.braking.handle < 0.5 { 1.5 } else { 1.0 };
        1.0 + self.braking.reaction * late * speed / (self.speeds.distance.max(0.0) + 1.0)
            * ((wanted - self.train.acceleration) / threshold)
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{Yard, track};

    #[test]
    fn a_train_under_the_speed_ahead_isnt_braked_the_harder_for_it() {
        let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
        let id = yard.train("t", "line", 200.0, 1, false);
        for (speed, next, desired, harder) in [
            (50.0, 40.0, 60.0, true),
            // down a gradient, held under the speed of a place 30 m ahead
            (39.0, 40.0, 60.0, false),
            (40.0, 40.0, 60.0, false),
            // over the speed of now it is, wherever the place is
            (39.0, 40.0, 30.0, true),
            (10.0, -1.0, 60.0, true),
        ] {
            let body = &mut (yard.vehicles.fleet_mut().vehicle_mut(id).expect("there"))
                .state
                .body;
            (body.velocity, body.speed) = (speed / 3.6, speed);
            yard.with(id, |driver, scene| {
                (driver.braking.threshold, driver.braking.reaction) = (-0.2, 0.25);
                (driver.margins.nearest, driver.margins.over) = (10.0, 3.0);
                (driver.speeds.next, driver.speeds.desired) = (next, desired);
                (driver.speeds.distance, driver.speeds.acceleration) = (30.0, -0.3);
                let factor = driver.brake_factor(scene);
                assert_eq!(factor > 1.0, harder, "{speed} {next} {desired}: {factor}");
            });
        }
    }
}
