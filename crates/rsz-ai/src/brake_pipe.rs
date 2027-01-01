// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/force.cpp (secure_standing_train, locomotive_brake_force, control_releaser, control_main_pipe, update_brake_charging, is_departure_blocked, consist_max_crp, is_brake_charging_done)
//! The brake pipe: filled before a start, unlocked, overcharged for brakes which don't let go, and the releaser.

use rsz_brakes::{HandleKind, UniversalButtons};
use rsz_core::{End, VehicleId};
use rsz_physics::body::braking::force_at_pressure;
use rsz_vehicle_def::fiz::{BrakeSystem, LocalBrakeKind};

use crate::brake_charge;
use crate::brake_releaser::{Situation, decide};
use crate::controls::{FILLING, RUNNING};
use crate::driver::Driver;
use crate::hints::Hint;
use crate::orders::Orders;
use crate::scene::Scene;
use crate::state::{NO_MOVEMENT, least_speed};
use crate::uphill_start::TOP_UP_POSITION;

/// A vehicle whose pipe is over this for [`OVERCHARGE_TIME`] has enough \[bar\] (`FSOverchargePipePress`).
const OVERCHARGED: f64 = 5.2;
const OVERCHARGE_TIME: f64 = 2.0;
/// So much over the working pressure no control reservoir may get \[bar\] (`FSOverchargeCRP`).
const OVERCHARGED_CONTROL: f64 = 0.05;
/// The filling position is held no longer than this \[s\] (`FSMaxTime`).
const LONGEST_FILLING: f64 = 10.0;
/// A train which can't set off for its brakes for so long gets its pipe filled \[s\] (`DepartBlockedFSDelay`).
const BLOCKED_DELAY: f64 = 10.0;

/// The valves which can fill the pipe at a high pressure.
fn fills_fast(handle: HandleKind) -> bool {
    matches!(
        handle,
        HandleKind::FV4a | HandleKind::MHZ_6P | HandleKind::MHZ_K5P | HandleKind::MHZ_K8P | HandleKind::M394
    )
}

impl Driver {
    /// A standing train is prepared as a driver does it (`secure_standing_train`): the brake of the locomotive first, then the pipe
    /// is filled. Where that doesn't hold the train alone, the train brake is applied lightly, so that the reservoirs charge with
    /// the train held.
    pub(crate) fn secure_standing_train(&mut self, scene: &mut Scene<'_, '_>) {
        if self.braking.system != BrakeSystem::Pneumatic {
            self.cue(scene, Hint::TrainBrakeRelease, 0.0);
            return;
        }
        // one which has run has its reservoirs charged
        if !self.braking.has_run {
            self.braking.charge_before_start = true;
        }
        let manual = scene
            .body(self.vehicle)
            .is_some_and(|own| own.definition.fiz.brakes.local == LocalBrakeKind::Manual);
        if !manual {
            self.cue(scene, Hint::IndependentBrakeApply, 0.0);
        }
        let grade = self.train.mass * self.train.gravity;
        if !brake_charge::locomotive_brake_holds(self.locomotive_brake_force(scene), grade) {
            // not over an application already there, but for the emergency one and an empty pipe, which don't charge
            if !self.person && !(1.0..=TOP_UP_POSITION).contains(&self.braking.handle) {
                self.brake_level_set(1.0);
            }
            self.braking.charge_hold = true;
            return;
        }
        self.braking.charge_hold = false;
        self.cue(scene, Hint::TrainBrakeRelease, 0.0);
    }

    /// What the independent brake of his vehicle gives at the most \[N\]: it acts on no other.
    fn locomotive_brake_force(&self, scene: &Scene<'_, '_>) -> f64 {
        let Some(own) = scene.body(self.vehicle) else {
            return 0.0;
        };
        let brakes = &own.definition.fiz.brakes;
        let pressure = brakes.max_cylinder_pressure.local;
        if brakes.local == LocalBrakeKind::Manual || pressure <= 0.0 {
            return 0.0;
        }
        let blocks = force_at_pressure(own.definition, own.state, pressure, 0.0);
        brake_charge::locomotive_brake_force(blocks, own.state.body.mass.weight)
    }

    /// The releaser of his locomotive (`control_releaser`).
    pub(crate) fn control_releaser(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        if own.speed() < 1.0 && self.timers.action < 0.0 {
            // a person may be about to take his place
            return;
        }
        let units = self.is_dmu(scene) || self.is_emu(scene);
        let has_releaser = !units && fills_fast(own.definition.brakes.handle);
        if self.braking.system != BrakeSystem::Pneumatic || !has_releaser {
            return;
        }
        let brakes = &own.state.air.brakes;
        let unlock = self.pipe_unlock_position(scene);
        let pressing = self.flags.press;
        let state = Situation {
            acceleration: self.speeds.acceleration,
            pipe_pressure: own.state.air.brake_pipe.pressure,
            cylinder_pressure: brakes.cylinder_pressure,
            control_pressure: brakes.distributor.control_pressure(),
            speed: own.speed(),
            uphill_start: self.braking.uphill.is_active(),
            pressing,
            compressing_buffers: pressing
                && self.assignment.list.current().any(Orders::DISCONNECT)
                && self.assignment.keep_vehicles.is_some()
                && self.assignment.direction == self.assignment.wanted_direction,
            // a handle which has to be moved to unlock the pipe stays where it holds the train
            charging_standing: self.braking.charge_before_start
                && own.speed() < NO_MOVEMENT
                && (unlock.is_none() || self.braking.handle <= RUNNING),
        };
        let pulled = brakes.distributor.base().releaser();
        let wanted = decide(&state);
        // the brake of the locomotive stays on with that of the train
        let actuate = wanted.actuate && !self.keeps_brake(scene);
        let mut in_place = true;
        if let Some(position) = unlock.filter(|_| wanted.fill_pipe) {
            self.cue(scene, Hint::TrainBrakeUnlockPipe, 0.0);
            in_place = self.braking.handle == position;
        }
        if actuate {
            // some work only with the controller at 0
            self.cue(scene, Hint::ControllerToZero, 0.0);
            if !pulled && in_place {
                self.cue(scene, Hint::ReleaserOn, 0.0);
            }
        } else if pulled {
            self.cue(scene, Hint::ReleaserOff, 0.0);
        }
    }

