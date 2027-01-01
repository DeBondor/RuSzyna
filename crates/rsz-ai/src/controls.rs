// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/controls.cpp (IncBrake, DecBrake, LapBrake, ZeroLocalBrake, IncBrakeEIM, DecBrakeEIM, BrakeLevelSet, BrakeLevelAdd)
//! The hands on the brakes. The controllers of the drive are in [`crate::throttle`], the levers which work by the time they are held
//! in [`crate::timed_levers`].

use rsz_brakes::{BrakeSystem, HandleKind, HandlePosition, OperatingModes};
use rsz_core::End;
use rsz_physics::VehicleCommand as C;
use rsz_physics::air::controls::ep_brake_control_powered;
use rsz_physics::controllers::positions;
use rsz_physics::types::INDEPENDENT_BRAKE_STEPS;
use rsz_vehicle_def::fiz::{self, Couplings, EimController, EngineKind, LocalBrakeKind, TrainKind};

use crate::brake_charge;
use crate::driver::Driver;
use crate::light_engine_brake::{Neighbour, is_independent, stays_light, train_brake_acts};
use crate::math::lerp;
use crate::orders::Orders;
use crate::scene::{Body, Scene};
use crate::state::NO_MOVEMENT;
use crate::universal_positions;

/// The positions of the train brake as he counts them, whatever valve there is: cut off, filling, running, and the last one
/// (`gbh_NP`, `gbh_FS`, `gbh_RP`, `gbh_MAX`).
pub(crate) const CUT_OFF: f64 = -2.0;
/// Fills the pipe at a high pressure.
pub(crate) const FILLING: f64 = -1.0;
/// Running: the brakes are off.
pub(crate) const RUNNING: f64 = 0.0;
/// The last position.
pub(crate) const LAST: f64 = 6.0;

/// The deceleration which stands for no limit of it given \[m/s2\].
const NO_LIMIT: f64 = 9.81;
/// The working pressure the brakes are reckoned with \[bar\].
const WORKING_PRESSURE: f64 = 5.0;

impl Driver {
    /// Moves the handle of the train brake to a position (`BrakeLevelSet`). The only way to do it.
    pub(crate) fn brake_level_set(&mut self, position: f64) {
        if self.braking.handle != position {
            self.braking.handle = position.clamp(CUT_OFF, LAST);
            self.timers.brake_held = 0.0;
        }
    }

    /// Moves it by so much (`BrakeLevelAdd`). Returns whether it can go on.
    pub(crate) fn brake_level_add(&mut self, change: f64) -> bool {
        self.brake_level_set(self.braking.handle + change);
        if change > 0.0 {
            self.braking.handle < LAST
        } else {
            self.braking.handle > -1.0
        }
    }

    /// The brake he works: the air brake where he forces it.
    fn brake_worked(&self) -> fiz::BrakeSystem {
        if self.braking.system == fiz::BrakeSystem::ElectroPneumatic && self.braking.force_air {
            fiz::BrakeSystem::Pneumatic
        } else {
            self.braking.system
        }
    }

    /// The number of steps of a lever for the acceleration he wants.
    fn lever_steps(&self) -> i32 {
        1 + (0.5 + self.speeds.acceleration.abs()).floor() as i32
    }

    /// How far the deceleration may fall short of what he wants before he brakes harder \[m/s2\] (`brake_increase_margin`): on the
    /// way to a lower speed half as much, for an air brake answers late.
    pub(crate) fn brake_increase_margin(&self, scene: &Scene<'_, '_>) -> f64 {
        let quarter = self.braking.table.quarter[0];
        let next = self.speeds.next;
        if self.braking.system == fiz::BrakeSystem::Pneumatic
            && next > 0.0
            && next < self.directional_speed(scene)
        {
            0.5 * quarter
        } else {
            quarter
        }
    }

    /// The pressure lacking in the control reservoirs of the train, as positions of the handle (`increase_train_brake`).
    fn brake_correction(&self, scene: &Scene<'_, '_>) -> f64 {
        let mut correction = 0.0_f32;
        for body in scene
            .from_head(self.train.ends[End::Front])
            .into_iter()
            .filter_map(|id| scene.body(id))
            .filter(|body| !crate::brake_setting::is_cut_out(body))
        {
            let control = body.state.air.brakes.distributor.control_pressure();
            let lack = control.min(WORKING_PRESSURE) - WORKING_PRESSURE;
            correction = (f64::from(correction) - lack * body.state.body.mass.total) as f32;
        }
        correction = (f64::from(correction) / self.train.mass * 2.5) as f32;
        if let Some(own) = scene.body(self.vehicle)
            && own.definition.brakes.handle == HandleKind::FV4a
        {
            let pressure = own.state.air.brakes.handle.control_pressure();
            correction = (f64::from(correction) + pressure * 0.2) as f32;
        }
        f64::from(correction)
    }

