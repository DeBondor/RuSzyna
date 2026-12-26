// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (scenario_panel::render), application/driverhints.cpp
//! The steps the computer driver would do now, for a person who drives: in words, with the command which does each and the control
//! in the cab.

use rsz_ai::Hint;
use rsz_core::VehicleId;
use rsz_core::glam::Vec3;
use rsz_input::Command;
use rsz_launcher_core::text::Message;
use rsz_sim::Simulation;
use rsz_vehicle_def::cab::Control;

/// A place in a vehicle to be marked in the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    /// The vehicle.
    pub vehicle: VehicleId,
    /// Where, in its frame.
    pub place: Vec3,
}

/// A step still to be done.
#[derive(Clone, Debug, PartialEq)]
pub struct StepFact {
    /// Which one: the same as long as it waits.
    pub hint: Hint,
    /// What to do.
    pub name: Message,
    /// The commands which do it, the best one first. None where one waits, or where the hands have no part in it.
    pub commands: &'static [Command],
    /// The control which does it in this cab.
    pub mark: Option<Mark>,
}

/// The commands a person does a step with, the one which only does this before those which go back and forth.
pub fn commands_of(hint: Hint) -> &'static [Command] {
    use Command as C;
    use Hint as H;
    match hint {
        H::BatteryOn => &[C::BatteryEnable, C::BatteryToggle],
        H::BatteryOff => &[C::BatteryDisable, C::BatteryToggle],
        H::RadioOn => &[C::RadioEnable, C::RadioToggle],
        H::RadioOff => &[C::RadioDisable, C::RadioToggle],
        H::RadioFuseOn => &[C::RadioFuseEnable, C::RadioFuseToggle],
        H::RadioChannel => &[C::RadioChannelIncrease, C::RadioChannelDecrease],
        H::OilPumpOn => &[C::OilPumpEnable, C::OilPumpToggle, C::OilFuelPumpToggle],
        H::OilPumpOff => &[C::OilPumpDisable, C::OilPumpToggle, C::OilFuelPumpToggle],
        H::FuelPumpOn => &[C::FuelPumpEnable, C::FuelPumpToggle, C::OilFuelPumpToggle],
        H::FuelPumpOff => &[C::FuelPumpDisable, C::FuelPumpToggle, C::OilFuelPumpToggle],
        H::PantographAirFromMain | H::PantographAirFromCompressor => &[C::PantographCompressorValveToggle],
        H::PantographCompressorOn | H::PantographCompressorOff => &[C::PantographCompressorActivate],
        H::PantographsValveOn => &[C::PantographValvesUpdate],
        H::PantographsValveOff => &[C::PantographValvesOff],
        H::FrontPantographUp => &[C::PantographRaiseFront, C::PantographToggleFront],
        H::FrontPantographDown => &[C::PantographLowerFront, C::PantographToggleFront],
        H::RearPantographUp => &[C::PantographRaiseRear, C::PantographToggleRear],
        H::RearPantographDown => &[C::PantographLowerRear, C::PantographToggleRear],
        H::ConverterOn => &[C::ConverterEnable, C::ConverterToggle],
        H::ConverterOff => &[C::ConverterDisable, C::ConverterToggle],
        H::ConverterRelayReset => &[C::ConverterOverloadRelayReset],
        H::GroundRelayReset => &[C::MotorOverloadRelayReset, C::UniversalRelayReset1],
        H::MotorRelayReset => &[C::MotorOverloadRelayReset],
        H::LineBreakerClose => &[C::LineBreakerClose, C::LineBreakerToggle],
        H::LineBreakerOpen => &[C::LineBreakerOpen, C::LineBreakerToggle],
        H::CompressorOn => &[C::CompressorEnable, C::CompressorToggle],
        H::CompressorOff => &[C::CompressorDisable, C::CompressorToggle],
        H::FrontBlowersOn | H::FrontBlowersOff => &[C::MotorBlowersToggleFront],
        H::RearBlowersOn | H::RearBlowersOff => &[C::MotorBlowersToggleRear],
        H::SpringBrakeOn => &[C::SpringBrakeEnable, C::SpringBrakeToggle],
        H::SpringBrakeOff => &[C::SpringBrakeDisable, C::SpringBrakeToggle],
        H::HandBrakeOn => &[C::ManualBrakeIncrease],
        H::HandBrakeOff => &[C::ManualBrakeDecrease],
        H::ControllerToIdle | H::ControllerToSeries | H::ControllerToZero | H::PowerLess => {
            &[C::MasterControllerDecrease, C::JointControllerSet]
        }
        H::ControllerUnlockReverser => &[C::MasterControllerDecrease],
        H::PowerMore | H::BuffersCompress => &[C::MasterControllerIncrease, C::JointControllerSet],
        H::SecondControllerToZero => &[C::SecondControllerDecrease],
        H::WaterHeaterOn => &[C::WaterHeaterEnable, C::WaterHeaterToggle],
        H::WaterHeaterOff => &[C::WaterHeaterDisable, C::WaterHeaterToggle],
        H::WaterHeaterBreakerOn => &[C::WaterHeaterBreakerClose, C::WaterHeaterBreakerToggle],
        H::WaterHeaterBreakerOff => &[C::WaterHeaterBreakerOpen, C::WaterHeaterBreakerToggle],
        H::WaterPumpOn => &[C::WaterPumpEnable, C::WaterPumpToggle],
        H::WaterPumpOff => &[C::WaterPumpDisable, C::WaterPumpToggle],
        H::WaterPumpBreakerOn => &[C::WaterPumpBreakerClose, C::WaterPumpBreakerToggle],
        H::WaterPumpBreakerOff => &[C::WaterPumpBreakerOpen, C::WaterPumpBreakerToggle],
        H::WaterCircuitsLinkOn => &[C::WaterCircuitsLinkEnable, C::WaterCircuitsLinkToggle],
        H::WaterCircuitsLinkOff => &[C::WaterCircuitsLinkDisable, C::WaterCircuitsLinkToggle],
        H::TrainBrakeUnlockPipe | H::TrainBrakeRelease | H::BrakeLess | H::BrakesRelease => {
            &[C::TrainBrakeDecrease, C::TrainBrakeSet]
        }
        H::TrainBrakeApply | H::BrakeMore | H::BrakeLap => &[C::TrainBrakeIncrease, C::TrainBrakeSet],
        H::IndependentBrakeApply => &[C::IndependentBrakeIncrease, C::IndependentBrakeSet],
        H::IndependentBrakeRelease => &[C::IndependentBrakeDecrease, C::IndependentBrakeSet],
        H::DirectionForward => &[C::ReverserIncrease, C::ReverserForward],
        H::DirectionBackward => &[C::ReverserDecrease, C::ReverserBackward],
        H::DirectionOther | H::DirectionNone => &[C::ReverserDecrease, C::ReverserNeutral],
        H::SandOn | H::SandOff => &[C::SandboxActivate],
        H::DoorLocksOn => &[C::DoorLockToggle],
        H::DepartureSignalOn | H::DepartureSignalOff => &[C::DepartureAnnounce],
        H::RightDoorsOpen => &[C::DoorOpenRight, C::DoorToggleRight],
        H::RightDoorsClose => &[C::DoorCloseRight, C::DoorToggleRight],
        H::LeftDoorsOpen => &[C::DoorOpenLeft, C::DoorToggleLeft],
        H::LeftDoorsClose => &[C::DoorCloseLeft, C::DoorToggleLeft],
        H::RightDoorsPermit | H::RightDoorsForbid => &[C::DoorPermitRight],
        H::LeftDoorsPermit | H::LeftDoorsForbid => &[C::DoorPermitLeft],
        H::DoorStepsOn | H::DoorStepsOff => &[C::DoorStepToggle],
        H::HornOn => &[C::HornLowActivate, C::HornHighActivate],
        H::TrainLightsOn => &[C::CompartmentLightsEnable, C::CompartmentLightsToggle],
        H::TrainLightsOff => &[C::CompartmentLightsDisable, C::CompartmentLightsToggle],
        H::TrainHeatingOn => &[C::HeatingEnable, C::HeatingToggle],
        H::TrainHeatingOff => &[C::HeatingDisable, C::HeatingToggle],
        H::AcknowledgeAlerter => &[C::AlerterAcknowledge],
        H::AcknowledgeCabSignal => &[C::CabSignalAcknowledge, C::AlerterAcknowledge],
        H::AdapterAttach => &[C::NearestCarCouplerAdapterAttach],
        H::AdapterRemove => &[C::NearestCarCouplerAdapterRemove],
        H::AntiSlip => &[C::WheelSpinBrakeActivate],
        H::HeadLampsPc1 | H::HeadLampsPc2 | H::ShuntLampsTb1 | H::LampsOff => &[
            C::HeadlightToggleUpper,
            C::LightsPresetActivateNext,
            C::HeadlightToggleLeft,
        ],
        H::TailLampsPc5 => &[C::RedMarkerToggleRearLeft, C::RedMarkersToggle],
        H::ReleaserOn | H::ReleaserOff => &[C::IndependentBrakeBailOff],
        H::CabActivate => &[C::CabActivationEnable, C::CabActivationToggle],
        H::CabDeactivate => &[C::CabActivationDisable, C::CabActivationToggle],
        H::HornOff
        | H::WaitTemperature
        | H::WaitPressure
        | H::WaitPantographPressure
        | H::WaitBrakeCharge
        | H::WaitLoadExchange
        | H::WaitDepartureTime
        | H::WaitConductor => &[],
    }
}

