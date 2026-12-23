// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/securitysystem.cpp, physics/components/atp.cpp
//! The vigilance device, the cab signal, the radio-stop and the train protection. **Part E.**
//!
//! `rsz_protection` has the devices; here they get what they read of the vehicle and their orders are carried out. What is
//! to be ported into this directory:
//!
//! | C++ | what |
//! | --- | --- |
//! | `securitysystem.cpp` | `SecuritySystemCheck`: the inputs of the devices, the emergency brake, the horns, the pantographs lowered; `RadiostopSwitch`, `SecuritySystemReset` |
//! | `atp.cpp`, `atpunit.h` | the way of the telegrams and the messages to the devices, `AtpDmi` |

pub mod state;

use rsz_protection::TrainProtection;

use crate::definition::VehicleDefinition;
use crate::unported::unported;
use state::SecurityState;

/// The protection of a vehicle as it is put down.
pub(crate) fn initial(definition: &VehicleDefinition) -> SecurityState {
    SecurityState {
        protection: TrainProtection::new(&definition.protection),
        ..SecurityState::default()
    }
}

unported! {
    steps {
        /// The devices in a frame, and what they order. Called once a frame, at the end of the full step, with the time of the
        /// whole frame.
        "securitysystem.cpp: SecuritySystemCheck" fn security_system_check(frame: f64) -> () = ();
    }
    commands {
        /// [`crate::VehicleCommand::RadiostopSwitch`].
        "securitysystem.cpp: RadiostopSwitch" fn radiostop_switch(on: bool);
        /// [`crate::VehicleCommand::SecuritySystemReset`].
        "securitysystem.cpp: SecuritySystemReset" fn security_system_reset();
        /// [`crate::VehicleCommand::SecurityAcknowledgePress`] and [`crate::VehicleCommand::SecurityAcknowledgeRelease`].
        "securitysystem.cpp: acknowledge" fn acknowledge(pressed: bool);
        /// [`crate::VehicleCommand::CabSignalReset`].
        "securitysystem.cpp: cabsignal_reset" fn cab_signal_reset();
        /// [`crate::VehicleCommand::ShpEvent`].
        "securitysystem.cpp: set_cabsignal" fn shp_event();
        /// [`crate::VehicleCommand::SetCabSignalLock`].
        "securitysystem.cpp: set_cabsignal_lock" fn set_cab_signal_lock(on: bool);
        /// [`crate::VehicleCommand::AtpRead`].
        "atp.cpp: AtpRead" fn atp_read(telegram: &rsz_protection::Telegram);
        /// [`crate::VehicleCommand::AtpRadio`].
        "atp.cpp: AtpRadio" fn atp_radio(message: &rsz_protection::etcs::EtcsMessage);
        /// [`crate::VehicleCommand::AtpDmi`].
        "atp.cpp: AtpDmi" fn atp_dmi(request: &rsz_protection::etcs::DriverRequest);
    }
}
