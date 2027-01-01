// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/force.cpp (control_braking_force and its parts, uphill_stop_hold, uphill_brake_committed)
//! The brakes for the deceleration he wants.

use rsz_brakes::{BrakeDelays, HandlePosition};
use rsz_vehicle_def::fiz::{BrakeSystem, LocalBrakeKind};

use crate::approach::uphill_stopping_distance;
use crate::brake_charge::release_waits;
use crate::driver::Driver;
use crate::engineless_braking::{Conditions, driver_brakes, keeps_brake};
use crate::hints::Hint;
use crate::orders::Orders;
use crate::scene::{Body, Scene};
use crate::state::{NO_ACCELERATION, NO_MOVEMENT, UPHILL_GRAVITY};

/// How often he compares the deceleration with what he wants \[s\].
const LOOKS_AT_SHORTFALL: f64 = 3.0;
/// Uphill a train rolling back faster than this is braked \[km/h\].
const ROLLS_BACK: f64 = -0.1;

impl Driver {
    /// The train comes to a stand with at least a part of it on a climb (`uphill_stop_hold`): a brake released now couldn't be
    /// applied again before it stands and rolls back, so it stays, and that of the locomotive helps.
    pub(crate) fn holds_stop_uphill(&self, scene: &Scene<'_, '_>) -> bool {
        self.braking.system == BrakeSystem::Pneumatic
            && self.is_train(scene)
            && self.assignment.list.current().any(Orders::OBEY_TRAIN)
            && self.speeds.next == 0.0
            && self.speeds.distance <= self.margins.farthest
            && self.train.gravity < UPHILL_GRAVITY
            && self.directional_speed(scene).abs() < 10.0
            && self.speeds.acceleration <= 0.0
    }

    /// With the train brake on, the gradient brings a slow train to a stand sooner than the brake could be released
    /// (`uphill_brake_committed`): letting it roll on would only release the brake for nothing.
    pub(crate) fn is_braked_for_good_uphill(&self, scene: &Scene<'_, '_>, speed: f64) -> bool {
        let gravity = self.train.gravity;
        self.braking.system == BrakeSystem::Pneumatic
            && self.braking.handle > 0.0
            && gravity < UPHILL_GRAVITY
            && speed / 3.6 / -gravity < self.response_horizon(scene, -1.0, self.braking.table.first[0])
    }

    /// The brakes for the deceleration he wants (`control_braking_force`).
    pub(crate) fn control_braking_force(&mut self, scene: &mut Scene<'_, '_>) {
        if self.flags.press {
            // pressing the buffers
            return;
        }
        let speed = self.directional_speed(scene);
        // its head, or the train as a whole: the locomotive may stand for a moment while the rest runs into it
        let slips_back = self.train.gravity < -0.05
            && speed.min(self.train.velocity) < ROLLS_BACK
            && !self.braking.uphill.is_active();
        let wanted = self.speeds.acceleration;
        let releases = wanted > 0.0 && self.assignment.list.current() != Orders::DISCONNECT && !slips_back;
        if releases && !self.keeps_brake(scene) {
            self.cue(scene, Hint::BrakesRelease, 0.0);
        }
        // the acceleration of the train has the gradient in it, what he wants of the brake hasn't
        let resultant = wanted + self.speeds.gravity_part;
        let now = self.timers.elapsed;
        let shortfall = &mut self.braking.shortfall;
        if now - shortfall.time >= LOOKS_AT_SHORTFALL {
            let value = self.train.acceleration - resultant;
            // one which goes on growing with the handle left alone: the train falls behind its braking curve
            shortfall.growth = if wanted < 0.0 && value > shortfall.value + 0.005 {
                shortfall.growth + 1
            } else {
                0
            };
            shortfall.value = value;
            shortfall.time = now;
        }
        if self.is_emu(scene) && !self.braking.force_air {
            self.brake_unit(scene, speed, resultant);
        } else {
            self.brake_train(scene, speed, resultant, slips_back);
        }
        self.release_after_stop(scene);
    }

    /// Whether the computer works the brakes though the engine doesn't run, the line breaker open or the wire dead: a driver of REF
    /// touches nothing until the engine runs again, and passes the signals at stop. From the newer MaSzyna (pull requests 1154 and
    /// 1173).
    pub(crate) fn brakes_without_engine(&self, scene: &Scene<'_, '_>) -> bool {
        let (Some(own), Some(motors)) = (scene.body(self.vehicle), scene.body(self.controlling)) else {
            return false;
        };
        let slips = motors.state.body.wheels.slipping;
        let drives = self.is_car(scene) || self.drives_train(scene);
        driver_brakes(!self.person, drives, slips, own.speed())
    }

