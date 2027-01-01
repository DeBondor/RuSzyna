// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicle.h (SecuritySystem, atp, atpOrders)
//! The vigilance device, the cab signal, the radio-stop and the train protection: what they keep from step to step.

use rsz_protection::{ProtectionOutputs, TrainProtection};
use serde::{Deserialize, Serialize};

/// The protection of the vehicle.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SecurityState {
    /// The devices themselves (`SecuritySystem`, `atp`, `RadioStopFlag`), made from the definition.
    pub protection: TrainProtection,
    /// What they ordered in the last full step.
    pub outputs: ProtectionOutputs,
    /// The train interface lowered the pantographs for the ETCS (`atpOrders.pantographsDown`).
    pub pantographs_lowered: bool,
    /// A person drives, and works the screen of the ETCS (`AtpPersonDriving`).
    pub person_driving: bool,
    /// The device is locked by the test of the cab (`set_cabsignal_lock`).
    pub cab_signal_locked: bool,
    /// The most the traction may speed the vehicle up or slow it down with \[m/s²\], 0 for no limit (`accelerationCap`). The
    /// computer holds a road vehicle to it, whatever force its data gives; a person has all of it. It isn't in REF but in the newer
    /// MaSzyna (pull request 1040).
    pub acceleration_cap: f64,
}
