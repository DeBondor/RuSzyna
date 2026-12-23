// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/pneumatics.cpp, physics/components/airsupply.h, physics/components/braking.h
//! The compressor, the pipes along the train and the brakes. **Part D.**
//!
//! What is to be ported into this directory:
//!
//! | C++ | what |
//! | --- | --- |
//! | `pneumatics.cpp`: brakes | `UpdateBrakePressure`, `UpdateLocalBrakeValve`, `UpdateMainValve`, `UpdateEmergencyValve`, `UpdateDistributorSettings`, `UpdateEPBrake`, `UpdateSpringBrake`, `EPBrakeControlPowered`, `UpdateStopBrakeRelease` |
//! | `pneumatics.cpp`: pipes | `UpdatePipePressure`, `UpdateScndPipePressure`, `GetDVc`, `GetScndDVc`, `UpdatePipeCouplers` with `hosetrains.h`: [`exchange_through_hoses`] is called once a step for a whole group of vehicles |
//! | `pneumatics.cpp`: levers | `BrakeLevelSet`, `BrakeLevelAdd`, `Inc/DecBrakeLevelOld`, `Inc/DecLocalBrakeLevel`, the switches of the EP, spring, universal and anti-slip brakes, the releaser, the delays, the alarm chain |
//! | `airsupply.h` | `CompressorCheck`, `CompressorSwitch`, `ChangeCompressorPreset`, the pressures of the cab in use (`SelectCab`) |
//! | `braking.h` | the methods; what they keep is in [`state`] |
//! | `physics/consistbraking.*`, `vehicle/dynamic/update.cpp` (`distributeInductionBraking`) | the blending of the brakes along a train: built already as `rsz_brakes::ConsistBlending`, link it as [`distribute_induction_braking`] |
//!
//! Done already: [`levers`] (the ratios of the levers and the hand brake) and [`load_setting`] (the setting by the load), as
//! the body and the start of a vehicle need them. Of the distributors, handles and pipes `rsz_brakes` has the models; what
//! the definition gives them is in [`crate::definition::BrakeDefinition`].

pub mod levers;
pub mod load_setting;
pub mod state;

use rsz_brakes::{BrakeDelays, Reservoir};
use rsz_vehicle_def::fiz::HandleKind;

use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::types::Scope;
use crate::unported::unported;
use state::{AirState, AirSupply, BrakeState, Compressor, ElectrodynamicBrake, SpringBrake, TrainPipe};

/// The air and the brakes of a vehicle before it is filled (`CreateBrakeValve`, `CreateBrakeHandles`, `CreateBrakePipes`);
/// [`crate::Vehicle::new`] fills it.
pub(crate) fn initial(definition: &VehicleDefinition) -> AirState {
    let fiz = &definition.fiz;
    let compressor = &fiz.air.compressor;
    let pipe = || TrainPipe {
        reservoir: definition.brakes.make_pipe(),
        ..TrainPipe::default()
    };
    AirState {
        supply: AirSupply {
            compressor: Compressor {
                preset: if compressor.preset_positions > 0 {
                    compressor.default_preset
                } else {
                    0
                },
                min_pressure: compressor.min_pressure,
                max_pressure: compressor.max_pressure,
                ..Compressor::default()
            },
            ..AirSupply::default()
        },
        brake_pipe: pipe(),
        main_pipe: pipe(),
        brakes: BrakeState {
            distributor: Box::new(definition.brakes.make_distributor()),
            handle: Box::new(definition.brakes.make_handle()),
            independent_handle: Box::new(definition.brakes.make_independent_handle(
                fiz.brakes.max_cylinder_pressure.local,
                definition.is_multiple_unit(),
            )),
            load_setting: i32::from(fiz.brakes.load_dependent),
            lever_ratio: fiz.brakes.cylinders.lever_ratio[0],
            electrodynamic: ElectrodynamicBrake {
                resistance: fiz.brakes.dynamic.resistance,
                ..ElectrodynamicBrake::default()
            },
            spring: SpringBrake {
                cylinder: Reservoir::new(fiz.brakes.spring.volume),
                connected: fiz.brakes.spring.present,
                ready: fiz.brakes.spring.present,
                ..SpringBrake::default()
            },
            ..BrakeState::default()
        },
    }
}

/// The pressure of the main reservoir by the air in it (`AirSupply::UpdatePressure`). A vehicle without one has no working
/// compressor.
pub fn update_main_reservoir_pressure(turn: &mut Turn<'_, '_>) {
    let own = turn.own();
    let volume = own.definition.fiz.air.main_reservoir_volume;
    let supply = &mut own.state.air.supply;
    if volume > 0.0 {
        supply.main_reservoir_pressure = supply.compressed_volume / volume;
    } else {
        supply.main_reservoir_pressure = 0.0;
        supply.compressor.running = false;
    }
}