    /// The train brake a step further, by what the table of the brake says of the deceleration he wants (`increase_train_brake`).
    fn increase_train_brake(&mut self, scene: &Scene<'_, '_>) -> bool {
        let (first, quarter) = (self.braking.table.first[0], self.braking.table.quarter[0]);
        let handle = self.braking.handle;
        let missing = -self.speeds.acceleration * self.brake_factor(scene)
            - (first + 4.0 * (handle - 1.0 - self.brake_correction(scene)) * quarter);
        let step = self.braking.level_step;
        if missing > self.brake_increase_margin(scene) {
            if handle < 0.1 {
                let more = self.brake_level_add(self.braking.initial_level);
                if self.is_dmu(scene) && self.speeds.next == 0.0 && self.braking.distance < 200.0 {
                    // against its engine, which still pushes
                    let far = self.braking.distance / self.speeds.distance < 0.8;
                    self.brake_level_add(if far { 0.5 } else { 1.0 });
                }
                return more;
            }
            let more = self.brake_level_add(step);
            if missing > 2.0 * quarter && self.braking.handle + step <= 5.0 {
                self.brake_level_add(step);
            }
            return more;
        }
        let held = self.timers.brake_held;
        let falls_behind =
            || self.braking.shortfall.value > 0.02 && held > self.response_horizon(scene, 1.0, first);
        if handle > 0.0
            && self.speeds.acceleration < 0.0
            && (held > self.brake_delay(scene, true) || falls_behind())
        {
            // the table says it is enough, but the brake had its time and the train doesn't slow down as asked: he believes the
            // train
            return self.brake_level_add(step);
        }
        false
    }

    /// Whether he brakes the train as a light engine, with the independent brake (`brakesAsLightEngine`).
    pub(crate) fn brakes_as_light_engine(&self, scene: &Scene<'_, '_>) -> bool {
        let Some(own) = scene.body(self.vehicle) else {
            return true;
        };
        if matches!(own.definition.train_kind(), TrainKind::Et41 | TrainKind::Et42) {
            // one of two sections, with something behind the other
            let more = |end: End| {
                let coupler = &own.state.couplers[end];
                let next = coupler.coupled.and_then(|coupled| scene.body(coupled.vehicle));
                coupler.couplings.has(Couplings::PERMANENT)
                    && next.is_some_and(|next| next.state.couplers[end].coupled.is_some())
            };
            return !more(End::Rear) && !more(End::Front);
        }
        if self.is_dmu(scene) {
            return false;
        }
        let too_fast = own.speed() - self.speeds.desired >= self.margins.over + self.margins.under;
        if self.assignment.list.current().any(Orders::LOOSE_SHUNT) && !too_fast {
            return true;
        }
        let ends = &self.train.ends;
        if ends[End::Front] == ends[End::Rear] {
            return true;
        }
        let working = own
            .state
            .air
            .brakes
            .handle
            .running_pressure()
            .min(WORKING_PRESSURE);
        let mut acts = true;
        for body in scene
            .from_head(ends[End::Front])
            .into_iter()
            .filter_map(|id| scene.body(id))
        {
            let light = |end: End| {
                let coupler = &body.state.couplers[end];
                let next = coupler.coupled.and_then(|coupled| scene.body(coupled.vehicle));
                stays_light(&Neighbour {
                    present: next.is_some(),
                    control: coupler.couplings.has(Couplings::CONTROL),
                    powered: next.is_some_and(|next| next.definition.power() > 1.0),
                })
            };
            if !light(End::Front) || !light(End::Rear) {
                return false;
            }
            acts = acts && acts_on(&body, working);
        }
        is_independent(
            own.definition.engine() == EngineKind::ElectricInductionMotor,
            acts,
        )
    }

    /// More of the brake; whether there was more (`IncBrake`).
    pub(crate) fn inc_brake(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        match self.brake_worked() {
            fiz::BrakeSystem::Individual => {
                let speed = self.lever_steps();
                let manual = scene
                    .body(self.vehicle)
                    .is_some_and(|own| own.definition.fiz.brakes.local == LocalBrakeKind::Manual);
                let command = if manual {
                    C::IncManualBrakeLevel { speed }
                } else {
                    C::IncLocalBrakeLevel { speed: speed as f32 }
                };
                scene.command(self.vehicle, command)
            }
            fiz::BrakeSystem::Pneumatic => self.inc_air_brake(scene),
            fiz::BrakeSystem::ElectroPneumatic => self.inc_ep_brake(scene),
        }
    }

