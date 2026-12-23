// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicle.h, physics/components/motordisconnector.h
//! The master controller, the reverser, the integrated controller and the speed control: what they keep from step to step.

use crate::types::state_macro::state;

state! {
    /// The controller which drives and brakes with one lever, of vehicles with induction motors (`eimic*`).
    pub struct IntegratedController {
        /// What the lever asks for, -1 the full braking, 1 the full power (`eimic`).
        pub demand: f64,
        /// What the vehicle goes by, the speed control counted in (`eimicReal`).
        pub effective: f64,
        /// The position of an analogue lever, 0 to 1 (`eimicAnalog`).
        pub analog: f64,
        /// The part of the next step of the controller covered so far, for `CtrlValStep` (`eimic_step_progress`).
        pub step_progress: f64,
        /// What it asks of the independent brake, 0 to 1 (`eim_localbrake`).
        pub local_brake: f64,
    }

    /// The speed control (`SpeedCtrlUnit`, `SpeedCtrlValue`, `eimicSpeedCtrl`).
    pub struct SpeedControlState {
        /// Switched on (`SpeedCtrlUnit.IsActive`).
        pub active: bool,
        /// Starting the vehicle (`SpeedCtrlUnit.Start`).
        pub starting: bool,
        /// The controller of the driver overrides it; starts with the value of the definition
        /// (`SpeedCtrlUnit.ManualStateOverride`).
        pub manual_override: bool = true,
        /// It may use the brakes; starts with the value of the definition (`SpeedCtrlUnit.BrakeIntervention`).
        pub brake_intervention: bool,
        /// It brakes the train with the air brake (`SpeedCtrlUnit.BrakeInterventionBraking`).
        pub intervention_braking: bool,
        /// It releases the air brake again (`SpeedCtrlUnit.BrakeInterventionUnbraking`).
        pub intervention_releasing: bool,
        /// Waits until the driver takes the hand off the controller (`SpeedCtrlUnit.Standby`).
        pub standby: bool,
        /// Holds the standing train (`SpeedCtrlUnit.Parking`).
        pub parking: bool,
        /// The speed the driver chose \[km/h\] (`SpeedCtrlUnit.DesiredVelocity`).
        pub desired_speed: f64,
        /// The most power it may use, 0 to 1; starts with the value of the definition (`SpeedCtrlUnit.DesiredPower`).
        pub desired_power: f64 = 1.0,
        /// The speed it holds \[km/h\], 0 with none (`SpeedCtrlValue`).
        pub speed: f64,
        /// The speed about to be held, until its delay has passed \[km/h\] (`NewSpeed`).
        pub new_speed: f64,
        /// How long since the driver changed it \[s\] (`SpeedCtrlTimer`).
        pub timer: f64,
        /// What it lets the integrated controller ask for, -1 to 1 (`eimicSpeedCtrl`).
        pub limit: f64 = 1.0,
        /// The error of the speed summed up (`eimicSpeedCtrlIntegral`).
        pub integral: f64,
    }

    /// The switch which takes a part of the motors out (`MotorDisconnector`).
    pub struct MotorDisconnector {
        /// The vehicle runs on a part of its motors.
        pub on: bool,
        /// The powered axles which work now, the ones of the definition or `PoweredAxlesEmergency` (`NPoweredAxles`).
        pub powered_axles: i32,
    }

    /// The controllers.
    pub struct ControllerState {
        /// The position of the master controller (`MainCtrlPos`).
        pub main: i32,
        /// The position of the second controller (`ScndCtrlPos`).
        pub second: i32,
        /// Where the camshaft or the contactors of the master controller are, a row of `RList` or of `WWList`
        /// (`MainCtrlActualPos`).
        pub main_actual: i32,
        /// Where the ones of the second controller are, a row of `MotorParam` (`ScndCtrlActualPos`).
        pub second_actual: i32,
        /// The reverser, as seen from the active cab: 1 forward, 0 neutral, -1 back (`DirActive`).
        pub direction: i32,
        /// The way the vehicle is to go: 1 towards its front, -1 towards its rear (`DirAbsolute`).
        pub direction_absolute: i32,
        /// The start waits on the first position (`DelayCtrlFlag`).
        pub waits_on_first: bool,
        /// The automatic start is on; starts with that of the definition (`AutoRelayFlag`).
        pub auto_relay: bool,
        /// The position of an analogue master controller, 0 to 1 (`AnPos`). Of a diesel engine with a shaft and an additional gear
        /// for shunting, the ratio of that gear: starts with that of the definition.
        pub analog: f64,
        /// The shunting mode is on (`ShuntMode`).
        pub shunt_mode: bool,
        /// It may be on: the definition has one, and the blending of the brakes lets it (`ShuntModeAllow`).
        pub shunt_mode_allowed: bool,
        /// The controller with one lever for driving and braking.
        pub integrated: IntegratedController,
        /// The speed control.
        pub speed_control: SpeedControlState,
        /// The switch taking motors out.
        pub disconnector: MotorDisconnector,
    }
}
