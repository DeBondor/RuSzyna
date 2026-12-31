// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/brakecommands.cpp, vehicle/cab/train.cpp (set_train_brake, set_train_brake_speed, zero_charging_train_brake)
//! The brakes: the valve of the train, the independent one, the hand brake, the alarm chain, the settings, the sand.

use rsz_brakes::{BrakeDelays, BrakeStatus, HandleKind, HandlePosition, OperatingModes};
use rsz_core::VehicleId;
use rsz_input::{Command as C, Phase};
use rsz_physics::VehicleCommand as V;
use rsz_physics::controllers::positions;
use rsz_physics::types::{INDEPENDENT_BRAKE_STEPS, Scope};
use rsz_vehicle_def::cab::{CabSound, Control};
use rsz_vehicle_def::fiz::{BrakeSubsystem, BrakeSystem, EngineKind, LocalBrakeKind, TrainKind};

use super::{controllers, number};
use crate::cab::{CabInput, Standing};
use crate::work::{Work, on};

/// How far a key moves the pressure the handle holds.
const PRESSURE_STEP: f64 = 0.01;

pub(super) fn handle(work: &mut Work, input: &CabInput, dt: f64) {
    let phase = input.phase;
    match input.command {
        C::IndependentBrakeIncrease => independent_increase(work, phase, false, dt),
        C::IndependentBrakeIncreaseFast => independent_increase(work, phase, true, dt),
        C::IndependentBrakeDecrease => independent_decrease(work, phase, false, dt),
        C::IndependentBrakeDecreaseFast => independent_decrease(work, phase, true, dt),
        C::IndependentBrakeSet => {
            if phase != Phase::Release {
                let position = input.value[0].clamp(0.0, 1.0);
                work.tell_occupied(V::SetIndependentPosition { position });
            }
        }
        C::IndependentBrakeBailOff => bail_off(work, input),
        C::UniversalBrakeButton1 | C::UniversalBrakeButton2 | C::UniversalBrakeButton3 => {
            if phase != Phase::Repeat {
                let button = number(input.command, C::UniversalBrakeButton1);
                let control = [
                    Control::UniversalBrake1Button,
                    Control::UniversalBrake2Button,
                    Control::UniversalBrake3Button,
                ][button.min(2)];
                work.switch(control, on(input.is_press()));
                work.tell_occupied(V::UniversalBrakeButton {
                    button: button as u8,
                    on: input.is_press(),
                });
            }
        }
        C::TrainBrakeIncrease | C::TrainBrakeDecrease => {
            step_train_brake(work, phase, input.command == C::TrainBrakeIncrease, dt)
        }
        C::TrainBrakeSet => {
            if phase == Phase::Release {
                spring_back(work);
            } else {
                let [lowest, highest] =
                    [HandlePosition::Min, HandlePosition::Max].map(|limit| position(work, limit));
                let share = input.value[0].clamp(0.0, 1.0);
                let position = lowest + (highest - lowest) * share;
                work.tell_occupied(V::BrakeLevelSet { position });
            }
        }
        C::TrainBrakeCharging => {
            if phase == Phase::Release {
                spring_back(work);
            } else {
                set_train_brake(work, -1.0);
            }
        }
        C::TrainBrakeRelease
        | C::TrainBrakeFirstService
        | C::TrainBrakeService
        | C::TrainBrakeFullService
        | C::TrainBrakeHandleOff
        | C::TrainBrakeEmergency => {
            if input.is_press() {
                let count = work.occupied_kind().fiz.brakes.handle_positions;
                let target = match input.command {
                    C::TrainBrakeRelease => 0.0,
                    C::TrainBrakeFirstService => 1.0,
                    C::TrainBrakeService => f64::from(count / 2 + i32::from(valve(work) == HandleKind::FV4a)),
                    C::TrainBrakeFullService => f64::from(count.saturating_sub(1)),
                    C::TrainBrakeHandleOff => position(work, HandlePosition::CutOff),
                    _ => position(work, HandlePosition::Emergency),
                };
                set_train_brake(work, target);
            }
        }
        C::TrainBrakeBasePressureIncrease | C::TrainBrakeBasePressureDecrease => {
            if phase != Phase::Release {
                let up = input.command == C::TrainBrakeBasePressureIncrease;
                let step = if up { PRESSURE_STEP } else { -PRESSURE_STEP };
                if valve(work) == HandleKind::FV4a {
                    let position = work.occupied().air.brakes.levers.handle_cap - step;
                    work.tell_occupied(V::SetHandleCapPosition { position });
                } else {
                    work.tell_occupied(V::BrakeLevelAdd { delta: step });
                }
            }
        }
        C::TrainBrakeBasePressureReset => {
            if input.is_press() {
                work.tell_occupied(V::SetHandleCapPosition { position: 0.0 });
            }
        }
        C::TrainBrakeOperationToggle => {
            if let Some(vehicle) = input.nearest(work).filter(|_| input.is_press()) {
                let status = work.vehicle(vehicle).state.air.brakes.distributor.base().status;
                let is_out = status.contains(BrakeStatus::CUT_OUT);
                // the brake is the player's now, the inspector of the wagons won't put it back on his own
                work.tell(
                    vehicle,
                    V::CutOutBrake {
                        on: !is_out,
                        by_inspector: false,
                    },
                );
            }
        }
        C::ManualBrakeIncrease | C::ManualBrakeDecrease => {
            let vehicle = input.nearest(work).filter(|_| phase != Phase::Release);
            if let Some(vehicle) = vehicle.filter(|id| has_hand_brake(work, *id)) {
                let command = match input.command {
                    C::ManualBrakeIncrease => V::IncManualBrakeLevel { speed: 1 },
                    _ => V::DecManualBrakeLevel { speed: 1 },
                };
                work.tell(vehicle, command);
            }
        }
        C::AlarmChainToggle | C::AlarmChainEnable | C::AlarmChainDisable => {
            if input.is_press() {
                let pulled = match input.command {
                    C::AlarmChainEnable => true,
                    C::AlarmChainDisable => false,
                    _ => !work.occupied().air.brakes.alarm_chain,
                };
                work.tell_occupied(V::AlarmChainSwitch { on: pulled });
                work.set(Control::AlarmChain, on(pulled));
            }
        }
        C::WheelSpinBrakeActivate => anti_slip(work, phase),
        C::SandboxActivate => {
            if work.is_present(Control::SandButton) && phase != Phase::Repeat {
                let pressed = input.is_press();
                match pressed {
                    true => work.switch(Control::SandButton, 1.0),
                    false => work.set(Control::SandButton, 0.0),
                }
                work.tell_controlled(V::SandboxManual {
                    on: pressed,
                    scope: Scope::Consist,
                });
            }
        }
        C::AutoSandboxToggle | C::AutoSandboxActivate | C::AutoSandboxDeactivate => {
            if input.is_press() {
                let allowed = match input.command {
                    C::AutoSandboxActivate => true,
                    C::AutoSandboxDeactivate => false,
                    _ => !work.occupied().body.sand.automatic_allowed,
                };
                work.tell_occupied(V::SandboxAutoAllow { on: allowed });
                work.switch(Control::AutoSandAllowSwitch, on(allowed));
            }
        }
        C::EpBrakeControlToggle => ep_toggle(work, phase),
        C::EpBrakeControlEnable | C::EpBrakeControlDisable => {
            let turn_on = input.command == C::EpBrakeControlEnable;
            // only a switch which stays where it is put
            if input.is_press()
                && work.is_toggle(Control::EpBrakeButton)
                && work.tell_occupied(V::EpFuseSwitch { on: turn_on })
            {
                if turn_on {
                    work.play(CabSound::PneumaticSwitch);
                }
                work.switch(Control::EpBrakeButton, on(turn_on));
            }
        }
        C::TrainBrakeOperationModeIncrease | C::TrainBrakeOperationModeDecrease => {
            if input.is_press() {
                let up = input.command == C::TrainBrakeOperationModeIncrease;
                step_mode(work, up);
            }
        }
        C::BrakeActingSpeedIncrease
        | C::BrakeActingSpeedDecrease
        | C::BrakeActingSpeedSetCargo
        | C::BrakeActingSpeedSetPassenger
        | C::BrakeActingSpeedSetRapid => {
            if let Some(vehicle) = input.nearest(work).filter(|_| input.is_press()) {
                let now = work.vehicle(vehicle).state.air.brakes.delay_setting;
                let setting = match input.command {
                    C::BrakeActingSpeedIncrease => faster(now),
                    C::BrakeActingSpeedDecrease => slower(now),
                    C::BrakeActingSpeedSetCargo => Some(BrakeDelays::G),
                    C::BrakeActingSpeedSetPassenger => Some(BrakeDelays::P),
                    _ => Some(BrakeDelays::R),
                };
                if let Some(setting) = setting {
                    set_delay(work, vehicle, setting);
                }
            }
        }
        C::BrakeLoadCompensationIncrease | C::BrakeLoadCompensationDecrease => {
            let is_outside = matches!(input.standing, Standing::Outside(_));
            if let Some(vehicle) = input.nearest(work).filter(|_| input.is_press() && is_outside) {
                let command = match input.command {
                    C::BrakeLoadCompensationIncrease => V::IncBrakeMult,
                    _ => V::DecBrakeMult,
                };
                work.tell(vehicle, command);
            }
        }
        C::MuBrakingIndicatorToggle
            if input.is_press() && work.is_present(Control::SignallingSwitch) && work.is_unit() =>
        {
            let state = !work.controlled().cab.brake_signalling;
            work.tell_controlled(V::SetSignalling { on: state });
            work.switch(Control::SignallingSwitch, on(state));
        }
        _ => {}
    }
}