    /// The lock of the brake pipe, and its filling at a high pressure (`control_main_pipe`).
    pub(crate) fn control_main_pipe(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let brakes = &own.state.air.brakes;
        let stands = own.speed() < NO_MOVEMENT;
        let unlock = UniversalButtons::UNLOCK_PIPE.bits();
        if !brakes.pipe_lock.locked {
            self.braking.buttons &= !unlock;
        } else if self.speeds.acceleration > -0.03 || (self.braking.charge_before_start && stands) {
            self.braking.buttons |= unlock;
        }
        if self.braking.system != BrakeSystem::Pneumatic || !fills_fast(own.definition.brakes.handle) {
            return;
        }
        let reservoir = own.state.air.supply.main_reservoir_pressure;
        let pipe = brakes.equivalent_pipe_pressure;
        let speed = own.speed();
        let speeds = &self.speeds;
        let blocked = self
            .braking
            .blocked_since
            .is_some_and(|since| self.timers.elapsed - since > BLOCKED_DELAY);
        if (self.flags.oerlikons || self.train.cargo || blocked)
            && self.braking.handle == RUNNING
            && self.train.acceleration < 0.03
            && speeds.acceleration > -0.03
            && speeds.desired - speed > 2.0
            && self.train.brake_pressure > 0.35
            // not at the risk of overcharging it, nor without air in the reservoir, nor again so soon, nor before braking
            && (pipe < 4.5 || blocked)
            && reservoir >= 7.5
            // nor with no compressor to give the air back
            && self.power.engine_active
            && self.braking.filling_pause >= 0.0
            && (speeds.distance > 100.0 || least_speed(speed, speeds.next) >= speed)
        {
            self.brake_level_set(FILLING);
            self.braking.filling_pause = -(f64::from(self.train.vehicles) * 3.0).clamp(30.0, 90.0);
        }
        let vehicles = scene.from_head(self.train.ends[End::Front]);
        self.update_filling(scene, &vehicles);
        let full = if self.train.brake_pressure < 0.25 {
            5.1
        } else {
            5.2
        };
        let handle = self.braking.handle;
        // one on the move keeps its brake with little in the reservoir too: let go each time, it never got past the first step
        let ends = (reservoir < 5.0 && (handle < RUNNING || stands))
            || (handle < RUNNING
                && (pipe > full || self.is_filling_done(scene, &vehicles))
                && !self.holds_unlocking(scene));
        let (hold, charged) = (self.braking.charge_hold, self.train.charged);
        if ends && !brake_charge::holds_application(hold, charged, stands, handle) {
            self.cue(scene, Hint::TrainBrakeRelease, 0.0);
        }
    }

    /// The handle he fills the pipe with has yet to unlock it (`holds_handle_unlocking_pipe`).
    fn holds_unlocking(&self, scene: &Scene<'_, '_>) -> bool {
        scene.body(self.vehicle).is_some_and(|own| {
            let brakes = &own.definition.fiz.brakes;
            let unlock = UniversalButtons::UNLOCK_PIPE.bits();
            let button = brakes
                .universal_buttons
                .iter()
                .any(|action| action.cast_unsigned() & unlock != 0);
            let (locked, position) = (
                own.state.air.brakes.pipe_lock.locked,
                brakes.pipe_lock.unlock_position,
            );
            brake_charge::holds_unlocking(locked, button, self.braking.handle, position, RUNNING)
        })
    }

    /// Since when he fills the pipe, and which vehicles have too much (`update_brake_charging`).
    fn update_filling(&mut self, scene: &Scene<'_, '_>, vehicles: &[VehicleId]) {
        let braking = &mut self.braking;
        if (braking.handle - FILLING).abs() >= 0.5 {
            braking.filling_since = None;
            braking.overcharged_since.clear();
            return;
        }
        let now = self.timers.elapsed;
        braking.filling_since.get_or_insert(now);
        for id in vehicles {
            let over = *id != self.vehicle
                && scene
                    .body(*id)
                    .is_some_and(|body| body.state.air.brake_pipe.pressure > OVERCHARGED);
            if over {
                braking.overcharged_since.entry(*id).or_insert(now);
            } else {
                braking.overcharged_since.remove(id);
            }
        }
    }

    /// Whether the pipe has had enough (`is_brake_charging_done`).
    fn is_filling_done(&self, scene: &Scene<'_, '_>, vehicles: &[VehicleId]) -> bool {
        let braking = &self.braking;
        let Some((since, own)) = braking.filling_since.zip(scene.body(self.vehicle)) else {
            return false;
        };
        let now = self.timers.elapsed;
        let control = vehicles
            .iter()
            .filter_map(|id| scene.body(*id))
            .map(|body| body.state.air.brakes.distributor.control_pressure())
            .fold(0.0, f64::max);
        now - since > LONGEST_FILLING
            || control > own.state.individual.pipe_high_pressure + OVERCHARGED_CONTROL
            || braking
                .overcharged_since
                .values()
                .any(|since| now - since > OVERCHARGE_TIME)
    }
}
