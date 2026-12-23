// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/cab.cpp, physics/components/wipers.cpp
//! The cabs: who drives, the reverser, the horns, the mirrors, the wipers. **Part E.**
//!
//! - [`driving`]: the reverser, the activation of the cabs, the vehicle hauled dead, the horns and the mirrors,
//! - [`plc`]: a program which runs in the vehicle,
//! - [`wipers`]: the wipers. The caller steps them once a frame ([`update_wipers`]).

pub mod driving;
pub mod plc;
pub mod state;
pub mod wipers;

use crate::definition::VehicleDefinition;
use crate::types::{CabActions, Horns};
use crate::unported::unported;
use crate::vehicle::Placement;
use state::{CabState, WIPER_SWITCHES, WiperState};

pub use driving::{
    cab_activisation, cab_activisation_auto, cab_deactivisation, cab_deactivisation_auto, change_cab,
    direction_backward, direction_forward, mirrors_fold, pullee_mode_switch, sounding_horns,
};
pub use wipers::{hold_wiper_handle, step_wiper_selector, toggle_wiper_cut_off, update_wipers};

/// The cabs of a vehicle as it is put down.
pub(crate) fn initial(definition: &VehicleDefinition, placement: &Placement) -> CabState {
    let control = &definition.fiz.control;
    let position = definition.fiz.wipers.default_position;
    CabState {
        occupied: placement.cab.signum(),
        automatic_activation: control.automatic_cab_activation,
        // the bits past the last action mean nothing
        inactive_actions: CabActions(u8::try_from(control.inactive_cab & 0xff).unwrap_or_default()),
        emergency_horns: Horns((control.security.emergency_brake_horns & 7) as u8),
        wipers: WiperState {
            selector: position,
            selectors: [position; WIPER_SWITCHES],
            ..WiperState::default()
        },
        ..CabState::default()
    }
}

unported! {
    steps {}
    commands {}
}