/// The driver's valve of the train.
fn valve(work: &Work) -> HandleKind {
    work.occupied_kind().brakes.handle
}

/// A position of the handle by what it does.
fn position(work: &Work, position: HandlePosition) -> f64 {
    work.occupied().air.brakes.handle.position(position)
}

/// Moves the independent brake by so many of its ten steps (`moveIndependentBrake`).
fn move_independent(work: &mut Work, steps: f64, up: bool, pressed: bool) {
    if work.occupied_kind().brakes.independent_handle != HandleKind::Knorr {
        let speed = steps as f32;
        work.tell_occupied(match up {
            true => V::IncLocalBrakeLevel { speed },
            false => V::DecLocalBrakeLevel { speed },
        });
        return;
    }
    let current = work.occupied().air.brakes.levers.independent;
    let delta = steps / f64::from(INDEPENDENT_BRAKE_STEPS);
    let requested = (current + if up { delta } else { -delta }).clamp(0.0, 1.0);
    let position = work.cab.detent.move_to(current, requested, pressed);
    if position != current {
        work.tell_occupied(V::SetIndependentPosition { position });
    }
}

/// How the keys of the independent brake work: with a joint controller, whose lower half it is, by its steps.
struct IndependentKeys {
    has_split_brake: bool,
    is_stepped: bool,
}

