// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/securitysystem.cpp, physics/components/atp.cpp
//! The vigilance device, the cab signal, the radio-stop and the train protection. **Part E.**
//!
//! `rsz_protection` has the devices; here they get what they read of the vehicle and their orders are carried out
//! ([`devices`]). The emergency brake itself is let into the brake pipe by [`crate::air`], which asks the devices.

pub mod devices;
pub mod state;

use rsz_protection::TrainProtection;

use crate::definition::VehicleDefinition;
use crate::unported::unported;
use state::SecurityState;

pub use devices::{
    acknowledge, atp_dmi, atp_radio, atp_read, cab_signal_reset, radiostop_switch, security_system_check,
    security_system_reset, set_cab_signal_lock, shp_event,
};

/// The protection of a vehicle as it is put down.
pub(crate) fn initial(definition: &VehicleDefinition) -> SecurityState {
    SecurityState {
        protection: TrainProtection::new(&definition.protection),
        ..SecurityState::default()
    }
}

unported! {
    steps {}
    commands {}
}
