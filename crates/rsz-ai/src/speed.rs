// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/speed.cpp
//! How fast to go and how hard to brake: the order of the steps, the limits, the vehicle ahead, uncoupling, and a stop uphill. The
//! way down to the next place is in [`crate::approach`], the brake test in [`crate::brake_test`].

use rsz_vehicle::road::{crossing_yield, following};
use rsz_vehicle_def::fiz::BrakeSystem;

use crate::driver::Driver;
use crate::hints::Hint;
use crate::math::lerp;
use crate::orders::Orders;
use crate::scene::Scene;
use crate::state::{LimitEnd, NO_ACCELERATION, NO_MOVEMENT, StopReason, UPHILL_GRAVITY, least_speed};

/// Farther than this a vehicle ahead is of no concern \[m\].
const IN_SIGHT: f64 = 5000.0;
/// Within this a train takes care of a vehicle ahead whatever it does \[m\].
const TAKES_CARE: f64 = 250.0;
/// How often he looks round with something near ahead \[s\].
const ALERT: f64 = 0.1;

impl Driver {
    /// More room to brake for low speeds and on wet rails, as a factor of the braking distance (`braking_distance_multiplier`).
    pub(crate) fn braking_distance_factor(&self, scene: &Scene<'_, '_>, target: f64) -> f64 {
        let friction = 1.0 / scene.around.grip;
        if target > 65.0 {
            return friction;
        }
        if target < 5.0 {
            let speed = scene.body(self.vehicle).map_or(0.0, |body| body.speed());
            if self.is_dmu(scene) && speed < 40.0 && target == 0.0 {
                // its gearbox still pushes it at the end
                let most = (1.0 + f64::from(self.train.vehicles) * 0.5).clamp(2.0, 4.0);
                return lerp(most, 1.0, speed / 40.0) * friction;
            }
            let first = self.braking.table.first[1];
            if first > 0.2 && (self.train.cargo || self.train.gravity > 0.025) {
                return lerp(1.0, 2.0, ((first - 0.2) / 0.2).clamp(0.0, 1.0)) * friction;
            }
            return friction;
        }
        // up to three times as much, the more the lower the speed
        lerp(3.0, 1.0, (target - 5.0) / 60.0) * friction
    }

    /// Makes up his mind how fast to go and how hard to pull or to brake (`pick_optimal_speed`).
    pub(crate) fn pick_optimal_speed(&mut self, scene: &mut Scene<'_, '_>, range: f64) {
        self.calm_down(scene);
        self.speeds.desired = self.train.max_speed;
        self.speeds.acceleration = self.speeds.preferred_acceleration;
        let orders = self.assignment.list.current();
        let timetable = self.service.run.max_speed;
        if orders.any(Orders::OBEY_TRAIN) && timetable > 0.0 {
            self.speeds.desired = least_speed(self.speeds.desired, timetable);
        }
        // none yet: the first one found in the table counts
        self.speeds.next = -1.0;
        if !orders.any(Orders::OBEY_TRAIN.with(Orders::BANK)) {
            let speed = self.assignment.shunt_speed;
            // told to stand he stops wherever he is; the speed ahead stays that of shunting, for what lies ahead isn't what
            // stops him (pull request 1335)
            let held = self.flags.shunt_hold && orders.any(Orders::SHUNTING);
            self.set_velocity(scene, if held { 0.0 } else { speed }, speed, StopReason::None);
            self.speeds.desired = least_speed(self.speeds.desired, speed);
        } else {
            // a train again, by an order or by a signal: it stops at its stops as any train
            self.flags.shunt_hold = false;
            self.flags.shunt_past_stop = false;
        }
        if orders.any(Orders::DISCONNECT) {
            self.set_velocity_for_uncoupling(scene);
        }
        self.speeds.limit_end = LimitEnd {
            velocity: self.speeds.desired,
            distance: -1.0,
        };
        self.speeds.switch_clear = -1.0;
        self.speeds.distance = range;
        if !self.flags.active {
            self.speeds.desired = 0.0;
            self.speeds.next = 0.0;
            self.speeds.acceleration = self.speeds.acceleration.min(NO_ACCELERATION);
            return;
        }
        self.check_route_ahead(scene, range);
        self.check_departure(scene);
        let orders = self.assignment.list.current();
        if orders.any(Orders::RELEASE_ENGINE) {
            self.set_velocity(scene, 0.0, 0.0, StopReason::Asleep);
        }
        if orders.any(Orders::CHANGE_DIRECTION) {
            self.set_velocity(scene, 0.0, 0.0, StopReason::TurnRound);
        }
        self.adjust_speed_for_obstacles(scene);
        self.adjust_speed_for_limits(scene);
        self.adjust_speed_for_target(scene, range);
        self.adjust_speed_for_current_speed(scene);
        self.adjust_speed_for_brake_test(scene);
        let speeds = &mut self.speeds;
        if speeds.acceleration > NO_ACCELERATION {
            // against flickering; braking isn't averaged
            speeds.average_acceleration = 0.2 * speeds.acceleration + 0.8 * speeds.average_acceleration;
            speeds.acceleration = speeds.average_acceleration;
        }
        if speeds.desired == 0.0 {
            speeds.acceleration = speeds.acceleration.min(NO_ACCELERATION);
        }
        speeds.acceleration = speeds.acceleration.min(speeds.preferred_acceleration);
        // a car brakes harder than that only to keep off the one ahead
        let hardest = speeds.preferred_acceleration.min(-2.0);
        let (least, most) = if self.is_car(scene) {
            (hardest, 2.0)
        } else {
            (-0.9, 0.9)
        };
        self.speeds.acceleration = self.speeds.acceleration.clamp(least, most);
        // last, for what comes before is made for a train going forward
        self.hold_train_uphill(scene);
        self.look_back(scene);
    }

