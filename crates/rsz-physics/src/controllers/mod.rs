// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/controllers.cpp, physics/components/motordisconnector.h
//! The master controller, the reverser, the integrated controller and the speed control. **Part B.**
//!
//! What is to be ported into this directory:
//!
//! | C++ | what |
//! | --- | --- |
//! | `controllers.cpp` | `IncMainCtrl`, `DecMainCtrl` and what they call, `IncScndCtrl`, `DecScndCtrl`; the automatic start (`AutoRelay*`, `Camshaft*`, `MotorConnectorsCheck`, `LineContactorsInterlockReleased`); the integrated controller (`CheckEIMIC`, `EIMIC*`); the speed control (`CheckSpeedCtrl`, `SpeedCtrl*`) |
//! | `vehicle/fieldshunting.*` | the steps of the field shunting by the current, for the driver of the program; a separate file |
//! | `motordisconnector.h` | the powered axles on a part of the motors; what it keeps is in [`state`] |
//!
//! Done already, in [`positions`]: what a position of a controller means, which everybody asks.

pub mod positions;
pub mod state;

use rsz_vehicle_def::fiz::AutoRelay;

use crate::definition::VehicleDefinition;
use crate::unported::unported;
use state::{ControllerState, MotorDisconnector, SpeedControlState};

/// The controllers of a vehicle as it is put down: the master controller where it gives no power.
pub(crate) fn initial(definition: &VehicleDefinition) -> ControllerState {
    let control = &definition.fiz.control;
    ControllerState {
        main: positions::no_power(definition),
        auto_relay: control.auto_relay == AutoRelay::Always,
        speed_control: SpeedControlState {
            manual_override: control.speed_control.manual_override,
            brake_intervention: control.speed_control.brake_intervention,
            desired_power: control.speed_control.initial_power,
            ..SpeedControlState::default()
        },
        disconnector: MotorDisconnector { on: false, powered_axles: definition.fiz.wheels.powered_axles },
        ..ControllerState::default()
    }
}

unported! {
    steps {
        /// The automatic start of series motors in the step. Returns whether a relay clicked.
        "controllers.cpp: AutoRelayCheck" fn auto_relay_check() -> bool = false;
        /// The line contactors of the vehicles without an automatic start.
        "controllers.cpp: MotorConnectorsCheck" fn motor_connectors_check() -> bool = false;
        /// What the integrated controller asks for, into [`state::IntegratedController::demand`]. Called for the driven
        /// vehicle of a train, once a frame.
        "controllers.cpp: CheckEIMIC" fn check_eimic(dt: f64) -> () = ();
        /// What the speed control lets the integrated controller ask for, into [`SpeedControlState::limit`].
        "controllers.cpp: CheckSpeedCtrl" fn check_speed_ctrl(dt: f64) -> () = ();
    }
    commands {
        /// [`crate::VehicleCommand::IncMainCtrl`].
        "controllers.cpp: IncMainCtrl" fn inc_main_ctrl(speed: i32);
        /// [`crate::VehicleCommand::DecMainCtrl`].
        "controllers.cpp: DecMainCtrl" fn dec_main_ctrl(speed: i32);
        /// [`crate::VehicleCommand::IncScndCtrl`].
        "controllers.cpp: IncScndCtrl" fn inc_scnd_ctrl(speed: i32);
        /// [`crate::VehicleCommand::DecScndCtrl`].
        "controllers.cpp: DecScndCtrl" fn dec_scnd_ctrl(speed: i32);
        /// [`crate::VehicleCommand::AutoRelaySwitch`].
        "controllers.cpp: AutoRelaySwitch" fn auto_relay_switch(on: bool);
        /// [`crate::VehicleCommand::SpeedCtrlSwitch`].
        "controllers.cpp: SpeedCtrlSwitch" fn speed_ctrl_switch(on: bool);
        /// [`crate::VehicleCommand::SpeedCtrlButton`].
        "controllers.cpp: SpeedCtrlButton" fn speed_ctrl_button(button: usize);
        /// [`crate::VehicleCommand::SpeedCtrlInc`].
        "controllers.cpp: SpeedCtrlInc" fn speed_ctrl_inc();
        /// [`crate::VehicleCommand::SpeedCtrlDec`].
        "controllers.cpp: SpeedCtrlDec" fn speed_ctrl_dec();
        /// [`crate::VehicleCommand::SpeedCtrlPowerInc`].
        "controllers.cpp: SpeedCtrlPowerInc" fn speed_ctrl_power_inc();
        /// [`crate::VehicleCommand::SpeedCtrlPowerDec`].
        "controllers.cpp: SpeedCtrlPowerDec" fn speed_ctrl_power_dec();
    }
}
