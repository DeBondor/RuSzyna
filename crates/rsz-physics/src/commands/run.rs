// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/commands.cpp (RunCommand)
//! What a vehicle does with a command of the control cable. **Part E.**
//!
//! Each group of the commands is one function, asked in the order of the original. A group which knows the command does it
//! and sends it on with [`super::relay::send_ctrl_to_next`]; it returns whether that was done. What is to be ported here is the
//! rest of `commands.cpp`: the eleven groups, `DoorPermitCommand` and `DoorRemoteCommand`.

use rsz_vehicle_def::fiz::Couplings;

use super::wire::WireCommand;
use crate::fleet::Turn;
use crate::unported::unported;

/// Does a command of the control cable in this vehicle, and sends it on along the couplings (`RunCommand`). The second value is
/// the direction it goes in. Returns whether it was done; one which wasn't is tried again in the next step.
pub fn run_command(
    turn: &mut Turn<'_, '_>,
    command: WireCommand,
    value1: f64,
    value2: f64,
    couplings: Couplings,
    argument: &str,
) -> bool {
    type Group = fn(&mut Turn<'_, '_>, WireCommand, f64, f64, Couplings) -> Option<bool>;
    const GROUPS: [Group; 10] = [
        run_controller_command,
        run_relays_command,
        run_cab_command,
        run_brake_command,
        run_brake_equipment_command,
        run_auxiliaries_command,
        run_pumps_command,
        run_blowers_command,
        run_power_command,
        run_doors_command,
    ];
    GROUPS
        .iter()
        .find_map(|group| group(turn, command, value1, value2, couplings))
        .or_else(|| run_load_command(turn, command, value1, value2, argument))
        .unwrap_or(false)
}

unported! {
    steps {
        /// The controllers. None for a command of another group.
        "commands.cpp: RunControllerCommand" fn run_controller_command(command: WireCommand, value1: f64, value2: f64, couplings: Couplings) -> Option<bool> = None;
        /// The relays.
        "commands.cpp: RunRelaysCommand" fn run_relays_command(command: WireCommand, value1: f64, value2: f64, couplings: Couplings) -> Option<bool> = None;
        /// The reverser, the cab, the sand.
        "commands.cpp: RunCabCommand" fn run_cab_command(command: WireCommand, value1: f64, value2: f64, couplings: Couplings) -> Option<bool> = None;
        /// The brakes.
        "commands.cpp: RunBrakeCommand" fn run_brake_command(command: WireCommand, value1: f64, value2: f64, couplings: Couplings) -> Option<bool> = None;
        /// The spring brake, the compressor.
        "commands.cpp: RunBrakeEquipmentCommand" fn run_brake_equipment_command(command: WireCommand, value1: f64, value2: f64, couplings: Couplings) -> Option<bool> = None;
        /// The battery, the converter, the heating, the lights of the compartments.
        "commands.cpp: RunAuxiliariesCommand" fn run_auxiliaries_command(command: WireCommand, value1: f64, value2: f64, couplings: Couplings) -> Option<bool> = None;
        /// The pumps and the water heater.
        "commands.cpp: RunPumpsCommand" fn run_pumps_command(command: WireCommand, value1: f64, value2: f64, couplings: Couplings) -> Option<bool> = None;
        /// The blowers of the motors.
        "commands.cpp: RunBlowersCommand" fn run_blowers_command(command: WireCommand, value1: f64, value2: f64, couplings: Couplings) -> Option<bool> = None;
        /// The line breaker, the pantographs, the generator set.
        "commands.cpp: RunPowerCommand" fn run_power_command(command: WireCommand, value1: f64, value2: f64, couplings: Couplings) -> Option<bool> = None;
        /// The doors.
        "commands.cpp: RunDoorsCommand" fn run_doors_command(command: WireCommand, value1: f64, value2: f64, couplings: Couplings) -> Option<bool> = None;
        /// The load and the damage events of a scenery. The argument is the kind of the load.
        "commands.cpp: RunLoadCommand" fn run_load_command(command: WireCommand, value1: f64, value2: f64, argument: &str) -> Option<bool> = None;
    }
    commands {}
}