    /// The speed for each stage of uncoupling (`set_velocity_for_uncoupling`).
    fn set_velocity_for_uncoupling(&mut self, scene: &Scene<'_, '_>) {
        let turned = self.assignment.direction == self.assignment.wanted_direction;
        match self.assignment.keep_vehicles {
            // the engine only turns back
            None if !self.flags.press => {}
            // it presses the buffers
            Some(_) if self.flags.press && turned => self.set_velocity(scene, 2.0, 0.0, StopReason::None),
            _ => self.set_velocity(scene, 0.0, 0.0, StopReason::Coupling),
        }
    }

    /// No faster than this from now on.
    fn limit_desired(&mut self, speed: f64) {
        self.speeds.desired = least_speed(self.speeds.desired, speed);
    }

    /// Keeps off a closed crossing and the vehicle ahead (`adjust_desired_speed_for_obstacles`).
    fn adjust_speed_for_obstacles(&mut self, scene: &Scene<'_, '_>) {
        let speed = self.directional_speed(scene);
        if self.speeds.desired < 0.0 {
            self.speeds.desired = self.train.max_speed;
        }
        if let Some(front) = self
            .closed_crossing
            .filter(|front| crossing_yield::stops(speed, *front))
        {
            let advice = crossing_yield::advise(speed, front);
            self.limit_desired(advice.velocity.floor());
            self.speeds.distance = self.speeds.distance.min(crossing_yield::stopping_gap(front));
            if advice.acceleration < 0.0 {
                self.speeds.preferred_acceleration =
                    advice.acceleration.min(self.speeds.preferred_acceleration);
            }
            if advice.acceleration < 0.0 || front < following::WATCH_DISTANCE {
                self.look_often(ALERT);
            }
        }
        if self.obstacle.distance >= IN_SIGHT {
            return;
        }
        let Some(ahead) = self.obstacle.vehicle.and_then(|id| scene.body(id)) else {
            return;
        };
        let other = ahead.speed();
        if self.is_car(scene) {
            self.follow_car(speed, other);
        }
        if other - speed < 5.0 {
            self.mind_vehicle_ahead(scene, speed, other);
        }
    }

    fn look_often(&mut self, time: f64) {
        self.character.reaction_time = self.character.reaction_time.min(time);
    }

    /// A road vehicle keeps its distance as a driver does.
    fn follow_car(&mut self, speed: f64, other: f64) {
        let gap = self.obstacle.distance;
        let advice = following::follow(speed, other, gap);
        self.limit_desired(advice.velocity.floor());
        if advice.acceleration < 0.0 {
            self.speeds.preferred_acceleration = advice.acceleration.min(self.speeds.preferred_acceleration);
        }
        if advice.acceleration < 0.0 || (gap < following::WATCH_DISTANCE && speed.max(other) > NO_MOVEMENT) {
            self.look_often(ALERT);
        }
    }

