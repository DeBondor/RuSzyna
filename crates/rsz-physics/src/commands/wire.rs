// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehiclecommand.h, physics/vehiclecommand.cpp
//! The commands which go along the control cable of a train, and which a scenery can give a vehicle by their names.
//!
//! These aren't what the cab or the network sends: that is [`crate::commands::VehicleCommand`]. A switch of the cab works
//! on its own vehicle and sends one of these to the next one, which does the same in turn.

use serde::{Deserialize, Serialize};

macro_rules! wire_commands {
    ($( $(#[$meta:meta])* $name:ident = $text:literal, )*) => {
        /// A command of the control cable (`VehicleCommand` of the original).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum WireCommand {
            $( $(#[$meta])* $name, )*
            /// A load is put in, the argument names it (`Load=`).
            Load,
            /// A load is taken out, the argument names it (`UnLoad=`).
            Unload,
            /// A name nobody knows: the command stays in the vehicle and is never done.
            Unknown,
        }

        impl WireCommand {
            /// Every command which goes by its bare name.
            pub const NAMED: &'static [Self] = &[ $( Self::$name, )* ];

            /// The name the scenery files write (`VehicleCommandName`), empty for an unknown one.
            pub fn name(self) -> &'static str {
                match self {
                    $( Self::$name => $text, )*
                    Self::Load => "Load=",
                    Self::Unload => "UnLoad=",
                    Self::Unknown => "",
                }
            }
        }
    };
}

wire_commands! {
    /// The position of the master controller.
    MainController = "MainCtrl",
    /// The position of the second controller.
    SecondaryController = "ScndCtrl",
    /// The power or the braking of the integrated controller, -1 to 1.
    IntegratedController = "EIMIC",
    /// The speed to hold \[km/h\].
    SpeedControl = "SpeedCntrl",
    /// The speed control holds the standing train.
    SpeedControlParking = "SpeedCtrlUnit.Parking",
    /// The reverser.
    Direction = "Direction",
    /// The automatic start.
    AutoRelaySwitch = "AutoRelaySwitch",
    /// The high threshold of the overload relay.
    MaxCurrentSwitch = "MaxCurrentSwitch",
    /// The high current of the automatic start.
    MinCurrentSwitch = "MinCurrentSwitch",
    /// Relays reset.
    RelayReset = "RelayReset",
    /// A cab switched on, seen along the train.
    CabActivation = "CabActivisation",
    /// The resonator of SHP.
    CabSignal = "CabSignal",
    /// The signal of departure.
    DepartureSignal = "DepartureSignal",
    /// The traction selector of a dual-mode vehicle.
    TractionMode = "TractionMode",
    /// The electropneumatic brake.
    Brake = "Brake",
    /// The emergency brake.
    EmergencyBrake = "Emergency_brake",
    /// The setting of the delay of the brake.
    BrakeDelay = "BrakeDelay",
    /// The releaser.
    BrakeReleaser = "BrakeReleaser",
    /// The spring brake.
    SpringBrakeActivate = "SpringBrakeActivate",
    /// The fuse of the electropneumatic brake.
    EpFuseSwitch = "EpFuseSwitch",
    /// The sand.
    Sandbox = "Sandbox",
    /// The automatic sanding allowed.
    SandboxAutoAllow = "SandboxAutoAllow",
    /// The compressor.
    CompressorSwitch = "CompressorSwitch",
    /// The preset of the compressor.
    CompressorPreset = "CompressorPreset",
    /// The converter.
    ConverterSwitch = "ConverterSwitch",
    /// The battery.
    BatterySwitch = "BatterySwitch",
    /// The line breaker.
    MainSwitch = "MainSwitch",
    /// The heating of the train.
    HeatingSwitch = "HeatingSwitch",
    /// The generator set.
    GensetSwitch = "GensetSwitch",
    /// The fuel of the generator set.
    GensetFuel = "GensetFuel",
    /// The limit of the current from the line \[A\], 0 for none. In the newer original only (feat/br189-physics).
    LineCurrentLimit = "LineCurrentLimit",
    /// The valve of a pantograph.
    PantographValve = "PantValve",
    /// The valve of all pantographs.
    PantographsValve = "PantsValve",
    /// All pantographs down.
    PantographsAllDown = "PantAllDown",
    /// The lights of the compartments.
    CompartmentLightsSwitch = "CompartmentLightsSwitch",
    /// The off switch of the lights of the compartments.
    CompartmentLightsSwitchOff = "CompartmentLightsSwitchOff",
    /// The breaker of the water pump.
    WaterPumpBreakerSwitch = "WaterPumpBreakerSwitch",
    /// The water pump.
    WaterPumpSwitch = "WaterPumpSwitch",
    /// The off switch of the water pump.
    WaterPumpSwitchOff = "WaterPumpSwitchOff",
    /// The breaker of the water heater.
    WaterHeaterBreakerSwitch = "WaterHeaterBreakerSwitch",
    /// The water heater.
    WaterHeaterSwitch = "WaterHeaterSwitch",
    /// The link of the water circuits.
    WaterCircuitsLinkSwitch = "WaterCircuitsLinkSwitch",
    /// The fuel pump.
    FuelPumpSwitch = "FuelPumpSwitch",
    /// The off switch of the fuel pump.
    FuelPumpSwitchOff = "FuelPumpSwitchOff",
    /// The oil pump.
    OilPumpSwitch = "OilPumpSwitch",
    /// The off switch of the oil pump.
    OilPumpSwitchOff = "OilPumpSwitchOff",
    /// The front motor blowers.
    MotorBlowersFrontSwitch = "MotorBlowersFrontSwitch",
    /// The off switch of the front motor blowers.
    MotorBlowersFrontSwitchOff = "MotorBlowersFrontSwitchOff",
    /// The rear motor blowers.
    MotorBlowersRearSwitch = "MotorBlowersRearSwitch",
    /// The off switch of the rear motor blowers.
    MotorBlowersRearSwitchOff = "MotorBlowersRearSwitchOff",
    /// Doors opened.
    DoorOpen = "DoorOpen",
    /// Doors closed.
    DoorClose = "DoorClose",
    /// Doors locked.
    DoorLock = "DoorLock",
    /// Who controls the doors.
    DoorMode = "DoorMode",
    /// Doors permitted to open.
    DoorPermit = "DoorPermit",
    /// The step of the doors.
    DoorStep = "DoorStep",
    /// Damage done or repaired.
    SetDamage = "SetDamage",
}

/// A command read from its text (`ParseVehicleCommand`): what it is and the name of the load after `Load=` and `UnLoad=`,
/// empty for any other. None for an empty text.
pub fn parse_wire_command(text: &str) -> Option<(WireCommand, String)> {
    if text.is_empty() {
        return None;
    }
    // Load= and UnLoad= begin the text, the name of the load follows
    for command in [WireCommand::Load, WireCommand::Unload] {
        if let Some(rest) = text.strip_prefix(command.name()) {
            return Some((command, load_name(rest)));
        }
    }
    let named = WireCommand::NAMED
        .iter()
        .copied()
        .find(|command| command.name() == text);
    Some((named.unwrap_or(WireCommand::Unknown), String::new()))
}

/// The name of the load after the `=`: up to the next space, as `extract_value()` takes it.
fn load_name(rest: &str) -> String {
    rest.trim_start_matches(' ')
        .split(' ')
        .next()
        .unwrap_or_default()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_read_back() {
        for command in WireCommand::NAMED {
            assert_eq!(
                parse_wire_command(command.name()),
                Some((*command, String::new()))
            );
        }
        assert_eq!(WireCommand::NAMED.len(), 57);
    }

    #[test]
    fn loads_carry_their_name() {
        assert_eq!(
            parse_wire_command("Load=coal"),
            Some((WireCommand::Load, "coal".into()))
        );
        assert_eq!(
            parse_wire_command("UnLoad= coal rest"),
            Some((WireCommand::Unload, "coal".into()))
        );
        assert_eq!(
            parse_wire_command("Load="),
            Some((WireCommand::Load, String::new()))
        );
        assert_eq!(
            parse_wire_command("Load=   "),
            Some((WireCommand::Load, String::new()))
        );
    }

    #[test]
    fn names_go_by_their_exact_letters() {
        assert_eq!(
            parse_wire_command("mainctrl"),
            Some((WireCommand::Unknown, String::new()))
        );
        assert_eq!(
            parse_wire_command("Load"),
            Some((WireCommand::Unknown, String::new()))
        );
        assert_eq!(parse_wire_command(""), None);
    }
}
