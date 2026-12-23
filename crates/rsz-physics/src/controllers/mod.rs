// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/controllers.cpp, physics/components/motordisconnector.h
//! The master controller, the reverser, the integrated controller and the speed control. **Part B.**
//!
//! | module | what it does |
//! | --- | --- |
//! | [`positions`] | what a position of a controller means, which everybody asks |
//! | [`rows`] | the rows of the tables of the definition by a position |
//! | [`main`], [`second`] | the notches of the two controllers, by the kind of the engine; the switch of the automatic start |
//! | [`auto_relay`], [`connectors`] | the start of series motors: the line contactors, the camshaft, the field shunting |
//! | [`integrated`], [`universal_steps`] | the controller with one lever for the drive and the brake |
//! | [`speed_control`] | the speed control with its regulator |
//! | [`field_shunting`] | who shunts the field of a diesel-electric |
//! | [`disconnector`] | a diesel-electric on a part of its motors |

pub mod auto_relay;
#[cfg(test)]
mod characterisation;
pub mod connectors;
#[cfg(test)]
mod demand_tests;
#[cfg(test)]
mod differential;
pub mod disconnector;
pub mod field_shunting;
pub mod integrated;
pub mod main;
#[cfg(test)]
pub(crate) mod originals;
pub mod positions;
pub mod rows;
pub mod second;
pub mod speed_control;
pub mod state;
#[cfg(test)]
mod tests;
pub mod universal_steps;

use rsz_vehicle_def::fiz::AutoRelay;

use crate::definition::VehicleDefinition;
use state::{ControllerState, MotorDisconnector, SpeedControlState};

pub use auto_relay::auto_relay_check;
pub use connectors::motor_connectors_check;
pub use integrated::check_eimic;
pub use main::{dec_main_ctrl, inc_main_ctrl};
pub use second::{auto_relay_switch, dec_scnd_ctrl, inc_scnd_ctrl};
pub use speed_control::{
    check_speed_ctrl, speed_ctrl_button, speed_ctrl_dec, speed_ctrl_inc, speed_ctrl_power_dec,
    speed_ctrl_power_inc, speed_ctrl_switch,
};

/// The parts of the controllers which aren't written yet: none.
pub const UNPORTED: &[&str] = &[];

/// The controllers of a vehicle as it is put down: the master controller where it gives no power.
pub(crate) fn initial(definition: &VehicleDefinition) -> ControllerState {
    let control = &definition.fiz.control;
    ControllerState {
        main: positions::no_power(definition),
        auto_relay: control.auto_relay == AutoRelay::Always,
        shunt_mode_allowed: definition.fiz.engine.shunt_mode,
        // the ratio of the additional gear of a shunter with a shaft is kept here too
        analog: definition.fiz.engine.shunt_mode_ratio,
        speed_control: SpeedControlState {
            manual_override: control.speed_control.manual_override,
            brake_intervention: control.speed_control.brake_intervention,
            ..SpeedControlState::default()
        },
        disconnector: MotorDisconnector {
            on: false,
            powered_axles: definition.fiz.wheels.powered_axles,
        },
        ..ControllerState::default()
    }
}