    fn inc_air_brake(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        let Some(own) = scene.body(self.vehicle) else {
            return false;
        };
        if own.definition.brakes.system != BrakeSystem::Pneumatic {
            let mut mode = own.state.air.brakes.operating_mode.bits();
            while mode > OperatingModes::PN.bits() {
                mode >>= 1;
            }
            if let Some(mode) = OperatingModes::from_bits(mode) {
                scene.command(self.vehicle, C::SetBrakeOperatingMode { mode });
            }
        }
        let more = if self.brakes_as_light_engine(scene) && !self.braking.force_air {
            let one_lever = scene
                .body(self.controlling)
                .is_some_and(|motors| motors.definition.fiz.control.eim_controller != EimController::Direct);
            if one_lever {
                self.inc_brake_eim(scene)
            } else {
                let speed = self.lever_steps() as f32;
                scene.command(self.vehicle, C::IncLocalBrakeLevel { speed })
            }
        } else if self.braking.handle + 1.0 == LAST {
            // the last one is the emergency brake
            self.speeds.acceleration < -1.5 && self.brake_level_add(1.0)
        } else {
            self.increase_train_brake(scene)
        };
        let released = scene
            .body(self.vehicle)
            .is_some_and(|own| own.state.air.brakes.distributor.base().releaser());
        if self.braking.handle > 0.0 && released {
            scene.command(self.vehicle, C::BrakeReleaser { on: false });
        }
        more
    }

    /// Where the handle of an electropneumatic brake worked by its angle stands for the deceleration he wants.
    fn ep_position(&self, own: &Body<'_>) -> f64 {
        let brakes = &own.state.air.brakes;
        let table = &self.braking.table;
        let most = f64::min(
            table.first[0] + 12.0 * table.quarter[0],
            own.definition.fiz.brakes.blending.max_deceleration,
        );
        let factor = own.definition.fiz.control.ai.local_brake_factor;
        let share = (-self.speeds.acceleration / most * factor).clamp(0.0, 1.0);
        lerp(
            brakes.handle.position(HandlePosition::EpRelease),
            brakes.handle.position(HandlePosition::EpBrake),
            share,
        )
    }

    /// Moves the driver's valve; whether it moved.
    fn move_valve(&self, scene: &mut Scene<'_, '_>, position: f64) -> bool {
        let look = |scene: &Scene<'_, '_>| {
            scene
                .body(self.vehicle)
                .map(|own| own.state.air.brakes.levers.handle_smooth)
        };
        let before = look(scene);
        scene.command(self.vehicle, C::BrakeLevelSet { position });
        look(scene) != before
    }

    fn inc_ep_brake(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        let Some(own) = scene.body(self.vehicle) else {
            return false;
        };
        // the highest mode there is
        let available = own.definition.brakes.available_modes.bits();
        let mut mode = own.state.air.brakes.operating_mode.bits();
        while mode != 0 && u32::from(mode) << 1 <= u32::from(available) {
            mode <<= 1;
        }
        if let Some(mode) = OperatingModes::from_bits(mode) {
            scene.command(self.vehicle, C::SetBrakeOperatingMode { mode });
        }
        let Some(own) = scene.body(self.vehicle) else {
            return false;
        };
        let brakes = &own.state.air.brakes;
        let at = |position| brakes.handle.position(position);
        if own.definition.engine() == EngineKind::ElectricInductionMotor {
            if own.definition.brakes.handle != HandleKind::MHZ_EN57 {
                return self.inc_brake_eim(scene);
            }
            return f64::from(brakes.levers.handle) < at(HandlePosition::FullService)
                && scene.command(self.vehicle, C::BrakeLevelAdd { delta: 1.0 });
        }
        if !brakes.handle.base().timed_ep {
            let position = self.ep_position(&own);
            return self.move_valve(scene, position);
        }
        let brake = at(HandlePosition::EpBrake);
        let by_button = at(HandlePosition::EpRelease) - at(HandlePosition::EpHold) < 0.1;
        if brakes.levers.handle_smooth != brake {
            scene.command(self.vehicle, C::BrakeLevelSet { position: brake });
            if by_button {
                scene.command(self.vehicle, C::SwitchEpBrake { on: true });
            }
            return true;
        }
        if by_button && brakes.ep_force <= 0.0 && ep_brake_control_powered(own.state) {
            // it dropped out with its supply, as by the fuse in the brake test
            scene.command(self.vehicle, C::SwitchEpBrake { on: true });
            return scene
                .body(self.vehicle)
                .is_some_and(|own| own.state.air.brakes.ep_force > 0.0);
        }
        false
    }