fn independent_keys(work: &Work) -> IndependentKeys {
    let has_split_brake = work.controlled_kind().fiz.brakes.dynamic.split_from_pneumatic;
    IndependentKeys {
        has_split_brake,
        is_stepped: work.is_present(Control::JointCtrl) && !has_split_brake,
    }
}

fn turn_independent(work: &mut Work, phase: Phase, is_fast: bool, up: bool, dt: f64) {
    let is_stepped = independent_keys(work).is_stepped;
    let whole = f64::from(INDEPENDENT_BRAKE_STEPS);
    if is_fast {
        let speed = whole as f32;
        work.tell_occupied(match up {
            true => V::IncLocalBrakeLevel { speed },
            false => V::DecLocalBrakeLevel { speed },
        });
    } else {
        let steps = if is_stepped {
            1.0
        } else {
            work.cab.settings.brake_speed * dt * whole
        };
        move_independent(work, steps, up, phase == Phase::Press);
    }
    if is_stepped {
        work.cab.helpers.master_in_use = true;
    }
}

pub(super) fn independent_increase(work: &mut Work, phase: Phase, is_fast: bool, dt: f64) {
    if phase == Phase::Release || work.occupied_kind().fiz.brakes.local == LocalBrakeKind::Manual {
        return;
    }
    let has_power = positions::power_position(work.controlled_kind(), work.controlled()) > 0;
    if independent_keys(work).is_stepped && has_power {
        controllers::master_decrease(work, phase, is_fast, dt);
    } else {
        turn_independent(work, phase, is_fast, true, dt);
    }
}

