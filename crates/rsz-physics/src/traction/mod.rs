// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/traction.cpp, physics/components/drive.cpp
//! The main circuit and the traction motors. **Part A.**
//!
//! What is to be ported into this directory, each part in a file of its own (`mod.rs` keeps the start and the list below):
//!
//! | C++ | what |
//! | --- | --- |
//! | `traction.cpp` | everything: the currents and the forces of series motors, the ED brake with its regulator, the shunt relays, induction motors, the fuses, the blowers, `ShowCurrent`, `ShowEngineRotation`, `Momentum`, `MomentumF` |
//! | `drive.h`, `drive.cpp` | the drive of each kind of engine; a `match` on [`crate::VehicleDefinition::engine`] in the place of the virtual functions |
//! | `seriesmotor.h`, `inductionmotor.h` | built already in `rsz_dynamics` (`series_motor`, `induction_motor`): link them |
//! | `maincircuit.h` | the methods of the line breaker, the contactors and the relays; what they keep is in [`state`] |
//! | `excitationprotection.h`, `shuntcurrentrelay.h`, `shuntresistancerelay.h` | the methods; what they keep is in [`state`] |
//! | `dieselelectriccircuits.cpp`, `dieselelectricmaincircuit.h`, `groupedmotors/`, `sm41/`, `sp32/`, `st43/`, `st44/` | the circuits by their own parts, into [`circuits`]; what they keep, take and give is declared there |
//!
//! `UpdateEngineRevolutions`, `EngineRPMRatio` and the forces of the diesels are called through the drive but belong to
//! [`crate::diesel`]; the drive calls them there.

pub mod circuits;
pub(crate) mod num;
pub mod state;

use rsz_core::End;
use rsz_dynamics::induction_motor::InductionMotor;

use crate::definition::VehicleDefinition;
use crate::types::{Relays, Scope, TractionMode};
use crate::unported::unported;
use circuits::CircuitState;
use state::TractionState;

/// The motors and the main circuit of a vehicle as it is put down.
pub(crate) fn initial(definition: &VehicleDefinition) -> TractionState {
    let series = &definition.fiz.series;
    let mut state = TractionState {
        min_current: series.min_current_low,
        max_current: series.max_current_low,
        induction: definition.induction.as_ref().map(InductionMotor::new),
        circuit: definition
            .fiz
            .diesel_electric
            .circuit
            .as_ref()
            .map(CircuitState::new),
        ..TractionState::default()
    };
    state.tuhex.sum = series.tuhex.sum;
    state
}

unported! {
    steps {
        /// The voltage given to the motors in the step, into [`TractionState::engine_voltage`].
        "drive.cpp: TractionDrive::UpdateEngineVoltage" fn update_engine_voltage(dt: f64) -> () = ();
        /// The engine in the step: the automatic start of series motors, a diesel engine. Returns whether a relay clicked.
        "drive.cpp: TractionDrive::UpdateEngine" fn update_engine(dt: f64) -> bool = false;
        /// The tractive force of the vehicle \[N\], above 0 towards its front. Only called with a power in the definition.
        "traction.cpp: TractionForce" fn traction_force(dt: f64) -> f64 = 0.0;
        /// The blowers of the motors.
        "traction.cpp: MotorBlowersCheck" fn motor_blowers_check(dt: f64) -> () = ();
        /// The overload relay trips.
        "traction.cpp: FuseOff" fn fuse_off() -> () = ();
        /// How hard the electrodynamic brake is asked to brake, 0 to 1.
        "traction.cpp: DynamicBrakeRatio" fn dynamic_brake_ratio() -> f64 = 0.0;
        /// The row of the generator of a diesel-electric now.
        "traction.cpp: GeneratorPosition" fn generator_position() -> i32 = 0;
        /// The current of a series motor \[A\] at its revolutions \[1/s\] and the voltage of the circuit \[V\].
        "traction.cpp: Current" fn current(revolutions: f64, voltage: f64) -> f64 = 0.0;
        /// The shunt relays of a diesel-electric, by the voltage of the generator \[V\], the position of the controller \[0 to 1\]
        /// and the force asked for \[N\].
        "traction.cpp: ShuntFieldRelaysCheck" fn shunt_field_relays_check(voltage: f64, position_ratio: f64, demand: f64, dt: f64) -> () = ();
        /// Whether the overload relay is set to its high threshold.
        "traction.cpp: IsMotorOverloadRelayHighThresholdOn" fn overload_relay_high_threshold() -> bool = false;
        /// Whether the blower of the motors at an end has its power.
        "traction.cpp: MotorBlowerPowerIsAvailable" fn motor_blower_power_available(end: End) -> bool = false;
        /// Whether the source of the main circuit has its power, for the line breaker to close (`MainSwitchCheck`).
        "drive.cpp: TractionDrive::MainsPowerAvailable" fn mains_power_available() -> bool = false;
    }
    commands {
        /// [`crate::VehicleCommand::CurrentSwitch`].
        "traction.cpp: CurrentSwitch" fn current_switch(on: bool);
        /// [`crate::VehicleCommand::MaxCurrentSwitch`].
        "traction.cpp: MaxCurrentSwitch" fn max_current_switch(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::MinCurrentSwitch`].
        "traction.cpp: MinCurrentSwitch" fn min_current_switch(on: bool);
        /// [`crate::VehicleCommand::FuseOn`].
        "traction.cpp: FuseOn" fn fuse_on(scope: Scope);
        /// [`crate::VehicleCommand::RelayReset`].
        "traction.cpp: RelayReset" fn relay_reset(relays: Relays, scope: Scope);
        /// [`crate::VehicleCommand::UniversalResetButton`].
        "traction.cpp: UniversalResetButton" fn universal_reset_button(button: usize, scope: Scope);
        /// [`crate::VehicleCommand::CutOffEngine`].
        "traction.cpp: CutOffEngine" fn cut_off_engine();
        /// [`crate::VehicleCommand::EmergencyMotorsSwitch`].
        "traction.cpp: EmergencyMotorsSwitch" fn emergency_motors_switch(on: bool);
        /// [`crate::VehicleCommand::TractionModeSwitch`].
        "traction.cpp: TractionModeSwitch" fn traction_mode_switch(mode: TractionMode, scope: Scope);
        /// [`crate::VehicleCommand::DynamicBrakeSwitch`].
        "traction.cpp: DynamicBrakeSwitch" fn dynamic_brake_switch(on: bool);
        /// [`crate::VehicleCommand::IncDynamicBrakeLevel`].
        "traction.cpp: IncDynamicBrakeLevel" fn inc_dynamic_brake_level(speed: f32);
        /// [`crate::VehicleCommand::DecDynamicBrakeLevel`].
        "traction.cpp: DecDynamicBrakeLevel" fn dec_dynamic_brake_level(speed: f32);
        /// [`crate::VehicleCommand::DynamicBrakeLevelSet`].
        "traction.cpp: DynamicBrakeLevelSet" fn dynamic_brake_level_set(position: f64);
        /// [`crate::VehicleCommand::MotorBlowersSwitch`].
        "traction.cpp: MotorBlowersSwitch" fn motor_blowers_switch(on: bool, end: End, scope: Scope);
        /// [`crate::VehicleCommand::MotorBlowersSwitchOff`].
        "traction.cpp: MotorBlowersSwitchOff" fn motor_blowers_switch_off(on: bool, end: End, scope: Scope);
        /// [`crate::VehicleCommand::SwitchInverter`].
        "inductionmotor.h: SwitchInverter" fn switch_inverter(index: usize, on: bool);
    }
}
