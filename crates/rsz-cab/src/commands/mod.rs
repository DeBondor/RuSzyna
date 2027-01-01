// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/commandtable.cpp, vehicle/cab/update.cpp (processReceivedCommands)
//! What each command does in the cab: the handlers `OnCommand_...` of the original, by their files there.
//!
//! A handler moves the controls and gives [`VehicleCommand`](rsz_physics::VehicleCommand)s to the vehicles. Those are what another
//! computer needs; the controls it moves in its own cabs by itself.

mod auxiliary;
mod brakes;
mod controllers;
mod coupling;
mod doors;
mod equipment;
mod lights;
mod pantographs;
mod power;
mod radio;
mod seat;
mod steam;

use rsz_core::{End, VehicleId};
use rsz_input::{Command, Phase, Target};
use rsz_physics::Fleet;

use crate::cab::{Cab, CabInput, Standing};
use crate::work::Work;

pub(crate) use auxiliary::{are_oil_and_fuel_on, has_impulse_converter};
pub(crate) use brakes::BrakePositions;
pub(crate) use controllers::BASE_RETURN_DELAY;
pub(crate) use equipment::{inverters, is_inverter_on};
pub(crate) use pantographs::change_selection as change_pantograph_selection;
pub(crate) use power::{
    REMOTE_CONTROLS, cooling_switch, cuts_off, finish_closing, is_hold_coil_lever, is_running,
    is_threshold_high, remote_engine, update_remote,
};
pub(crate) use radio::is_powered as is_radio_powered;
pub(crate) use steam::lever_of as steam_lever;
#[cfg(test)]
pub(crate) use steam::tests::steam as steam_bench;

/// More steps than any controller has.
pub(crate) const MOST_STEPS: i32 = 1000;

impl CabInput {
    /// The vehicle nearest to somebody outside, or the one the driver sits in (`find_nearest_consist_vehicle`).
    fn nearest(&self, work: &Work) -> Option<VehicleId> {
        match self.standing {
            Standing::Inside => Some(work.cab.vehicle),
            Standing::Outside(place) => place
                .map(|(vehicle, _)| vehicle)
                .filter(|id| work.fleet.vehicle(*id).is_some()),
        }
    }

    /// The end of a vehicle somebody outside stands at. None from inside.
    fn end_outside(&self) -> Option<(VehicleId, End)> {
        match self.standing {
            Standing::Inside => None,
            Standing::Outside(place) => place,
        }
    }

    fn is_press(&self) -> bool {
        self.phase == Phase::Press
    }

    fn is_release(&self) -> bool {
        self.phase == Phase::Release
    }
}

/// Which one of a family of commands with numbers it is.
fn number(command: Command, first: Command) -> usize {
    usize::from(command.id().saturating_sub(first.id()))
}

/// Whether a cab does anything with a command.
pub fn is_handled(command: Command) -> bool {
    use Command as C;
    command.info().target == Target::Vehicle
        && !matches!(
            command,
            // the world, the session and the instructor do these
            C::GlobalRadioStop
                | C::EnterVehicle
                | C::ResetConsist
                | C::FillCompressor
                | C::ConsistReleaser
                | C::QueueEvent
                | C::SetLight
                | C::DynamicMove
                | C::ConsistTeleport
                | C::PullAlarmChain
                | C::SendAiCommand
        )
}

impl Cab {
    /// Does a command. What it did to the vehicles is in [`Cab::take_orders`], what others are to do in [`Cab::take_requests`].
    ///
    /// A command which works as long as it is held goes on by itself in [`Cab::update`], from its press to its release.
    pub fn receive(&mut self, input: &CabInput, fleet: &mut Fleet) {
        match input.phase {
            Phase::Press => {
                self.pressed.insert(input.command);
            }
            Phase::Release => {
                self.pressed.remove(&input.command);
            }
            Phase::Repeat => {}
        }
        if !self.held.admit(input.command, input.phase) {
            return;
        }
        self.carry_out(input, 0.0, fleet);
    }

    /// The commands held go on for a time \[s\].
    pub(crate) fn go_on(&mut self, dt: f64, fleet: &mut Fleet) {
        let held: Vec<_> = self.held.active().collect();
        for command in held {
            self.carry_out(&CabInput::new(command, Phase::Repeat), dt, fleet);
        }
    }

    fn carry_out(&mut self, input: &CabInput, dt: f64, fleet: &mut Fleet) {
        if let Some(mut work) = Work::begin(self, fleet) {
            work.survey();
            dispatch(&mut work, input, dt);
        }
    }
}