    /// One ahead which isn't much faster. `speed` is his own, `other` that of the one ahead \[km/h\].
    fn mind_vehicle_ahead(&mut self, scene: &Scene<'_, '_>, speed: f64, other: f64) {
        let on_road = self.is_car(scene);
        let gap = self.obstacle.distance;
        if gap < self.speeds.distance {
            // that is what he is to stop short of, and not the stop
            self.speeds.next_is_stop = false;
        }
        self.speeds.distance = self.speeds.distance.min(gap);
        if !on_road && gap <= TAKES_CARE {
            self.limit_desired(other.max(20.0));
            if speed > self.speeds.desired + self.margins.over {
                self.speeds.preferred_acceleration = self.speeds.preferred_acceleration.min(-0.30);
            }
        }
        let orders = self.assignment.list.current();
        if gap - self.margins.farthest - self.braking.distance * 1.15 >= 0.0 {
            if orders.any(Orders::CONNECT) {
                self.limit_desired(if gap > 100.0 { 20.0 } else { 4.0 });
            }
            return;
        }
        if other < 10.0 {
            let limit = if gap > 100.0 {
                other + 20.0
            } else {
                f64::min(8.0, other + 4.0)
            };
            self.speeds.desired = least_speed(self.speeds.desired, limit).floor();
            if orders.any(Orders::CONNECT.with(Orders::LOOSE_SHUNT)) {
                // on to it
                self.speeds.preferred_acceleration = self.speeds.preferred_acceleration.min(0.35);
                self.speeds.next = f64::min(8.0, other + 2.0).floor();
            } else {
                self.speeds.next = 0.0;
                if gap <= self.margins.nearest {
                    self.speeds.desired = 0.0;
                }
                if self.is_train(scene) && orders.any(Orders::OBEY_TRAIN) {
                    self.speeds.distance -= self.character.distance;
                }
            }
        } else if !on_road && gap < 2.0 * self.margins.farthest + 2.0 * speed {
            self.speeds.preferred_acceleration = self.speeds.preferred_acceleration.min(-0.9);
            self.speeds.next = least_speed(other.round() - 5.0, self.speeds.desired);
            if gap <= 2.0 * self.margins.farthest {
                self.speeds.desired = self.speeds.next;
            }
        }
        let moves = scene
            .body(self.vehicle)
            .is_some_and(|own| own.speed() > NO_MOVEMENT);
        let reaction = if moves { ALERT } else { 2.0 };
        if on_road {
            self.look_often(reaction);
        } else {
            self.character.reaction_time = reaction;
        }
    }

    /// A bus is to stand where it is, in a bay beside the road. It is told so again and again, and goes on within a second once it no
    /// longer is (`HoldAtBusStop`). It isn't in REF but in the newer MaSzyna.
    pub fn hold_at_bus_stop(&mut self) {
        self.timers.bus_stop_hold = self.timers.elapsed + 1.0;
    }

    /// The limits of the track and of the signals, and the passengers at a stop (`adjust_desired_speed_for_limits`).
    fn adjust_speed_for_limits(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let (speed, track) = (own.speed(), own.state.body.track.max_speed);
        for limit in [self.speeds.signal, track, self.speeds.for_driver] {
            if limit >= 0.0 {
                self.limit_desired(limit);
            }
        }
        self.check_load_exchange(scene);
        if self.service.exchange_time > 0.0 || speed > 2.0 {
            // going off ends it
            self.wait(f64::from(self.service.exchange_time));
        }
        if self.timers.elapsed < self.timers.bus_stop_hold {
            // a bus in a bay, whatever lies ahead of it
            self.speeds.desired = 0.0;
        }
        if self.timers.stop < 0.0 {
            self.speeds.desired = 0.0;
            self.cue(scene, Hint::WaitLoadExchange, 0.0);
            return;
        }
        let orders = self.assignment.list.current();
        let waits_for_way = orders.any(Orders::SHUNTING.with(Orders::OBEY_TRAIN).with(Orders::BANK))
            && self.flags.stop_here
            && speed < 0.01
            && self.speeds.signal_next == 0.0;
        if waits_for_way || orders.is_empty() {
            self.speeds.desired = 0.0;
        }
    }

    /// Uphill, the gradient alone brings a slow train to a stand within metres, far sooner than a released brake applies: the train
    /// brake goes on as it comes to a stand, stays on, and in earnest if it has begun to roll back
    /// (`hold_train_coming_to_stand_uphill`).
    fn hold_train_uphill(&mut self, scene: &Scene<'_, '_>) {
        if !self.is_train(scene)
            || !self.assignment.list.current().any(Orders::OBEY_TRAIN)
            || self.speeds.next != 0.0
            || self.speeds.distance > self.margins.farthest
            || self.train.gravity >= UPHILL_GRAVITY
        {
            return;
        }
        let speed = self.directional_speed(scene);
        if speed.abs() < NO_MOVEMENT {
            self.speeds.desired = 0.0;
            self.speeds.acceleration = self.speeds.acceleration.min(NO_ACCELERATION);
            return;
        }
        let (gravity, first) = (self.train.gravity, self.braking.table.first[0]);
        // rolling to a stand the brake has to be on its way before, no sooner than half of its time
        let brake_due = self.braking.system == BrakeSystem::Pneumatic
            && self.speeds.acceleration <= 0.0
            && speed / 3.6 / -gravity <= 0.5 * self.response_horizon(scene, 1.0, first);
        if speed < 0.0 || (speed < 5.0 && self.speeds.acceleration < 0.0) || brake_due {
            // so much on top of the gradient that the brake comes for sure
            let demand = gravity - first.max(0.15) - self.brake_increase_margin(scene);
            self.speeds.acceleration = self.speeds.acceleration.min(demand);
        }
    }
}
