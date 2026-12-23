// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/doors.cpp
//! The doors, their steps and locks. **Part E.**
//!
//! What is to be ported into this directory:
//!
//! | C++ | what |
//! | --- | --- |
//! | `doors.cpp` | the doors: `update_doors` and what it calls, `door_closure`, `door_closure_lamp_lit`, `doors_powered`, the switches. The load of the same file is in [`crate::load`] |
//! | `devices.h` (`door_data`), `vehicle/doorwings.h` | the methods; what they keep is in [`state`] |

pub mod state;

use crate::definition::VehicleDefinition;
use crate::types::{DoorClosure, Scope, Side};
use crate::unported::unported;
use state::DoorState;

/// The doors of a vehicle as it is put down: closed.
pub(crate) fn initial(definition: &VehicleDefinition) -> DoorState {
    DoorState {
        permit_preset: definition.fiz.doors.permit_preset,
        ..DoorState::default()
    }
}

unported! {
    steps {
        /// The doors and their steps move.
        "doors.cpp: update_doors" fn update_doors(dt: f64) -> () = ();
        /// How the doors of this vehicle stand, for the lamp of the driver.
        "doors.cpp: door_closure" fn door_closure() -> DoorClosure = DoorClosure::None;
        /// The permit of a side of this vehicle, by the control cable.
        "doors.cpp: PermitDoors_" fn permit_doors_local(side: Side, on: bool) -> () = ();
    }
    commands {
        /// [`crate::VehicleCommand::PermitDoors`].
        "doors.cpp: PermitDoors" fn permit_doors(side: Side, on: bool, scope: Scope);
        /// [`crate::VehicleCommand::ChangeDoorPermitPreset`].
        "doors.cpp: ChangeDoorPermitPreset" fn change_door_permit_preset(change: i32, scope: Scope);
        /// [`crate::VehicleCommand::PermitDoorStep`].
        "doors.cpp: PermitDoorStep" fn permit_door_step(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::ChangeDoorControlMode`].
        "doors.cpp: ChangeDoorControlMode" fn change_door_control_mode(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::OperateDoors`].
        "doors.cpp: OperateDoors" fn operate_doors(side: Side, open: bool, scope: Scope);
        /// [`crate::VehicleCommand::LockDoors`].
        "doors.cpp: LockDoors" fn lock_doors(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::SignalDeparture`].
        "doors.cpp: signal_departure" fn signal_departure(on: bool, scope: Scope);
    }
}
