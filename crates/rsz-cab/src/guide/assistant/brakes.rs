// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/engine.cpp (PrepareEngine), application/driverhints.cpp, physics/components/pneumatics.cpp (MainValveSupply)
//! The steps which release the brakes, with that of the locomotive holding the train meanwhile.

use rsz_brakes::{BrakeSubsystem, HandleKind, HandlePosition, UniversalButtons};
use rsz_core::{End, VehicleId};
use rsz_input::Command;
use rsz_vehicle_def::cab::Control;
use rsz_vehicle_def::fiz::{Couplings, LocalBrakeKind, TrainKind};

use super::Advice;
use crate::guide::{Obstacle, Step};
use crate::units;
use crate::work::Work;

/// So far from its position the handle of the brake still counts as on it.
const HANDLE_PLAY: f64 = 0.2;
/// Under this pressure of the brake pipe \[bar\] the valve of an older locomotive doesn't fill it.
const LOCKED_PIPE: f64 = 2.75;
/// The position of the handle a definition gives for the lock when it means none.
const NO_POSITION: f64 = -3.0;

/// The key which puts the handle of the brake where it runs: at 0 or nearly for all of the valves.
fn handle_command(running: f64) -> Command {
    if running < -0.5 {
        Command::TrainBrakeCharging
    } else {
        Command::TrainBrakeRelease
    }
}