/// Finds the handler of a command.
fn dispatch(work: &mut Work, input: &CabInput, dt: f64) {
    use Command as C;
    if input.value.iter().any(|value| !value.is_finite()) {
        return;
    }
    let command = input.command;
    match command {
        C::AiDriverEnable
        | C::AiDriverDisable
        | C::JointControllerSet
        | C::MasterControllerIncrease
        | C::MasterControllerIncreaseFast
        | C::MasterControllerDecrease
        | C::MasterControllerDecreaseFast
        | C::MasterControllerSet
        | C::DynamicBrakeControllerIncrease
        | C::DynamicBrakeControllerDecrease
        | C::DynamicBrakeControllerSet
        | C::DynamicBrakeControllerIncreaseFast
        | C::DynamicBrakeControllerDecreaseFast
        | C::SecondControllerIncrease
        | C::SecondControllerIncreaseFast
        | C::SecondControllerDecrease
        | C::SecondControllerDecreaseFast
        | C::SecondControllerSet
        | C::NotchingRelayToggle
        | C::TempomatToggle
        | C::DistanceCounterActivate
        | C::MuCurrentIndicatorOtherSourceActivate => controllers::handle(work, input, dt),

        C::IndependentBrakeIncrease
        | C::IndependentBrakeIncreaseFast
        | C::IndependentBrakeDecrease
        | C::IndependentBrakeDecreaseFast
        | C::IndependentBrakeSet
        | C::IndependentBrakeBailOff
        | C::UniversalBrakeButton1
        | C::UniversalBrakeButton2
        | C::UniversalBrakeButton3
        | C::TrainBrakeIncrease
        | C::TrainBrakeDecrease
        | C::TrainBrakeSet
        | C::TrainBrakeCharging
        | C::TrainBrakeRelease
        | C::TrainBrakeFirstService
        | C::TrainBrakeService
        | C::TrainBrakeFullService
        | C::TrainBrakeHandleOff
        | C::TrainBrakeEmergency
        | C::TrainBrakeBasePressureIncrease
        | C::TrainBrakeBasePressureDecrease
        | C::TrainBrakeBasePressureReset
        | C::TrainBrakeOperationToggle
        | C::ManualBrakeIncrease
        | C::ManualBrakeDecrease
        | C::AlarmChainToggle
        | C::AlarmChainEnable
        | C::AlarmChainDisable
        | C::WheelSpinBrakeActivate
        | C::SandboxActivate
        | C::AutoSandboxToggle
        | C::AutoSandboxActivate
        | C::AutoSandboxDeactivate
        | C::EpBrakeControlToggle
        | C::EpBrakeControlEnable
        | C::EpBrakeControlDisable
        | C::TrainBrakeOperationModeIncrease
        | C::TrainBrakeOperationModeDecrease
        | C::BrakeActingSpeedIncrease
        | C::BrakeActingSpeedDecrease
        | C::BrakeActingSpeedSetCargo
        | C::BrakeActingSpeedSetPassenger
        | C::BrakeActingSpeedSetRapid
        | C::BrakeLoadCompensationIncrease
        | C::BrakeLoadCompensationDecrease
        | C::MuBrakingIndicatorToggle => brakes::handle(work, input, dt),

        C::LineBreakerToggle
        | C::LineBreakerOpen
        | C::LineBreakerClose
        | C::LineBreakerToggleB
        | C::LineBreakerOpenB
        | C::LineBreakerCloseB
        | C::LineBreakerToggleC
        | C::LineBreakerOpenC
        | C::LineBreakerCloseC
        | C::MotorConnectorsOpen
        | C::MotorConnectorsClose
        | C::MotorDisconnect
        | C::MotorOverloadRelayThresholdToggle
        | C::MotorOverloadRelayThresholdSetLow
        | C::MotorOverloadRelayThresholdSetHigh
        | C::MotorOverloadRelayReset
        | C::EmergencyMotorsToggle
        | C::EmergencyExcitationToggle
        | C::CoolingAutomaticToggle
        | C::WaterShuttersToggle
        | C::OilShuttersToggle
        | C::RadiatorFanToggle
        | C::UniversalRelayReset1
        | C::UniversalRelayReset2
        | C::UniversalRelayReset3 => power::handle(work, input),

        C::PantographCompressorValveToggle
        | C::PantographCompressorValveEnable
        | C::PantographCompressorValveDisable
        | C::PantographCompressorActivate
        | C::PantographToggleFront
        | C::PantographToggleRear
        | C::PantographRaiseFront
        | C::PantographRaiseRear
        | C::PantographLowerFront
        | C::PantographLowerRear
        | C::PantographLowerAll
        | C::PantographSelectNext
        | C::PantographSelectPrevious
        | C::PantographToggleSelected
        | C::PantographRaiseSelected
        | C::PantographLowerSelected
        | C::PantographValvesUpdate
        | C::PantographValvesOff => pantographs::handle(work, input),

        C::ReverserIncrease
        | C::ReverserDecrease
        | C::ReverserForwardHigh
        | C::ReverserForward
        | C::ReverserNeutral
        | C::ReverserBackward
        | C::AlerterAcknowledge
        | C::CabSignalAcknowledge
        | C::EtcsDmi
        | C::BatteryToggle
        | C::BatteryEnable
        | C::BatteryDisable
        | C::CabActivationToggle
        | C::CabActivationEnable
        | C::CabActivationDisable
        | C::CabChangeForward
        | C::CabChangeBackward
        | C::VehicleMoveForwards
        | C::VehicleMoveBackwards
        | C::VehicleBoost => seat::handle(work, input),

        C::FuelPumpToggle
        | C::FuelPumpEnable
        | C::FuelPumpDisable
        | C::OilPumpToggle
        | C::OilPumpEnable
        | C::OilPumpDisable
        | C::OilFuelPumpToggle
        | C::TractionModeToggle
        | C::TractionModeCatenary
        | C::TractionModeGenset
        | C::GensetToggle
        | C::GensetEnable
        | C::GensetDisable
        | C::WaterPumpBreakerToggle
        | C::WaterPumpBreakerClose
        | C::WaterPumpBreakerOpen
        | C::WaterPumpToggle
        | C::WaterPumpEnable
        | C::WaterPumpDisable
        | C::WaterHeaterBreakerToggle
        | C::WaterHeaterBreakerClose
        | C::WaterHeaterBreakerOpen
        | C::WaterHeaterToggle
        | C::WaterHeaterEnable
        | C::WaterHeaterDisable
        | C::WaterCircuitsLinkToggle
        | C::WaterCircuitsLinkEnable
        | C::WaterCircuitsLinkDisable
        | C::ConverterToggle
        | C::ConverterEnable
        | C::ConverterDisable
        | C::ConverterToggleLocal
        | C::ConverterOverloadRelayReset
        | C::CompressorToggle
        | C::CompressorEnable
        | C::CompressorDisable
        | C::CompressorToggleLocal
        | C::CompressorPresetActivateNext
        | C::CompressorPresetActivatePrevious
        | C::CompressorPresetActivateDefault
        | C::MotorBlowersToggleFront
        | C::MotorBlowersToggleRear
        | C::MotorBlowersDisableAll
        | C::CoolingFansToggle => auxiliary::handle(work, input),

        C::DoorLockToggle
        | C::DoorToggleLeft
        | C::DoorToggleRight
        | C::DoorPermitLeft
        | C::DoorPermitRight
        | C::DoorPermitPresetActivateNext
        | C::DoorPermitPresetActivatePrevious
        | C::DoorOpenLeft
        | C::DoorOpenRight
        | C::DoorOpenAll
        | C::DoorCloseLeft
        | C::DoorCloseRight
        | C::DoorCloseAll
        | C::DoorStepToggle
        | C::DoorModeToggle
        | C::MirrorsToggle
        | C::DepartureAnnounce => doors::handle(work, input),

        C::NearestCarCouplingIncrease
        | C::NearestCarCouplingDisconnect
        | C::NearestCarCouplerAdapterAttach
        | C::NearestCarCouplerAdapterRemove
        | C::OccupiedCarCouplingDisconnect
        | C::OccupiedCarCouplingDisconnectBack => coupling::handle(work, input),

        C::HornLowActivate
        | C::HornHighActivate
        | C::WhistleActivate
        | C::RadioToggle
        | C::RadioEnable
        | C::RadioDisable
        | C::RadioChannelIncrease
        | C::RadioChannelDecrease
        | C::RadioChannelSet
        | C::RadioStopSend
        | C::RadioStopEnable
        | C::RadioStopDisable
        | C::RadioStopTest
        | C::RadioCall1Send
        | C::RadioCall3Send
        | C::RadioVolumeIncrease
        | C::RadioVolumeDecrease
        | C::RadioVolumeSet
        | C::RadioFuseToggle
        | C::RadioFuseEnable
        | C::RadioFuseDisable
        | C::FmRadioToggle
        | C::FmRadioVolumeIncrease
        | C::FmRadioVolumeDecrease
        | C::FmRadioVolumeSet
        | C::FmRadioTuneIncrease
        | C::FmRadioTuneDecrease
        | C::FmRadioTuneSet => radio::handle(work, input),

        // what is left is of the lights and of the equipment, or nothing for a cab
        _ => {
            if !steam::handle(work, input) && !lights::handle(work, input) {
                equipment::handle(work, input, dt);
            }
        }
    }
}

#[cfg(test)]
mod tests;