    /// A train on its way by its orders (`drives_train`). One which is only prepared keeps to the speed of shunting until its driver gets
    /// others, and would be braked for nothing; and the brake the radio-stop put on isn't to be let go.
    fn drives_train(&self, scene: &Scene<'_, '_>) -> bool {
        let drives = Orders::CHANGE_DIRECTION
            .with(Orders::CONNECT)
            .with(Orders::DISCONNECT)
            .with(Orders::SHUNT)
            .with(Orders::LOOSE_SHUNT)
            .with(Orders::OBEY_TRAIN)
            .with(Orders::BANK);
        let stopped = scene
            .body(self.vehicle)
            .is_some_and(|own| own.state.security.protection.radio_stop_state().is_braking());
        self.assignment.list.current().any(drives) && !stopped
    }

    /// Whether the brake stays on once it is on, for there is no compressor to give the air of a release back (`keepsBrake`).
    pub(crate) fn keeps_brake(&self, scene: &Scene<'_, '_>) -> bool {
        let (Some(own), Some(motors)) = (scene.body(self.vehicle), scene.body(self.controlling)) else {
            return false;
        };
        let reservoir = |body: &Body<'_>| body.state.air.supply.main_reservoir_pressure;
        self.is_train(scene)
            && !self.power.engine_active
            && keeps_brake(&Conditions {
                main_reservoir: reservoir(&own).max(reservoir(&motors)),
                worked_by_air: own.definition.fiz.brakes.system != BrakeSystem::Individual,
                electropneumatic: self.braking.system == BrakeSystem::ElectroPneumatic,
                slow: own.state.air.brakes.delay_setting.bits() <= BrakeDelays::G.bits(),
                stop_ahead: self.speeds.next == 0.0,
                distance: self.speeds.distance,
            })
    }

