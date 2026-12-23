// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/doors.cpp
//! The doors, their steps and locks. **Part E.**
//!
//! - [`step`]: the doors in a step (`door_data::Update`), and how they stand for the lamp of the driver,
//! - [`fold`]: how a folding door moves,
//! - [`switches`]: what the cab and the passengers do with them.
//!
//! The load of the same C++ file is in [`crate::load`]; what the wings of the model do is for whoever draws them.

pub mod fold;
pub mod state;
pub mod step;
pub mod switches;

use crate::definition::VehicleDefinition;
use crate::unported::unported;
use state::DoorState;

pub use switches::{
    change_door_control_mode, change_door_permit_preset, closure_of, door_closure, door_closure_lamp,
    door_closure_lamp_lit, lock_doors, operate_doors, permit_door_step, permit_doors, permit_doors_local,
    signal_departure, update_doors,
};

/// The doors of a vehicle as it is put down: closed.
pub(crate) fn initial(definition: &VehicleDefinition) -> DoorState {
    DoorState {
        permit_preset: definition.fiz.doors.permit_preset,
        ..DoorState::default()
    }
}

unported! {
    steps {}
    commands {}
}
