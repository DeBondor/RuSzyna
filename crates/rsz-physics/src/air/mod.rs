// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/pneumatics.cpp, physics/components/airsupply.h, physics/components/braking.h
//! The compressor, the pipes along the train and the brakes.
//!
//! | Module | From the C++ |
//! | --- | --- |
//! | [`compressor`] | `CompressorCheck`, `CompressorSwitch`, `ChangeCompressorPreset`, `AirCompressor` |
//! | [`controls`] | what the driver works: the driver's valve, the independent brake, the releaser, the delays, the EP brake, the buttons |
//! | [`levers`], [`load_setting`] | the hand brake and the ratios of the levers; the setting by the load |
//! | `valves` | the valves of a step: the independent brake, the driver's valve with the lock of the pipe, the emergency brake, what the distributor is told, the EP brake of the contacts |
//! | [`pipes`] | `UpdateBrakePressure`, `UpdatePipePressure`, `UpdateScndPipePressure` |
//! | [`spring`] | the spring brake |
//! | [`hoses`] | the air through the hoses along the whole train, once a step after all vehicles |
//! | [`blending`] | the electrodynamic and the electropneumatic brakes of a train of induction motor vehicles, once a frame |
//!
//! Of the distributors, the handles, the reservoirs and the blending `rsz_brakes` has the models; what the definition gives
//! them is in [`crate::definition::BrakeDefinition`].
//!
//! A step of a vehicle takes [`compressor_check`], [`update_brake_pressure`], [`update_pipe_pressure`] and
//! [`update_scnd_pipe_pressure`] in this order, with the circuits between them ([`crate::step`]); after all vehicles of a
//! group [`exchange_through_hoses`]. The force of the cylinders is in [`crate::body::braking`], the sand in
//! [`crate::body::sand`]. The horns take no air in the original, they only need some in the main pipe to sound.

pub mod blending;
pub mod compressor;
pub mod controls;
pub mod hoses;
pub mod levers;
pub mod load_setting;
pub mod pipes;
pub mod spring;
pub mod state;
mod valves;

use rsz_brakes::Reservoir;
use rsz_vehicle_def::fiz::{HandleKind, TrainKind};

use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
pub use blending::distribute_induction_braking;
pub use compressor::{change_compressor_preset, compressor_check, compressor_switch};
pub use controls::{
    alarm_chain_switch, anti_slipping_brake, anti_slipping_button, brake_delay_switch, brake_level_add,
    brake_level_set, brake_releaser, dec_local_brake_level, ep_fuse_switch, inc_local_brake_level,
    switch_ep_brake, universal_brake_button,
};
pub use hoses::{exchange_through_hoses, exchange_through_hoses_along};
pub use pipes::{update_brake_pressure, update_pipe_pressure, update_scnd_pipe_pressure};
pub use spring::{spring_brake_activate, spring_brake_release, spring_brake_shut_off};
use state::{AirState, AirSupply, BrakeState, Compressor, ElectrodynamicBrake, SpringBrake, TrainPipe};

/// The section of the pipes of a vehicle whose definition gives none, that of the narrow pipe.
const NARROW_PIPE: f64 = 0.507;

/// The section of the pipes along the train. Every vehicle read from a file has one, as in the original, but a definition made
/// in code may lack it, and a pipe without room has no pressure: 0 of 0 isn't a number, and spreads.
fn pipe_section(definition: &VehicleDefinition) -> f64 {
    let section = definition.fiz.brakes.pipe_section;
    if section > 0.0 { section } else { NARROW_PIPE }
}

/// The air and the brakes of a vehicle before it is filled (`CreateBrakeValve`, `CreateBrakeHandles`, `CreateBrakePipes`);
/// [`crate::Vehicle::new`] fills it.
pub(crate) fn initial(definition: &VehicleDefinition) -> AirState {
    let fiz = &definition.fiz;
    let compressor = &fiz.air.compressor;
    let pipe = || TrainPipe {
        reservoir: if fiz.brakes.pipe_section > 0.0 {
            definition.brakes.make_pipe()
        } else {
            Reservoir::new((definition.length().max(14.0) + 0.5) * NARROW_PIPE)
        },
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
        suspension_air: 0.0,
        brakes: BrakeState {
            distributor: Box::new(definition.brakes.make_distributor()),
            handle: Box::new(definition.brakes.make_handle()),
            independent_handle: Box::new(definition.brakes.make_independent_handle(
                fiz.brakes.max_cylinder_pressure.local,
                // that of an electric one only: a railcar has the slow valve of a locomotive
                definition.train_kind() == TrainKind::Emu,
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

/// The pressure of the air springs \[bar\] (`AirSuspension::Pressure`); none without them.
pub fn suspension_pressure(definition: &VehicleDefinition, air: &AirState) -> f64 {
    let volume = definition.fiz.air.suspension.volume;
    if volume > 0.0 {
        air.suspension_air / volume
    } else {
        0.0
    }
}

/// Whether the vehicle has a handle for the train brake, without which a command to it does nothing.
pub fn has_handle(definition: &VehicleDefinition) -> bool {
    definition.fiz.brakes.handle != HandleKind::NoHandle
}