pub(super) fn independent_decrease(work: &mut Work, phase: Phase, is_fast: bool, dt: f64) {
    let is_applied = work.occupied().air.brakes.levers.independent > 0.0;
    // the driver of the program can brake with one which isn't there: it can be let go all the same
    if phase == Phase::Release
        || (work.occupied_kind().fiz.brakes.local == LocalBrakeKind::Manual && !is_applied)
    {
        return;
    }
    let keys = independent_keys(work);
    if keys.is_stepped && !keys.has_split_brake && !is_applied {
        controllers::master_increase(work, phase, is_fast, dt);
    } else {
        turn_independent(work, phase, is_fast, false, dt);
    }
}

fn bail_off(work: &mut Work, input: &CabInput) {
    if input.phase == Phase::Repeat {
        return;
    }
    let pressed = input.is_press();
    if let Standing::Outside(_) = input.standing {
        if let Some(vehicle) = input.nearest(work) {
            work.tell(vehicle, V::BrakeReleaser { on: pressed });
        }
        return;
    }
    let kind = work.controlled_kind();
    // without it a steam locomotive with an FV4a couldn't fill a brake pipe which was let down
    let has_releaser = kind.train_kind() != TrainKind::Emu
        && (kind.steam.is_some()
            || matches!(
                kind.engine(),
                EngineKind::ElectricSeriesMotor
                    | EngineKind::DieselElectric
                    | EngineKind::ElectricInductionMotor
            ))
        && work.occupied_kind().fiz.brakes.handle_positions > 0;
    if has_releaser {
        work.switch(Control::ReleaserButton, on(pressed));
        work.tell_occupied(V::BrakeReleaser { on: pressed });
    }
}

/// The electropneumatic brake of a multiple unit with an ESt distributor works (`is_eztoer`).
fn has_working_ep(work: &Work) -> bool {
    let state = work.controlled();
    work.is_unit()
        && work.occupied_kind().fiz.brakes.subsystem == BrakeSubsystem::ESt
        && state.electrics.low_voltage.power_24v
        && state.air.brakes.ep_fuse
        && state.controllers.direction != 0
}

/// Moves the handle of the train brake. A unit with an electropneumatic brake clicks where that comes in or goes out.
fn set_train_brake(work: &mut Work, position: f64) {
    let hundredths = |work: &Work| (100.0 * work.occupied().air.brakes.levers.handle_smooth) as i32;
    let before = hundredths(work);
    work.tell_occupied(V::BrakeLevelSet { position });
    if hundredths(work) == before || !has_working_ep(work) {
        return;
    }
    let is_without_ep = |position: i32| position == 0 || position >= 5;
    if !(is_without_ep(before / 100) && is_without_ep(work.occupied().air.brakes.levers.handle)) {
        work.play(CabSound::PneumaticSwitch);
    }
}

/// The handle springs back from the filling position (`zero_charging_train_brake`).
fn spring_back(work: &mut Work) {
    let springs = matches!(
        valve(work),
        HandleKind::FVel6 | HandleKind::MHZ_EN57 | HandleKind::MHZ_K8P
    );
    if springs && work.is_person() && work.occupied().air.brakes.levers.handle == -1 {
        set_train_brake(work, 0.0);
    }
}

fn step_train_brake(work: &mut Work, phase: Phase, up: bool, dt: f64) {
    let sign = if up { 1.0 } else { -1.0 };
    let is_smooth = valve(work) == HandleKind::FV4a;
    match phase {
        Phase::Repeat if is_smooth => {
            let positions = f64::from(work.occupied_kind().fiz.brakes.handle_positions);
            let delta = sign * work.cab.settings.brake_speed * dt * positions;
            work.tell_occupied(V::BrakeLevelAdd { delta });
        }
        Phase::Press if !is_smooth => {
            let now = work.occupied().air.brakes.levers.handle_smooth;
            let step = work.cab.settings.brake_step;
            set_train_brake(work, now + sign * step);
        }
        Phase::Release if !up => spring_back(work),
        _ => {}
    }
}

fn has_hand_brake(work: &Work, vehicle: VehicleId) -> bool {
    let brakes = &work.vehicle(vehicle).definition().fiz.brakes;
    brakes.local == LocalBrakeKind::Manual || brakes.hand_brake
}

