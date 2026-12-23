// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/speed.cpp
//! How fast to go and how hard to brake.
//!
//! [`Driver::pick_optimal_speed`] is here with its order of the steps, and what the speed table needs. The steps which make a
//! speed and an acceleration of what the table says are still to be written.

use crate::driver::Driver;
use crate::math::lerp;
use crate::orders::Orders;
use crate::scene::Scene;
use crate::state::{LimitEnd, NO_ACCELERATION, StopReason, least_speed};
use crate::unported::unported;

unported! {
    /// The speed for each stage of uncoupling.
    "ai/speed.cpp: set_velocity_for_uncoupling" fn set_velocity_for_uncoupling() -> () = ();
    /// Keeps off the vehicle ahead, and off a closed crossing: `rsz_vehicle::road::following`, `crossing_yield`.
    "ai/speed.cpp: adjust_desired_speed_for_obstacles" fn adjust_speed_for_obstacles() -> () = ();
    /// The limits of the track and of the signals, and the passengers at a stop.
    "ai/speed.cpp: adjust_desired_speed_for_limits" fn adjust_speed_for_limits() -> () = ();
    /// The acceleration towards the next place, with the final approach and the braking curve.
    "ai/speed.cpp: adjust_desired_speed_for_target_speed" fn adjust_speed_for_target(range: f64) -> () = ();
    /// The acceleration by the speed of now.
    "ai/speed.cpp: adjust_desired_speed_for_current_speed" fn adjust_speed_for_current_speed() -> () = ();
    /// The brake test on the way: [`crate::state::BrakeTest`].
    "ai/speed.cpp: adjust_desired_speed_for_braking_test" fn adjust_speed_for_brake_test() -> () = ();
    /// Uphill a train which comes to a stand is held in time.
    "ai/speed.cpp: hold_train_coming_to_stand_uphill" fn hold_train_uphill() -> () = ();
}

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
            self.set_velocity(scene, speed, speed, StopReason::None);
            self.speeds.desired = least_speed(self.speeds.desired, speed);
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
}