    /// The position of the independent brake; whether it is another one.
    fn set_independent(&self, scene: &mut Scene<'_, '_>, position: f64) -> bool {
        scene.command(self.vehicle, C::SetIndependentPosition { position })
    }

    /// The controller of his vehicle to a position if it is over it, or under it; whether it was.
    fn controller_down_to(&self, scene: &mut Scene<'_, '_>, position: i32) -> bool {
        let main = scene
            .body(self.vehicle)
            .map_or(0, |own| own.state.controllers.main);
        main > position && {
            scene.command(self.vehicle, C::SetMainCtrlPos { position });
            true
        }
    }

    fn controller_up_to(&self, scene: &mut Scene<'_, '_>, position: i32) -> bool {
        let main = scene
            .body(self.vehicle)
            .map_or(0, |own| own.state.controllers.main);
        // one past the last one is refused, and would be tried for ever
        main < position && scene.command(self.vehicle, C::SetMainCtrlPos { position })
    }

    /// More of the brake of a vehicle with one lever (`IncBrakeEIM`).
    pub(crate) fn inc_brake_eim(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        let Some(own) = scene.body(self.vehicle) else {
            return false;
        };
        let control = &own.definition.fiz.control;
        match control.eim_controller {
            EimController::Direct => {
                if own.definition.fiz.brakes.blending.max_deceleration == NO_LIMIT {
                    return scene.command(self.vehicle, C::IncLocalBrakeLevel { speed: 1.0 });
                }
                let last = if control.eim_emergency { 0.9 } else { 1.0 };
                let share = self.speeds.acceleration / self.braking.blended_deceleration;
                let least = -2.2 * share - 1.0;
                let hinted = -control.ai.local_brake_factor * share;
                self.set_independent(scene, last * least.max(hinted).clamp(0.0, 1.0))
            }
            EimController::Pace => self.controller_down_to(scene, 0),
            EimController::Elf => {
                let brake = 1 + positions::emergency_positions(own.definition);
                self.controller_down_to(scene, brake)
            }
            EimController::List if control.universal.integrated_local_brake => {
                let brake = universal_positions::full_brake(own.definition);
                self.controller_down_to(scene, brake)
            }
            EimController::List => scene.command(self.vehicle, C::IncLocalBrakeLevel { speed: 1.0 }),
        }
    }

    /// Less of the brake; whether there was any (`DecBrake`).
    pub(crate) fn dec_brake(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        match self.brake_worked() {
            fiz::BrakeSystem::Individual => {
                let speed = self.lever_steps();
                let manual = scene
                    .body(self.vehicle)
                    .is_some_and(|own| own.definition.fiz.brakes.local == LocalBrakeKind::Manual);
                let command = if manual {
                    C::DecManualBrakeLevel { speed }
                } else {
                    C::DecLocalBrakeLevel { speed: speed as f32 }
                };
                scene.command(self.vehicle, command)
            }
            fiz::BrakeSystem::Pneumatic => self.dec_air_brake(scene),
            fiz::BrakeSystem::ElectroPneumatic => {
                self.dec_ep_brake(scene) || scene.command(self.vehicle, C::DecLocalBrakeLevel { speed: 2.0 })
            }
        }
    }

    fn dec_air_brake(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        let (first, quarter) = (self.braking.table.first[0], self.braking.table.quarter[0]);
        let handle = self.braking.handle;
        let mut missing = -1.0;
        if first != 0.0 || quarter != 0.0 {
            // a brake applied at all gives at least its first stage
            let first_stage = if self.is_dmu(scene) { 0.25 } else { 1.0 };
            missing = -self.speeds.acceleration * self.brake_factor(scene)
                - (first + 4.0 * (handle - first_stage).max(0.0) * quarter);
        }
        if self.braking.uphill.phase == crate::uphill_start::Phase::Holding {
            // the train brake holds the train until the power does
            return false;
        }
        if handle > 0.0 && self.holds_stop_uphill(scene) {
            // released now it couldn't be applied again before the train stands
            return false;
        }
        let stands = scene
            .body(self.vehicle)
            .is_some_and(|own| own.speed() < NO_MOVEMENT);
        let charged = self.train.charged;
        if brake_charge::holds_application(self.braking.charge_hold, charged, stands, handle) {
            return false;
        }
        let mut more = false;
        if missing < 0.0 && handle > 0.0 {
            more = self.brake_level_add(-0.25);
            if self.braking.handle < 0.74 {
                self.brake_level_set(RUNNING);
            }
        }
        if more || (!charged && stands) {
            // the brake of the locomotive holds the train until its brakes are charged
            return more;
        }
        scene.command(self.vehicle, C::DecLocalBrakeLevel { speed: 2.0 }) || self.dec_brake_eim(scene)
    }