fn anti_slip(work: &mut Work, phase: Phase) {
    if !work.is_present(Control::AntislipButton) || phase == Phase::Repeat {
        return;
    }
    let pressed = phase == Phase::Press;
    // an own brake against the slip works as long as the button is held: see the update
    let is_electropneumatic = work.occupied_kind().fiz.brakes.system == BrakeSystem::ElectroPneumatic;
    if !pressed {
        work.set(Control::AntislipButton, 0.0);
    } else if is_electropneumatic {
        work.set_with(Control::AntislipButton, 1.0, CabSound::PneumaticSwitch);
    } else {
        work.switch(Control::AntislipButton, 1.0);
    }
    if is_electropneumatic && (!pressed || valve(work) == HandleKind::St113) {
        work.tell_occupied(V::SwitchEpBrake { on: pressed });
    }
}

fn ep_toggle(work: &mut Work, phase: Phase) {
    let (is_push, is_toggle) = (
        work.is_push(Control::EpBrakeButton),
        work.is_toggle(Control::EpBrakeButton),
    );
    match phase {
        Phase::Press => {
            let turn_on = !is_toggle || !work.occupied().air.brakes.ep_fuse;
            if work.tell_occupied(V::EpFuseSwitch { on: turn_on }) && turn_on {
                work.play(CabSound::PneumaticSwitch);
            }
            let state = is_push || work.occupied().air.brakes.ep_fuse;
            work.switch(Control::EpBrakeButton, on(state));
        }
        // back to the middle
        Phase::Release if is_push => work.switch(Control::EpBrakeButton, 0.0),
        _ => {}
    }
}

fn step_mode(work: &mut Work, up: bool) {
    let now = work.occupied().air.brakes.operating_mode.bits();
    let next = if up { now.wrapping_shl(1) } else { now >> 1 };
    let available = work.occupied_kind().brakes.available_modes;
    let mode = OperatingModes::from_bits(next).filter(|mode| !mode.is_empty() && available.contains(*mode));
    if let Some(mode) = mode {
        work.tell_occupied(V::SetBrakeOperatingMode { mode });
        work.set(Control::BrakeOpModeSwitch, BrakePositions::of_mode(mode));
    }
}

/// Where the switches of the settings stand.
pub(crate) struct BrakePositions;

impl BrakePositions {
    /// The switch of the modes: the number of the bit.
    pub fn of_mode(mode: OperatingModes) -> f32 {
        match mode.bits() {
            0 => 0.0,
            bits => bits.ilog2() as f32,
        }
    }

    /// The turning switch of the delays.
    pub fn of_delay(setting: BrakeDelays) -> f32 {
        if setting.contains(BrakeDelays::R) {
            2.0
        } else {
            f32::from(setting.bits()) - 1.0
        }
    }
}

/// The next quicker setting: G, P, R, and that with the magnetic brake.
fn faster(now: BrakeDelays) -> Option<BrakeDelays> {
    Some(match now {
        now if now.contains(BrakeDelays::M) => return None,
        BrakeDelays::G => BrakeDelays::P,
        BrakeDelays::P => BrakeDelays::R,
        now => now | BrakeDelays::M,
    })
}

/// The next slower one.
fn slower(now: BrakeDelays) -> Option<BrakeDelays> {
    Some(match now {
        BrakeDelays::G => return None,
        now if now.contains(BrakeDelays::M) => BrakeDelays::R,
        BrakeDelays::R => BrakeDelays::P,
        _ => BrakeDelays::G,
    })
}

/// Sets the brake of a vehicle; the switches of the cab follow if it is the own one.
fn set_delay(work: &mut Work, vehicle: VehicleId, setting: BrakeDelays) {
    if !work.tell(vehicle, V::BrakeDelaySwitch { setting }) || vehicle != work.cab.vehicle {
        return;
    }
    let now = work.occupied().air.brakes.delay_setting;
    for (control, value) in [
        (Control::BrakeProfileSwitch, BrakePositions::of_delay(now)),
        (Control::BrakeProfileGSwitch, on(now == BrakeDelays::G)),
        (Control::BrakeProfileRSwitch, on(now.contains(BrakeDelays::R))),
    ] {
        if work.is_present(control) {
            work.switch(control, value);
        }
    }
}
