// SPDX-License-Identifier: MPL-2.0
//! The operations of tools/cpp-reference, by the names of the C++, as commands of ours.

use rsz_brakes::{BrakeDelays, BrakeStatus, HandlePosition, OperatingModes};
use rsz_core::{End, VehicleId};
use rsz_physics::body::{pulse, sand};
use rsz_physics::commands::parse_wire_command;
use rsz_physics::rig::Rig;
use rsz_physics::types::{Horns, Operation, Relays, Scope, Side, TractionMode};
use rsz_physics::{CommandResult, Turn, VehicleCommand};
use rsz_vehicle_def::fiz::Couplings;

use super::scenario::number;

/// The arguments of an operation.
struct Given<'a>(&'a [&'a str]);

impl Given<'_> {
    fn number(&self, at: usize) -> f64 {
        number(self.0[at])
    }

    fn whole(&self, at: usize) -> i32 {
        self.number(at) as i32
    }

    fn on(&self, at: usize) -> bool {
        self.number(at) != 0.0
    }

    fn scope(&self, at: usize) -> Scope {
        match self.0.get(at).copied() {
            None | Some("consist") => Scope::Consist,
            Some("unit") => Scope::Unit,
            Some("local") => Scope::Local,
            Some(word) => panic!("no such range: {word}"),
        }
    }

    fn end(&self, at: usize) -> End {
        if self.0[at] == "front" {
            End::Front
        } else {
            End::Rear
        }
    }

    fn side(&self, at: usize) -> Side {
        if self.0[at] == "right" {
            Side::Right
        } else {
            Side::Left
        }
    }

    fn operation(&self, at: usize) -> Operation {
        match self.0[at] {
            "none" => Operation::None,
            "enable" => Operation::Enable,
            "disable" => Operation::Disable,
            "enable_on" => Operation::EnableOn,
            "enable_off" => Operation::EnableOff,
            "disable_on" => Operation::DisableOn,
            "disable_off" => Operation::DisableOff,
            word => panic!("no such state of a valve: {word}"),
        }
    }
}

/// A position of the driver's valve, by its number or by what it does.
fn handle_position(rig: &Rig, vehicle: VehicleId, word: &str) -> f64 {
    let position = match word {
        "bh_FS" => HandlePosition::FillingStroke,
        "bh_RP" => HandlePosition::Running,
        "bh_NP" => HandlePosition::CutOff,
        "bh_MB" => HandlePosition::FirstStep,
        "bh_FB" => HandlePosition::FullService,
        "bh_EB" => HandlePosition::Emergency,
        word => return number(word),
    };
    rig.state(vehicle).air.brakes.handle.position(position)
}