    /// A multiple unit by its electropneumatic brake (`controlBrakingForceMultipleUnit`).
    fn brake_unit(&mut self, scene: &mut Scene<'_, '_>, speed: f64, resultant: f64) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let most_given = own.definition.fiz.brakes.blending.max_deceleration;
        let (wanted, gravity) = (self.speeds.acceleration, self.train.gravity);
        let acceleration = self.train.acceleration;
        let table = &self.braking.table;
        // downhill it answers sooner
        let threshold = if gravity < 0.025 {
            self.braking.threshold
        } else {
            self.braking.threshold.max(-0.2)
        };
        let most = f64::min(table.first[0] + 12.0 * table.quarter[0], most_given);
        let margin = if most > 1.1 * wanted && gravity < 0.025 {
            0.05
        } else {
            0.0
        };
        let brakes_less = acceleration > resultant + margin || self.braking.handle < 0.0;
        if (wanted < threshold && brakes_less) || (gravity < -0.05 && speed < ROLLS_BACK && wanted < 0.0) {
            self.cue(scene, Hint::BrakeMore, 0.0);
        } else if self.assignment.list.current() != Orders::DISCONNECT {
            if acceleration >= resultant - 0.05 || self.keeps_brake(scene) {
                self.cue(scene, Hint::BrakeLap, 0.0);
            } else if self.braking.handle >= 0.0 && self.speeds.desired > 0.0 {
                self.cue(scene, Hint::BrakeLess, 0.0);
            }
        }
    }

    /// Any other train (`controlBrakingForceTrain`).
    fn brake_train(&mut self, scene: &mut Scene<'_, '_>, speed: f64, resultant: f64, slips_back: bool) {
        self.brake_harder(scene, resultant, slips_back);
        self.brake_softer(scene, resultant);
        self.brake_locomotive_uphill(scene, speed);
        // a car stops for sure, rather than creep into something at 1 or 2 km/h
        let unbraked = scene
            .body(self.vehicle)
            .is_some_and(|own| own.state.air.brakes.levers.independent < 0.01);
        if self.is_car(scene)
            && self.speeds.desired == 0.0
            && speed > self.speeds.desired
            && self.speeds.distance <= self.margins.nearest
            && unbraked
        {
            self.cue(scene, Hint::BrakeMore, 0.0);
        }
    }

    /// The train falls short of the deceleration he wants (`controlBrakingForceIncrease`).
    fn brake_harder(&mut self, scene: &mut Scene<'_, '_>, resultant: f64, slips_back: bool) {
        let (gravity, wanted) = (self.train.gravity, self.speeds.acceleration);
        let handle = self.braking.handle;
        let falls_short = resultant < gravity - 0.1
            && self.train.acceleration > resultant + self.brake_increase_margin(scene);
        // on a descent a heavy train needs its brake at once: the gradient doesn't help
        let may = self.timers.brake < 0.0 || wanted < gravity - 0.5 || handle <= 0.0;
        if (falls_short || slips_back) && may {
            let delay = self.brake_delay(scene, true);
            let pause = (3.0 + 0.5 * (delay - 3.0)) * 0.5;
            self.cue(scene, Hint::BrakeMore, pause as f32);
            return;
        }
        let shortfall = self.braking.shortfall;
        let first = self.braking.table.first[0];
        if self.braking.system == BrakeSystem::Pneumatic
            && wanted < 0.0
            && handle > 0.0
            && shortfall.value > 0.02
            && shortfall.growth >= 2
            && self.timers.brake_held > self.response_horizon(scene, 1.0, first)
        {
            // a small step now rather than a deep one once it is far behind
            self.cue(scene, Hint::BrakeMore, 0.0);
            self.braking.shortfall.growth = 0;
        }
    }

    /// The train slows down more than he wants (`controlBrakingForceDecrease`).
    fn brake_softer(&mut self, scene: &mut Scene<'_, '_>, resultant: f64) {
        if self.keeps_brake(scene) {
            return;
        }
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let brakes = &own.state.air.brakes;
        let applied = brakes.levers.handle_smooth > brakes.handle.position(HandlePosition::Running) + 0.2;
        let stands = own.speed() < NO_MOVEMENT;
        let asks_none = self.speeds.acceleration >= NO_ACCELERATION;
        let too_much = resultant - self.braking.table.quarter[0] * 0.51 - self.train.acceleration > 0.05;
        // a person who stands with the train not charged keeps the brake of the locomotive on
        let waits = self.person && release_waits(self.train.charged, stands, applied);
        if (resultant < self.train.gravity - 0.05 || asks_none)
            && too_much
            && self.assignment.list.current() != Orders::DISCONNECT
            && self.speeds.desired > 0.0
            && !waits
        {
            let pause = self.brake_delay(scene, false) / 3.0 * 0.5;
            self.cue(scene, Hint::BrakeLess, pause as f32);
        }
    }

    /// Uphill the brake of the locomotive acts at once, and that of a long train in many seconds: it goes on as the train comes to a
    /// stand, or rolls back (`controlUphillIndependentBrake`).
    fn brake_locomotive_uphill(&mut self, scene: &mut Scene<'_, '_>, speed: f64) {
        let free = scene.body(self.vehicle).is_some_and(|own| {
            own.definition.fiz.brakes.local != LocalBrakeKind::Manual
                && own.state.air.brakes.levers.independent < 1.0
        });
        if !free {
            return;
        }
        let gravity = self.train.gravity;
        let slow = speed.abs();
        let left = self.speeds.distance - uphill_stopping_distance(slow, gravity);
        // not one which is short of where it stops, and is to pull up
        let stops = self.holds_stop_uphill(scene)
            && slow < 3.0
            && self.speeds.desired <= slow + 0.5
            && left <= self.stopping_margin();
        let rolls_back = self.braking.system == BrakeSystem::Pneumatic
            && gravity < UPHILL_GRAVITY
            && speed < ROLLS_BACK
            && self.speeds.acceleration <= 0.0;
        if stops || rolls_back {
            self.cue(scene, Hint::IndependentBrakeApply, 0.0);
        }
    }

    /// The brakes of a train which has stopped (`releaseBrakesAfterStop`): on the flat it stands on its locomotive.
    fn release_after_stop(&mut self, scene: &mut Scene<'_, '_>) {
        let stands = scene
            .body(self.vehicle)
            .is_some_and(|own| own.speed() < NO_MOVEMENT);
        if !stands || !(self.speeds.desired == 0.0 || self.speeds.acceleration <= NO_ACCELERATION) {
            return;
        }
        let orders = self.assignment.list.current();
        let coupling = Orders::DISCONNECT.with(Orders::CONNECT);
        if !orders.any(coupling.with(Orders::CHANGE_DIRECTION)) && self.train.gravity.abs() < 0.01 {
            self.hold_by_independent_brake(scene);
        }
        if orders.any(Orders::CHANGE_DIRECTION) {
            // a person isn't asked to brake in the cab he is about to leave
            self.cue(scene, Hint::IndependentBrakeRelease, 0.0);
        }
    }

    /// The train brake off and that of the locomotive on (`apply_independent_brake_only`).
    pub(crate) fn hold_by_independent_brake(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        if own.definition.fiz.brakes.local == LocalBrakeKind::Manual {
            return;
        }
        let brakes = &own.state.air.brakes;
        let running = brakes.handle.position(HandlePosition::Running);
        let runs = (brakes.levers.handle_smooth - running).abs() <= 0.2;
        // with the holding brake at work there is no need for it
        let hint = if !own.state.controllers.shunt_mode && runs {
            Hint::IndependentBrakeApply
        } else {
            Hint::TrainBrakeRelease
        };
        self.cue(scene, hint, 0.0);
    }
}