impl Work<'_> {
    /// The position the handle releases the train at. That of a handle which brakes for as long as it is held doesn't stand where the
    /// others run: there it only keeps the pressure.
    fn running_position(&self) -> f64 {
        let is_timed = matches!(
            self.occupied_kind().brakes.handle,
            HandleKind::MHZ_K5P | HandleKind::MHZ_6P
        );
        if is_timed {
            0.0
        } else {
            self.occupied()
                .air
                .brakes
                .handle
                .position(HandlePosition::Running)
        }
    }

    /// What opens the brake pipe if it is locked: after the emergency brake it isn't filled before somebody wants that. The key has
    /// to be held until the pipe has its pressure again.
    fn pipe_key(&self) -> Option<(Command, Option<Control>)> {
        let (kind, state) = (self.occupied_kind(), self.occupied());
        let (brakes, config) = (&state.air.brakes, &kind.fiz.brakes);
        if brakes.pipe_lock.locked {
            let unlock = config.pipe_lock.unlock_position;
            if unlock > NO_POSITION {
                return Some((handle_command(unlock), Some(Control::BrakeCtrl)));
            }
            let buttons = [
                (Command::UniversalBrakeButton1, Control::UniversalBrake1Button),
                (Command::UniversalBrakeButton2, Control::UniversalBrake2Button),
                (Command::UniversalBrakeButton3, Control::UniversalBrake3Button),
            ];
            let opens = |actions: i32| actions.cast_unsigned() & UniversalButtons::UNLOCK_PIPE.bits() != 0;
            let button = buttons
                .into_iter()
                .zip(config.universal_buttons)
                .find(|(_, actions)| opens(*actions));
            return button.map(|((command, control), _)| (command, Some(control)));
        }
        let is_by_kind = kind.brakes.handle == HandleKind::FV4a
            && kind.brakes.subsystem == BrakeSubsystem::LSt
            && kind.train_kind() != TrainKind::Emu
            && state.air.brake_pipe.pressure < LOCKED_PIPE;
        is_by_kind.then_some((Command::IndependentBrakeBailOff, Some(Control::ReleaserButton)))
    }

    /// What keeps the brakes on.
    pub(super) fn brake_obstacles(&mut self) -> Vec<Obstacle> {
        let mut obstacles = self.traction_obstacles();
        obstacles.retain(|obstacle| {
            matches!(
                obstacle,
                Obstacle::BrakesOn
                    | Obstacle::ParkingBrake
                    | Obstacle::OtherVehicleBrakes
                    | Obstacle::VigilanceBrakes
                    | Obstacle::RadioStop
                    | Obstacle::BrakePipeLocked
            )
        });
        obstacles
    }

    pub(super) fn brakes(&mut self) -> Option<Advice> {
        let has_handle = self.occupied_kind().brakes.handle != HandleKind::NoHandle;
        let state = self.occupied();
        let brakes = &state.air.brakes;
        if brakes.alarm_chain {
            let controls = [Control::AlarmChain];
            return Some(self.press_first(Step::PutAlarmChainBack, &controls, Command::AlarmChainDisable));
        }
        if self.is_unit() && !brakes.ep_fuse {
            let controls = [Control::EpBrakeButton];
            return Some(self.press_first(Step::SwitchEpBrakeOn, &controls, Command::EpBrakeControlToggle));
        }
        // the brake of the locomotive holds the train while the others are released
        let has_local = self.occupied_kind().fiz.brakes.local == LocalBrakeKind::Pneumatic;
        let running = self.running_position();
        let is_braked = (has_handle && (brakes.levers.handle_smooth - running).abs() > HANDLE_PLAY)
            || brakes.spring.activate
            || brakes.levers.hand_brake > 0;
        let local = [Control::LocalBrake, Control::JointCtrl]
            .into_iter()
            .find(|control| self.is_present(*control));
        if has_local && !self.is_unit() && is_braked && brakes.levers.independent < 0.5 && local.is_some() {
            let key = Command::IndependentBrakeIncreaseFast;
            return Some(Advice::press(Step::ApplyLocomotiveBrake, key, local));
        }
        if has_handle {
            let control = Some(Control::BrakeCtrl).filter(|control| self.is_present(*control));
            let locked = self.pipe_key();
            let is_running = (brakes.levers.handle_smooth - running).abs() <= HANDLE_PLAY;
            // where the handle opens the lock, it is moved for that first
            if !is_running && !matches!(locked, Some((_, Some(Control::BrakeCtrl) | None))) {
                return Some(Advice::press(
                    Step::ReleaseTrainBrake,
                    handle_command(running),
                    control,
                ));
            }
            if let Some((key, control)) = locked {
                let control = control.filter(|control| self.is_present(*control));
                return Some(Advice::hold(Step::UnlockBrakePipe, key, control));
            }
        }
        if brakes.spring.activate {
            let controls = [Control::SpringBrakeOffButton, Control::SpringBrakeToggleButton];
            return Some(self.press_first(Step::ReleaseParkingBrake, &controls, Command::SpringBrakeDisable));
        }
        if brakes.levers.hand_brake > 0 {
            // its control is turned back with the right button
            let control = Some(Control::ManualBrake).filter(|control| self.is_present(*control));
            return Some(Advice::press(
                Step::ReleaseHandBrake,
                Command::ManualBrakeDecrease,
                control,
            ));
        }
        if let Some(other) = self.with_hand_brake() {
            return Some(Advice {
                beside: Some(other),
                ..Advice::press(Step::ReleaseOtherHandBrake, Command::ManualBrakeDecrease, None)
            });
        }
        let state = self.occupied();
        let pipe = state.air.brake_pipe.pressure;
        let full = state.individual.pipe_high_pressure;
        (has_handle && pipe < full - 0.5)
            .then(|| Advice::wait(Step::WaitForBrakes).because(self.brake_obstacles()))
    }

    /// The next vehicle of the train with its hand brake on.
    fn with_hand_brake(&self) -> Option<VehicleId> {
        let train = units::train(self.fleet, self.cab.vehicle, End::Front, Couplings::COUPLER);
        let others = train.into_iter().map(|member| member.vehicle);
        others.filter(|id| *id != self.cab.units.occupied).find(|id| {
            let vehicle = self.fleet.vehicle(*id);
            vehicle.is_some_and(|vehicle| vehicle.state.air.brakes.levers.hand_brake > 0)
        })
    }
}