/// Whether the vehicle has a handle for the train brake, without which a command to it does nothing.
pub fn has_handle(definition: &VehicleDefinition) -> bool {
    definition.fiz.brakes.handle != HandleKind::NoHandle
}

unported! {
    steps {
        /// The compressor with its governor. Only called with a main reservoir.
        "pneumatics.cpp: CompressorCheck" fn compressor_check(dt: f64) -> () = ();
        /// The distributor and the brake cylinders.
        "pneumatics.cpp: UpdateBrakePressure" fn update_brake_pressure(dt: f64) -> () = ();
        /// The brake pipe of this vehicle with the driver's valve, the emergency valve and the independent brake. It leaves
        /// the exchange with its neighbours to [`exchange_through_hoses`] ([`TrainPipe::couplers_pending`]).
        "pneumatics.cpp: UpdatePipePressure" fn update_pipe_pressure(dt: f64) -> () = ();
        /// The main reservoir pipe of this vehicle.
        "pneumatics.cpp: UpdateScndPipePressure" fn update_scnd_pipe_pressure(dt: f64) -> () = ();
        /// The air which goes through the hoses of a whole group of coupled vehicles, once a step after all of them were
        /// stepped. Called in the turn of the first of them; the others are in [`Turn::group_mut`].
        "pneumatics.cpp: UpdatePipeCouplers" fn exchange_through_hoses(dt: f64) -> () = ();
        /// The wheels slip: the anti-slip brake lets the pressure go. Returns whether it did.
        "pneumatics.cpp: AntiSlippingBrake" fn anti_slipping_brake() -> bool = false;
        /// The blending of the electrodynamic and the electropneumatic brakes of a train of induction motor vehicles, once a
        /// frame for the vehicle driven from.
        "update.cpp: distributeInductionBraking" fn distribute_induction_braking(dt: f64) -> () = ();
    }
    commands {
        /// [`crate::VehicleCommand::BrakeLevelSet`].
        "pneumatics.cpp: BrakeLevelSet" fn brake_level_set(position: f64);
        /// [`crate::VehicleCommand::BrakeLevelAdd`].
        "pneumatics.cpp: BrakeLevelAdd" fn brake_level_add(delta: f64);
        /// [`crate::VehicleCommand::IncLocalBrakeLevel`].
        "pneumatics.cpp: IncLocalBrakeLevel" fn inc_local_brake_level(speed: f32);
        /// [`crate::VehicleCommand::DecLocalBrakeLevel`].
        "pneumatics.cpp: DecLocalBrakeLevel" fn dec_local_brake_level(speed: f32);
        /// [`crate::VehicleCommand::BrakeReleaser`].
        "pneumatics.cpp: BrakeReleaser" fn brake_releaser(on: bool);
        /// [`crate::VehicleCommand::BrakeDelaySwitch`].
        "pneumatics.cpp: BrakeDelaySwitch" fn brake_delay_switch(setting: BrakeDelays);
        /// [`crate::VehicleCommand::EpFuseSwitch`].
        "pneumatics.cpp: EpFuseSwitch" fn ep_fuse_switch(on: bool);
        /// [`crate::VehicleCommand::SwitchEpBrake`].
        "pneumatics.cpp: SwitchEPBrake" fn switch_ep_brake(on: bool);
        /// [`crate::VehicleCommand::UniversalBrakeButton`].
        "pneumatics.cpp: UniversalBrakeButton" fn universal_brake_button(button: usize, on: bool);
        /// [`crate::VehicleCommand::AntiSlippingButton`].
        "pneumatics.cpp: AntiSlippingButton" fn anti_slipping_button();
        /// [`crate::VehicleCommand::AlarmChainSwitch`].
        "pneumatics.cpp: AlarmChainSwitch" fn alarm_chain_switch(on: bool);
        /// [`crate::VehicleCommand::SpringBrakeActivate`].
        "pneumatics.cpp: SpringBrakeActivate" fn spring_brake_activate(on: bool);
        /// [`crate::VehicleCommand::SpringBrakeShutOff`].
        "pneumatics.cpp: SpringBrakeShutOff" fn spring_brake_shut_off(on: bool);
        /// [`crate::VehicleCommand::SpringBrakeRelease`].
        "pneumatics.cpp: SpringBrakeRelease" fn spring_brake_release();
        /// [`crate::VehicleCommand::CompressorSwitch`].
        "pneumatics.cpp: CompressorSwitch" fn compressor_switch(on: bool, scope: Scope);
        /// [`crate::VehicleCommand::ChangeCompressorPreset`].
        "pneumatics.cpp: ChangeCompressorPreset" fn change_compressor_preset(change: i32, scope: Scope);
    }
}
