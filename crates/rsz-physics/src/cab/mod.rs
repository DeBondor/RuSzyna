// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/cab.cpp, physics/components/wipers.cpp
//! The cabs: who drives, the reverser, the horns, the mirrors, the wipers. **Part E.**
//!
//! What is to be ported into this directory:
//!
//! | C++ | what |
//! | --- | --- |
//! | `cab.cpp` | everything: the reverser (`DirectionForward`, `DirectionBackward`, `EIMDirectionChangeAllow`), the activation of the cabs, `ChangeCab`, `SoundingHorns`, `MirrorsFold`, `PulleeModeSwitch` |
//! | `wipers.h`, `wipers.cpp` | the wipers; what they keep is in [`state`]. The caller steps them once a frame (`TDynamicObject::update_wipers`) |

pub mod state;

use crate::definition::VehicleDefinition;
use crate::types::CabActions;
use crate::unported::unported;
use crate::vehicle::Placement;
use state::{CabState, WIPER_SWITCHES, WiperState};

/// The cabs of a vehicle as it is put down.
pub(crate) fn initial(definition: &VehicleDefinition, placement: &Placement) -> CabState {
    let control = &definition.fiz.control;
    let position = definition.fiz.wipers.default_position;
    CabState {
        occupied: placement.cab.signum(),
        automatic_activation: control.automatic_cab_activation,
        // the bits past the last action mean nothing
        inactive_actions: CabActions(u8::try_from(control.inactive_cab & 0xff).unwrap_or_default()),
        wipers: WiperState {
            selector: position,
            selectors: [position; WIPER_SWITCHES],
            ..WiperState::default()
        },
        ..CabState::default()
    }
}

unported! {
    steps {
        /// The wipers of the vehicle in a frame, with the air and the power they have now.
        "wipers.cpp: Update" fn update_wipers(dt: f64) -> () = ();
        /// The horns which sound now: those asked for, by the driver or by the emergency brake.
        "cab.cpp: SoundingHorns" fn sounding_horns() -> crate::types::Horns = crate::types::Horns::NONE;
    }
    commands {
        /// [`crate::VehicleCommand::DirectionForward`].
        "cab.cpp: DirectionForward" fn direction_forward();
        /// [`crate::VehicleCommand::DirectionBackward`].
        "cab.cpp: DirectionBackward" fn direction_backward();
        /// [`crate::VehicleCommand::CabActivisation`].
        "cab.cpp: CabActivisation" fn cab_activisation(enforce: bool);
        /// [`crate::VehicleCommand::CabDeactivisation`].
        "cab.cpp: CabDeactivisation" fn cab_deactivisation(enforce: bool);
        /// [`crate::VehicleCommand::CabActivisationAuto`].
        "cab.cpp: CabActivisationAuto" fn cab_activisation_auto(enforce: bool);
        /// [`crate::VehicleCommand::CabDeactivisationAuto`].
        "cab.cpp: CabDeactivisationAuto" fn cab_deactivisation_auto(enforce: bool);
        /// [`crate::VehicleCommand::ChangeCab`].
        "cab.cpp: ChangeCab" fn change_cab(direction: i32);
        /// [`crate::VehicleCommand::PulleeModeSwitch`].
        "cab.cpp: PulleeModeSwitch" fn pullee_mode_switch(on: bool);
        /// [`crate::VehicleCommand::StepWiperSelector`].
        "wipers.cpp: StepSelector" fn step_wiper_selector(wiper: Option<usize>, step: i32);
        /// [`crate::VehicleCommand::ToggleWiperCutOff`].
        "wipers.cpp: ToggleCutOff" fn toggle_wiper_cut_off(wiper: usize);
        /// [`crate::VehicleCommand::HoldWiperHandle`].
        "wipers.cpp: HoldHandle" fn hold_wiper_handle(wiper: usize, held: bool);
    }
}