    fn dec_ep_brake(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        let Some(own) = scene.body(self.vehicle) else {
            return false;
        };
        let brakes = &own.state.air.brakes;
        let at = |position| brakes.handle.position(position);
        if own.definition.engine() == EngineKind::ElectricInductionMotor {
            if own.definition.brakes.handle != HandleKind::MHZ_EN57 {
                return self.dec_brake_eim(scene);
            }
            return f64::from(brakes.levers.handle) > at(HandlePosition::Running)
                && scene.command(self.vehicle, C::BrakeLevelAdd { delta: -1.0 });
        }
        if !brakes.handle.base().timed_ep {
            let position = self.ep_position(&own);
            return self.move_valve(scene, position);
        }
        let release = at(HandlePosition::EpRelease);
        let by_button = release - at(HandlePosition::EpHold) < 0.1;
        let moves = brakes.levers.handle_smooth != release;
        if moves {
            scene.command(self.vehicle, C::BrakeLevelSet { position: release });
        }
        // the original presses the button for the brake here, and not the one to release it
        moves || (by_button && scene.command(self.vehicle, C::SwitchEpBrake { on: true }))
    }

    /// Less of the brake of a vehicle with one lever (`DecBrakeEIM`).
    pub(crate) fn dec_brake_eim(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        let Some(own) = scene.body(self.vehicle) else {
            return false;
        };
        let control = &own.definition.fiz.control;
        match control.eim_controller {
            EimController::Direct => {
                let most = own.definition.fiz.brakes.blending.max_deceleration;
                if most == NO_LIMIT {
                    return scene.command(self.vehicle, C::DecLocalBrakeLevel { speed: 1.0 });
                }
                let wanted = if own.speed() > NO_MOVEMENT {
                    self.speeds.acceleration
                } else {
                    self.speeds.acceleration.max(0.0)
                };
                let position = (-control.ai.local_brake_factor * wanted / most).clamp(0.0, 1.0);
                self.set_independent(scene, position)
            }
            EimController::Pace => self.controller_up_to(scene, 2),
            EimController::Elf => {
                let neutral = positions::no_power(own.definition);
                self.controller_up_to(scene, neutral)
            }
            EimController::List => {
                let neutral = control.max_direction_change_position;
                self.controller_up_to(scene, neutral)
            }
        }
    }

    /// The electropneumatic brake holds (`LapBrake`).
    pub(crate) fn lap_brake(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let handle = &own.state.air.brakes.handle;
        if !handle.base().timed_ep {
            return;
        }
        let hold = handle.position(HandlePosition::EpHold);
        let command = if handle.position(HandlePosition::EpRelease) - hold < 0.1 {
            C::SwitchEpBrake { on: false }
        } else {
            C::BrakeLevelSet { position: hold }
        };
        scene.command(self.vehicle, command);
    }

    /// The independent brake off (`ZeroLocalBrake`).
    pub(crate) fn zero_local_brake(&mut self, scene: &mut Scene<'_, '_>) {
        let integrated = scene
            .body(self.vehicle)
            .is_some_and(|own| own.definition.fiz.control.universal.integrated_local_brake);
        if integrated {
            while self.dec_brake_eim(scene) {}
        } else {
            let speed = INDEPENDENT_BRAKE_STEPS as f32;
            scene.command(self.vehicle, C::DecLocalBrakeLevel { speed });
        }
    }
}

/// Whether the train brake acts on a vehicle; one whose brake is cut out doesn't count (`trainBrakeActs`).
fn acts_on(body: &Body<'_>, working: f64) -> bool {
    let distributor = &body.state.air.brakes.distributor;
    !Driver::has_working_train_brake(body)
        || train_brake_acts(
            &crate::light_engine_brake::Distributor {
                reservoir: distributor.control_pressure(),
                control: distributor.has_control_reservoir(),
                applied: distributor.base().status.contains(rsz_brakes::BrakeStatus::HOLD),
            },
            working,
        )
}