/// The words of a step with its number.
fn name(hint: Hint, parameter: f32) -> Message {
    let text = rsz_ai::texts::find(hint.text_key());
    let number = if parameter.fract() == 0.0 {
        format!("{parameter:.0}")
    } else {
        format!("{parameter:.1}")
    };
    let fill = |text: Option<&str>| text.unwrap_or(hint.text_key()).replace("{0}", &number);
    Message {
        key: hint.text_key().to_owned(),
        pl: fill(text.map(|text| text.polish)),
        en: fill(text.map(|text| text.english)),
    }
}

/// Where the control of a cab is, for a mark on it.
pub fn mark_on(simulation: &Simulation, vehicle: VehicleId, control: Control) -> Option<Mark> {
    let cab = &simulation.desks().get(vehicle)?.cab;
    // what is seen of it is some way from the point it turns about, so the middle of its shape is meant
    let kind = simulation.view().kind(vehicle);
    let seen = kind.as_ref().and_then(|kind| {
        let parts = kind.cabs().parts(cab.place());
        let gauge = cab.panel().gauge(control)?;
        gauge.submodels().find_map(|name| parts.place_of_lamp(name))
    });
    Some(Mark {
        vehicle,
        place: seen.or_else(|| cab.place_of(control))?,
    })
}

