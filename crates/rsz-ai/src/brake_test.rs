// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/speed.cpp (adjust_desired_speed_for_braking_test)
//! The brake test on the way (`hamowanie kontrolne`), as the timetable asks for it.

use rsz_physics::VehicleCommand as C;
use rsz_vehicle_def::fiz::{BrakeSystem, HandleKind};

use crate::driver::Driver;
use crate::math::within;
use crate::orders::Orders;
use crate::scene::Scene;
use crate::service::makes_brake_test;
use crate::state::{ACCELERATION, BRAKE_TEST_ACCELERATION, BrakeTestStage as Stage};

/// The speed it is made at, or that of the timetable if it is lower \[km/h\].
const TEST_SPEED: f64 = 60.0;
/// By how much the train slows down in it \[km/h\].
const SLOWS_BY: f64 = 8.0;

impl Driver {
    /// The brake test on the way: at most as soft as what the way ahead asks for.
    pub(crate) fn adjust_speed_for_brake_test(&mut self, scene: &mut Scene<'_, '_>) {
        let stage = self.braking.test.stage;
        let has_other_valve = scene
            .body(self.vehicle)
            .is_some_and(|own| own.definition.fiz.brakes.handle == HandleKind::FVel6);
        if stage == Stage::Done
            || (stage == Stage::Waiting && !makes_brake_test(&self.service.run.run_flags()))
            || !self.is_train(scene)
            // it doesn't let its brakes go right
            || has_other_valve
            || !self.assignment.list.current().any(Orders::OBEY_TRAIN)
            || self.person
        {
            return;
        }
        let speed = self.directional_speed(scene);
        let now = self.timers.elapsed;
        let by_route = self.speeds;
        let train = &self.train;
        match stage {
            Stage::Waiting => {
                let timetable = self.service.run.max_speed;
                if self.flags.primary
                    && speed < self.speeds.desired
                    && train.gravity >= 0.0
                    && self.speeds.acceleration >= ACCELERATION
                    && timetable >= 10.0
                    && speed > timetable.min(TEST_SPEED) - 2.0
                {
                    let test = &mut self.braking.test;
                    test.stage = Stage::Applying;
                    test.braking_time = now;
                    test.brake_speed = speed;
                }
            }
            Stage::Applying => {
                self.brake_for_test(BRAKE_TEST_ACCELERATION);
                if now - self.braking.test.braking_time > 1.0 {
                    self.braking.force_air = true;
                    scene.command(self.vehicle, C::EpFuseSwitch { on: false });
                    self.braking.test.stage = Stage::SwitchingToAir;
                }
            }
            Stage::SwitchingToAir => {
                self.brake_for_test(BRAKE_TEST_ACCELERATION);
                let test = &mut self.braking.test;
                if now - test.braking_time > 2.0 {
                    test.braking_time = now;
                    test.brake_speed = speed;
                    test.release_speed = speed - SLOWS_BY;
                    test.stage = Stage::Measuring;
                }
            }
            Stage::Measuring => {
                let (acceleration, threshold) = (train.acceleration, self.braking.threshold);
                self.brake_for_test(within(-acceleration, threshold * 1.01, threshold * 1.21));
                let test = &mut self.braking.test;
                if speed <= test.release_speed {
                    test.stage = Stage::Releasing;
                    test.braking_time = now - test.braking_time;
                    test.deceleration = acceleration;
                    test.releasing_time = now;
                }
            }
            Stage::Releasing => {
                if train.ready {
                    if self.braking.system == BrakeSystem::ElectroPneumatic {
                        scene.command(self.vehicle, C::EpFuseSwitch { on: true });
                    }
                    self.braking.force_air = false;
                    let test = &mut self.braking.test;
                    test.stage = Stage::Done;
                    test.releasing_time = now - test.releasing_time;
                    test.final_speed = speed;
                }
            }
            Stage::Done => {}
        }
        if self.braking.test.is_braking() && by_route.acceleration < self.speeds.acceleration {
            // a stop or a limit comes up meanwhile
            self.speeds.acceleration = by_route.acceleration;
            self.speeds.gravity_part = by_route.gravity_part;
            self.speeds.desired = self.speeds.desired.min(by_route.desired);
        }
    }

    fn brake_for_test(&mut self, acceleration: f64) {
        self.speeds.acceleration = acceleration;
        self.speeds.gravity_part = 0.0;
        self.speeds.desired = self.braking.test.brake_speed;
    }
}