/// Does an operation. None for one which isn't a command but a condition of the experiment.
pub fn operate(rig: &mut Rig, vehicle: VehicleId, operation: &str, words: &[&str]) -> Option<CommandResult> {
    use VehicleCommand as C;
    let given = Given(words);
    let command = match operation {
        "IncMainCtrl" => C::IncMainCtrl {
            speed: given.whole(0),
        },
        "DecMainCtrl" => C::DecMainCtrl {
            speed: given.whole(0),
        },
        "IncScndCtrl" => C::IncScndCtrl {
            speed: given.whole(0),
        },
        "DecScndCtrl" => C::DecScndCtrl {
            speed: given.whole(0),
        },
        "DirectionForward" => C::DirectionForward,
        "DirectionBackward" => C::DirectionBackward,
        "SandboxManual" => C::SandboxManual {
            on: given.on(0),
            scope: given.scope(1),
        },
        "Sandbox" => C::Sandbox {
            on: given.on(0),
            scope: given.scope(1),
        },
        "SandboxAutoAllow" => C::SandboxAutoAllow { on: given.on(0) },
        "MaxCurrentSwitch" => C::MaxCurrentSwitch {
            on: given.on(0),
            scope: given.scope(1),
        },
        "MinCurrentSwitch" => C::MinCurrentSwitch { on: given.on(0) },
        "AutoRelaySwitch" => C::AutoRelaySwitch { on: given.on(0) },
        "CutOffEngine" => C::CutOffEngine,
        "EmergencyMotorsSwitch" => C::EmergencyMotorsSwitch { on: given.on(0) },
        "EmergencyExcitationSwitch" => C::EmergencyExcitationSwitch { on: given.on(0) },
        "SpeedCtrlSwitch" => C::SpeedCtrlSwitch { on: given.on(0) },
        "SpeedCtrlInc" => C::SpeedCtrlInc,
        "SpeedCtrlDec" => C::SpeedCtrlDec,
        "SpeedCtrlPowerInc" => C::SpeedCtrlPowerInc,
        "SpeedCtrlPowerDec" => C::SpeedCtrlPowerDec,
        "SpeedCtrlButton" => C::SpeedCtrlButton {
            button: given.whole(0) as u8,
        },
        "SecuritySystemReset" => C::SecuritySystemReset,
        "SetWarningSignal" => C::SetWarningSignal {
            horns: Horns(given.whole(0) as _),
        },
        "BrakeLevelSet" => C::BrakeLevelSet {
            position: handle_position(rig, vehicle, words[0]),
        },
        "BrakeLevelAdd" => C::BrakeLevelAdd {
            delta: given.number(0),
        },
        "IncLocalBrakeLevel" => C::IncLocalBrakeLevel {
            speed: given.number(0) as f32,
        },
        "DecLocalBrakeLevel" => C::DecLocalBrakeLevel {
            speed: given.number(0) as f32,
        },
        "IncManualBrakeLevel" => C::IncManualBrakeLevel {
            speed: given.whole(0),
        },
        "DecManualBrakeLevel" => C::DecManualBrakeLevel {
            speed: given.whole(0),
        },
        "IncDynamicBrakeLevel" => C::IncDynamicBrakeLevel {
            speed: given.number(0) as f32,
        },
        "DecDynamicBrakeLevel" => C::DecDynamicBrakeLevel {
            speed: given.number(0) as f32,
        },
        "DynamicBrakeLevelSet" => C::DynamicBrakeLevelSet {
            position: given.number(0),
        },
        "DynamicBrakeSwitch" => C::DynamicBrakeSwitch { on: given.on(0) },
        "EpFuseSwitch" => C::EpFuseSwitch { on: given.on(0) },
        "SpringBrakeActivate" => C::SpringBrakeActivate { on: given.on(0) },
        "SpringBrakeShutOff" => C::SpringBrakeShutOff { on: given.on(0) },
        "SpringBrakeRelease" => C::SpringBrakeRelease,
        "ReleaseSpringBrake" => C::ReleaseSpringBrake,
        "PulleeModeSwitch" => C::PulleeModeSwitch { on: given.on(0) },
        "AlarmChainSwitch" => C::AlarmChainSwitch { on: given.on(0) },
        "RadiostopSwitch" => C::RadiostopSwitch { on: given.on(0) },
        "AntiSlippingButton" => C::AntiSlippingButton,
        "BrakeReleaser" => C::BrakeReleaser { on: given.on(0) },
        "UniversalBrakeButton" => C::UniversalBrakeButton {
            button: given.whole(0) as u8,
            on: given.on(1),
        },
        "SwitchEPBrake" => C::SwitchEpBrake { on: given.on(0) },
        "BrakeDelaySwitch" => {
            let setting = match words[0] {
                "bdelay_G" => BrakeDelays::G,
                "bdelay_P" => BrakeDelays::P,
                "bdelay_R" => BrakeDelays::R,
                "bdelay_M" => BrakeDelays::M,
                word => BrakeDelays::from_bits(number(word) as u8).unwrap_or_default(),
            };
            C::BrakeDelaySwitch { setting }
        }
        "IncBrakeMult" => C::IncBrakeMult,
        "DecBrakeMult" => C::DecBrakeMult,
        "SetBrakeOperatingMode" => C::SetBrakeOperatingMode {
            mode: OperatingModes::from_bits(given.whole(0) as u8).unwrap_or_default(),
        },
        "BatterySwitch" => C::BatterySwitch {
            on: given.on(0),
            scope: given.scope(1),
        },
        "CabActivisation" => C::CabActivisation {
            enforce: !words.is_empty() && given.on(0),
        },
        "CabDeactivisation" => C::CabDeactivisation {
            enforce: !words.is_empty() && given.on(0),
        },
        "MainSwitch" => C::MainSwitch {
            on: given.on(0),
            scope: given.scope(1),
        },
        "ConverterSwitch" => C::ConverterSwitch {
            on: given.on(0),
            scope: given.scope(1),
        },
        "CompressorSwitch" => C::CompressorSwitch {
            on: given.on(0),
            scope: given.scope(1),
        },
        "ChangeCompressorPreset" => C::ChangeCompressorPreset {
            change: given.whole(0),
            scope: given.scope(1),
        },
        "HeatingSwitch" => C::HeatingSwitch {
            on: given.on(0),
            scope: given.scope(1),
        },
        "FuseOn" => C::FuseOn {
            scope: given.scope(0),
        },
        "RelayReset" => C::RelayReset {
            relays: Relays(given.whole(0) as _),
            scope: given.scope(1),
        },
        "UniversalResetButton" => C::UniversalResetButton {
            button: given.whole(0) as u8,
            scope: given.scope(1),
        },
        "OperatePantographsValve" => C::OperatePantographsValve {
            operation: given.operation(0),
            scope: given.scope(1),
        },
        "OperatePantographValve" => C::OperatePantographValve {
            end: given.end(0),
            operation: given.operation(1),
            scope: given.scope(2),
        },
        "DropAllPantographs" => C::DropAllPantographs {
            on: given.on(0),
            scope: given.scope(1),
        },
        "PantographCompressor" => C::PantographCompressorSwitch { on: given.on(0) },
        "PantographsToMainReservoir" => C::PantographsToMainReservoir { on: given.on(0) },
        "WaterPumpBreakerSwitch" => C::WaterPumpBreakerSwitch {
            on: given.on(0),
            scope: given.scope(1),
        },
        "WaterPumpSwitch" => C::WaterPumpSwitch {
            on: given.on(0),
            scope: given.scope(1),
        },
        "WaterHeaterBreakerSwitch" => C::WaterHeaterBreakerSwitch {
            on: given.on(0),
            scope: given.scope(1),
        },
        "WaterHeaterSwitch" => C::WaterHeaterSwitch {
            on: given.on(0),
            scope: given.scope(1),
        },
        "WaterCircuitsLinkSwitch" => C::WaterCircuitsLinkSwitch {
            on: given.on(0),
            scope: given.scope(1),
        },
        "FuelPumpSwitch" => C::FuelPumpSwitch {
            on: given.on(0),
            scope: given.scope(1),
        },
        "OilPumpSwitch" => C::OilPumpSwitch {
            on: given.on(0),
            scope: given.scope(1),
        },
        "MotorBlowersSwitch" => C::MotorBlowersSwitch {
            on: given.on(0),
            end: given.end(1),
            scope: given.scope(2),
        },
        "MotorBlowersSwitchOff" => C::MotorBlowersSwitchOff {
            on: given.on(0),
            end: given.end(1),
            scope: given.scope(2),
        },
        "CompartmentLightsSwitch" => C::CompartmentLightsSwitch {
            on: given.on(0),
            scope: given.scope(1),
        },
        "GensetSwitch" => C::GensetSwitch {
            on: given.on(0),
            scope: given.scope(1),
        },
        "TractionModeSwitch" => {
            let mode = if words[0] == "genset" {
                TractionMode::Genset
            } else {
                TractionMode::Catenary
            };
            C::TractionModeSwitch {
                mode,
                scope: Scope::Consist,
            }
        }
        "PermitDoors" => C::PermitDoors {
            side: given.side(0),
            on: given.on(1),
            scope: given.scope(2),
        },
        "OperateDoors" => C::OperateDoors {
            side: given.side(0),
            open: given.on(1),
            scope: given.scope(2),
        },
        "LockDoors" => C::LockDoors {
            on: given.on(0),
            scope: given.scope(1),
        },
        "PermitDoorStep" => C::PermitDoorStep {
            on: given.on(0),
            scope: given.scope(1),
        },
        "signal_departure" => C::SignalDeparture {
            on: given.on(0),
            scope: given.scope(1),
        },
        "Dettach" => C::Dettach { end: given.end(0) },
        "Attach" => {
            let end = given.end(0);
            let Some(neighbour) = rig.state(vehicle).neighbours[end] else {
                return Some(Ok(false));
            };
            C::Attach {
                end,
                other: neighbour.vehicle,
                other_end: neighbour.end,
                couplings: Couplings(given.whole(1) as u32),
                enforce: false,
                audible: true,
            }
        }
        "RunCommand" => {
            let (command, argument) = parse_wire_command(words[0])?;
            C::RunCommand {
                command,
                value1: given.number(1),
                value2: given.number(2),
                couplings: Couplings::CONTROL,
                argument,
            }
        }
        "PutCommand" => C::PutCommand {
            text: words[0].to_owned(),
            value1: given.number(1),
            value2: given.number(2),
            location: rig.state(vehicle).body.location,
        },
        "ChangeDoorPermitPreset" => C::ChangeDoorPermitPreset {
            change: given.whole(0),
            scope: given.scope(1),
        },
        "ChangeDoorControlMode" => C::ChangeDoorControlMode {
            on: given.on(0),
            scope: given.scope(1),
        },
        "CurrentSwitch" => C::CurrentSwitch { on: given.on(0) },
        "CabActivisationAuto" => C::CabActivisationAuto { enforce: given.on(0) },
        "CabDeactivisationAuto" => C::CabDeactivisationAuto { enforce: given.on(0) },
        "FuelPumpSwitchOff" => C::FuelPumpSwitchOff {
            on: given.on(0),
            scope: given.scope(1),
        },
        "OilPumpSwitchOff" => C::OilPumpSwitchOff {
            on: given.on(0),
            scope: given.scope(1),
        },
        "WaterPumpSwitchOff" => C::WaterPumpSwitchOff {
            on: given.on(0),
            scope: given.scope(1),
        },
        "CompartmentLightsSwitchOff" => C::CompartmentLightsSwitchOff {
            on: given.on(0),
            scope: given.scope(1),
        },
        "ChangeCab" => C::ChangeCab {
            direction: given.whole(0),
        },
        "SetAnPos" => C::SetAnPos {
            position: given.number(0),
        },
        "ShuntMode" => C::ShuntMode { on: given.on(0) },
        "SetLightsPos" => C::SetLightsPos {
            position: given.whole(0),
        },
        "SetDimmerPosition" => C::SetDimmerPosition {
            position: given.whole(0),
        },
        "SetRVentForceOn" => C::SetRVentForceOn { on: given.on(0) },
        "ForceLineContactorsOpen" => C::ForceLineContactorsOpen { on: given.on(0) },
        "SetIndependentPosition" => C::SetIndependentPosition {
            position: given.number(0),
        },
        "AssignLoad" => C::AssignLoad {
            name: words[0].to_owned(),
            amount: given.number(1) as f32,
        },
        "LoadStep" => C::LoadStep {
            amount: given.number(0) as f32,
        },
        "dizel_HeatSet" => C::DieselHeatSet {
            value: given.number(0) as f32,
        },
        "FillMainReservoir" => C::FillMainReservoir {
            pressure: given.number(0),
        },
        "FillPipe" | "FillMainPipe" => {
            let air = &mut rig.vehicle_mut(vehicle).state.air;
            let pipe = if operation == "FillPipe" {
                &mut air.brake_pipe
            } else {
                &mut air.main_pipe
            };
            pipe.reservoir.fill(given.number(0));
            pipe.pressure = given.number(0);
            return None;
        }
        // these two are no commands: the vehicle does them to itself
        "cabsignal_reset" => {
            // what the button does where there is one
            let security = &mut rig.vehicle_mut(vehicle).state.security;
            security.protection.security.reset_cab_signal();
            return None;
        }
        // of the device itself: the command of ours is the button, which does nothing with the reverser at 0
        "acknowledge_press" | "acknowledge_release" => {
            let security = &mut rig.vehicle_mut(vehicle).state.security.protection.security;
            if operation == "acknowledge_press" {
                security.acknowledge_press();
            } else {
                security.acknowledge_release();
            }
            return None;
        }
        "SandboxAuto" => {
            let (on, scope) = (given.on(0), given.scope(1));
            let work = |turn: &mut Turn<'_, '_>| sand::sandbox_auto(turn, on, scope);
            return rig.fleet.with_turn(vehicle, work).map(Ok);
        }
        "AddPulseForce" => {
            let (definition, state) = rig.vehicle_mut(vehicle).parts();
            return Some(Ok(pulse::add_pulse_force(definition, state, given.whole(0))));
        }
        "ForceEmptiness" => {
            rig.vehicle_mut(vehicle).state.air.brakes.distributor.empty();
            return None;
        }
        "SetBrakeStatus" => {
            let status = BrakeStatus::from_bits(given.whole(0) as u8).unwrap_or_default();
            rig.vehicle_mut(vehicle)
                .state
                .air
                .brakes
                .distributor
                .base_mut()
                .status = status;
            return None;
        }
        operation => panic!("the operation {operation} isn't here yet"),
    };
    Some(rig.fleet.command(vehicle, command))
}