/// The control of the cab which gives one of the commands.
fn control_for(simulation: &Simulation, vehicle: VehicleId, commands: &[Command]) -> Option<Control> {
    let cab = &simulation.desks().get(vehicle)?.cab;
    let controls: Vec<Control> = cab.controls().collect();
    let gives = |command: &Command| {
        let has = |control: &&Control| rsz_cab::hands::commands_of(**control).contains(&Some(*command));
        controls.iter().find(has).copied()
    };
    // a lever which is dragged has a command of its own for that
    let dragged = |command: &Command| match command {
        Command::MasterControllerIncrease | Command::MasterControllerDecrease => {
            Some(Command::MasterControllerSet)
        }
        Command::SecondControllerDecrease => Some(Command::SecondControllerSet),
        Command::TrainBrakeIncrease | Command::TrainBrakeDecrease => Some(Command::TrainBrakeSet),
        Command::IndependentBrakeIncrease | Command::IndependentBrakeDecrease => {
            Some(Command::IndependentBrakeSet)
        }
        _ => None,
    };
    commands
        .iter()
        .find_map(|command| gives(command).or_else(|| gives(&dragged(command)?)))
}

/// The steps which wait for the driver of a vehicle.
pub fn steps(simulation: &Simulation, vehicle: VehicleId) -> Vec<StepFact> {
    let Some(driver) = simulation.driver(vehicle).filter(|driver| driver.person) else {
        return Vec::new();
    };
    driver
        .hints
        .iter()
        .map(|waiting| {
            let commands = commands_of(waiting.hint);
            StepFact {
                hint: waiting.hint,
                name: name(waiting.hint, waiting.parameter),
                commands,
                mark: control_for(simulation, vehicle, commands)
                    .and_then(|control| mark_on(simulation, vehicle, control)),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_has_words_and_all_but_the_waiting_a_command() {
        for hint in Hint::ALL {
            let name = name(*hint, 3.0);
            assert!(!name.pl.contains('{') && !name.en.contains('{'), "{hint:?}");
            assert_ne!(name.en, hint.text_key(), "{hint:?}");
            let waits = name.en.starts_with("Wait") || *hint == Hint::HornOff;
            assert_eq!(commands_of(*hint).is_empty(), waits, "{hint:?}");
        }
        assert_eq!(name(Hint::RadioChannel, 5.0).pl, "Ustaw kanał radiowy 5");
    }
}
