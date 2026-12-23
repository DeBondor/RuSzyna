// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/fizsections.cpp, physics/components/fizparser.cpp, physics/components/airsupply.h
//! The air supply: the keys of `Brake:` about it, `CompressorStart` and `CompressorList:`.

use super::FizDef;
use super::line::Line;
use super::tables::Row;
use super::types::Start;
use crate::macros::{data, words};

words! {
    /// What drives the compressor.
    pub enum CompressorSupply {
        /// The converter, and it is switched on by hand.
        ConverterManual,
        /// The main circuit.
        MainCircuit "Main",
        /// The converter, always.
        Converter "Converter",
        /// The diesel engine.
        Engine "Engine",
        /// The converter of the vehicle coupled at the front.
        FrontUnitConverter "Coupler1",
        /// The converter of the vehicle coupled at the rear.
        RearUnitConverter "Coupler2",
    }
}

data! {
    /// Where the compressed air comes from and where it is kept.
    pub struct Air {
        /// The volume of the main reservoir [m3].
        pub main_reservoir_volume: f64,
        /// The base rate of the air leaking from the brakes; 0.001 is a litre a second.
        pub leak_rate: f64 = 0.01,
        /// The main compressor.
        pub compressor: Compressor,
    }

    /// The main compressor.
    pub struct Compressor {
        /// It starts below this pressure of the main reservoir [bar].
        pub min_pressure: f64,
        /// It stops above this pressure [bar].
        pub max_pressure: f64,
        /// `min_pressure` with the front cab occupied, if `cab_dependent`.
        pub min_pressure_cab_a: f64,
        /// `max_pressure` with the front cab occupied, if `cab_dependent`.
        pub max_pressure_cab_a: f64,
        /// `min_pressure` with the rear cab occupied.
        pub min_pressure_cab_b: f64,
        /// `max_pressure` with the rear cab occupied.
        pub max_pressure_cab_b: f64,
        /// The pressures follow the occupied cab.
        pub cab_dependent: bool,
        /// How fast it fills the main reservoir [m3/s].
        pub speed: f64,
        /// What drives it.
        pub supply: CompressorSupply,
        /// How long it waits after getting its power [s].
        pub start_delay: f64,
        /// The pressure over the top is let out of its tank at once.
        pub tank_valve: bool,
        /// How it is started.
        pub start: Start = Start::Manual,
        /// What the positions of its selector do, from position 1 on; see [`Compressor::preset`].
        pub presets: Vec<CompressorPreset>,
        /// The last position of the selector.
        pub preset_positions: i32,
        /// The position the selector starts at.
        pub default_preset: i32 = 1,
        /// The selector goes round.
        pub presets_wrap: bool,
    }

    /// What a position of the selector of the compressor does.
    pub struct CompressorPreset {
        /// The compressor may work; over 0 it may.
        pub allow: f64,
        /// The factor of `speed`.
        pub speed_factor: f64,
        /// The factor of the pressure it starts below.
        pub min_factor: f64,
        /// The factor of the pressure it stops above.
        pub max_factor: f64,
    }
}

impl Compressor {
    /// What the position of the selector does. At position 0 the compressor may not work; at one which isn't given
    /// everything is 0.
    pub fn preset(&self, position: i32) -> CompressorPreset {
        match usize::try_from(position) {
            Ok(0) => CompressorPreset {
                allow: 0.0,
                speed_factor: 1.0,
                min_factor: 1.0,
                max_factor: 1.0,
            },
            Ok(position) => self.presets.get(position - 1).cloned().unwrap_or_default(),
            Err(_) => CompressorPreset::default(),
        }
    }
}

/// The keys of `Brake:` about the air supply.
pub(super) fn brake_keys(air: &mut Air, line: &Line) {
    line.set(&mut air.main_reservoir_volume, "Vv");
    let compressor = &mut air.compressor;
    line.set(&mut compressor.min_pressure, "MinCP");
    line.set(&mut compressor.max_pressure, "MaxCP");
    line.set(&mut compressor.min_pressure_cab_b, "MinCP_B");
    line.set(&mut compressor.max_pressure_cab_b, "MaxCP_B");
    line.set(&mut compressor.tank_valve, "CompressorTankValve");
    line.set(&mut compressor.speed, "CompressorSpeed");
    compressor.supply = line.word("CompressorPower").unwrap_or_default();
    line.set(&mut compressor.start_delay, "CompressorStartDelay");
    if let Some(multiplier) = line.get::<f64>("AirLeakRate") {
        air.leak_rate = multiplier * 0.01;
    }

    if compressor.min_pressure_cab_b > 0.0 {
        compressor.min_pressure_cab_a = compressor.min_pressure;
        compressor.cab_dependent = true;
    } else {
        compressor.min_pressure_cab_b = compressor.min_pressure;
    }
    if compressor.max_pressure_cab_b > 0.0 {
        compressor.max_pressure_cab_a = compressor.max_pressure;
        compressor.cab_dependent = true;
    } else {
        compressor.max_pressure_cab_b = compressor.max_pressure;
    }
}

/// `CompressorList:`
pub(super) fn compressor_list(def: &mut FizDef, line: &Line) {
    let compressor = &mut def.air.compressor;
    line.set(&mut compressor.preset_positions, "Size");
    line.set(&mut compressor.presets_wrap, "Wrap");
    line.set(&mut compressor.default_preset, "Default");
}

/// A row of `CompressorList:`
pub(super) fn compressor_row(def: &mut FizDef, row: &mut Row, line: &mut usize) {
    if !row.has(4, "permission, speed factor, minimum factor and maximum factor") {
        return;
    }
    let preset = CompressorPreset {
        allow: row.number(),
        speed_factor: row.number(),
        min_factor: row.number(),
        max_factor: row.number(),
    };
    row.place(&mut def.air.compressor.presets, line, 8, |slot| *slot = preset);
}
