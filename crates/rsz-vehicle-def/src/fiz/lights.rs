// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/fizsections.cpp, physics/components/fizparser.cpp, physics/vehicle.h
//! The lights and the wipers: `LightsList:`, `DimmerList:` and `WiperList:`.

use super::FizDef;
use super::body::Headlights;
use super::line::Line;
use super::tables::Row;
use crate::macros::{data, words};

words! {
    /// What moves the wipers.
    pub enum WiperDrive {
        /// Electric motors.
        Electric "Electric",
        /// Compressed air.
        Pneumatic "Pneumatic",
    }

    /// How the wipers are switched.
    pub enum WiperControl {
        /// By one switch.
        Common "Common",
        /// By a switch for each.
        Single "Single",
    }
}

data! {
    /// The lights of the vehicle.
    pub struct Lights {
        /// Their colour and brightness.
        pub headlights: Headlights,
        /// The setups of the selector of the lights; empty without `LightsList:`.
        pub presets: Vec<LightsPreset>,
        /// The last position of the selector, as given by `Size`.
        pub preset_positions: i32,
        /// The selector goes round.
        pub presets_wrap: bool,
        /// The position the selector starts at, counted from 1.
        pub default_preset: i32 = 1,
        /// The positions of the dimmer of the headlights.
        pub dimmer: Vec<DimmerPosition> = vec![DimmerPosition::default(), DimmerPosition { dimmed: true, ..Default::default() }],
        /// The dimmer goes round.
        pub dimmer_cycles: bool,
        /// The position the dimmer starts at.
        pub default_dimmer: i32,
    }

    /// A position of the selector of the lights: the lights of each end, the sum of 1 left, 2 left red, 4 upper, 16 right,
    /// 32 right red, 64 end of train markers, 128 and 256 auxiliary left and right, 512 and 1024 high beam left and right.
    pub struct LightsPreset {
        /// Of the front end.
        pub front: i32,
        /// Of the rear end.
        pub rear: i32,
        /// The light of the cab it sets: 1 on, 2 dimmed. Nothing leaves it to its own switch.
        pub cab_light: Option<i32>,
    }

    /// A position of the dimmer of the headlights.
    pub struct DimmerPosition {
        /// The high beam is on.
        pub high_beam: bool,
        /// The lights are dimmed.
        pub dimmed: bool,
        /// The lights are off.
        pub off: bool,
    }

    /// The wipers.
    pub struct Wipers {
        /// What the positions of the switch do; empty without `WiperList:`.
        pub schemes: Vec<WiperScheme>,
        /// How many of them the switch goes through.
        pub positions: i32,
        /// The position the switch starts at.
        pub default_position: i32,
        /// The sweep [deg]; every other wiper turns the other way.
        pub angle: f64 = 45.0,
        /// The sweep of each of the first four wipers, as it is given [deg].
        pub angles: [Option<f64>; 4],
        /// What moves them.
        pub drive: WiperDrive,
        /// How they are switched.
        pub control: WiperControl,
        /// The pressure of the main reservoir a pneumatic wiper works above [bar].
        pub min_pressure: f64,
        /// The time of a stroke of a pneumatic wiper moved by its handle [s].
        pub manual_stroke_time: f64 = 1.0,
        /// How many of the wipers are of the front cab.
        pub cab_wipers: i32,
        /// What the reducer valves of pneumatic wipers, one for each, let through with the knob fully open [bar]; 0 without them.
        pub reducer_max_pressure: f64,
    }

    /// What a position of the switch of the wipers does.
    pub struct WiperScheme {
        /// The wipers working, bit n for the wiper n. Under a common switch they are counted from the active cab.
        pub mask: u8,
        /// The time of a stroke, out or back [s].
        pub stroke_time: f64,
        /// The wait before the next stroke [s].
        pub interval: f64,
        /// The wait at the far end [s].
        pub out_back_delay: f64,
    }
}

/// `LightsList:`
pub(super) fn lights(def: &mut FizDef, line: &Line) {
    let lights = &mut def.lights;
    line.size_within(&mut lights.preset_positions, "Size", (0, 18));
    line.set(&mut lights.presets_wrap, "Wrap");
    line.size_within(&mut lights.default_preset, "Default", (1, 18));
}

/// A row of `LightsList:`
pub(super) fn lights_row(def: &mut FizDef, row: &mut Row, line: &mut usize) {
    if !row.has(2, "the lights of the front and of the rear") {
        return;
    }
    let preset = LightsPreset {
        front: row.number(),
        rear: row.number(),
        // rows often carry a note after the two numbers
        cab_light: row
            .word_if_any()
            .and_then(|word| word.parse().ok())
            .filter(|flags: &i32| *flags >= 0),
    };
    row.place(&mut def.lights.presets, line, 17, |slot| *slot = preset);
}

/// `DimmerList:`
pub(super) fn dimmer(def: &mut FizDef, line: &Line) {
    def.lights.dimmer.clear();
    line.set(&mut def.lights.dimmer_cycles, "Cycle");
    line.set(&mut def.lights.default_dimmer, "DefaultPos");
}

/// A row of `DimmerList:`
pub(super) fn dimmer_row(def: &mut FizDef, row: &mut Row) {
    if !row.has(3, "high beam, dimmed, off") {
        return;
    }
    let position = DimmerPosition {
        high_beam: row.flag(),
        dimmed: row.flag(),
        off: row.flag(),
    };
    def.lights.dimmer.push(position);
}

/// Keeps the starting position of the dimmer within its list.
pub(super) fn finish(def: &mut FizDef) {
    let last = i32::try_from(def.lights.dimmer.len()).unwrap_or(i32::MAX) - 1;
    def.lights.default_dimmer = def.lights.default_dimmer.min(last).max(0);
}

/// `WiperList:`
pub(super) fn wipers(def: &mut FizDef, line: &Line) {
    let wipers = &mut def.wipers;
    line.set(&mut wipers.positions, "Size");
    line.set(&mut wipers.angle, "Angle");
    line.set(&mut wipers.default_position, "Default");
    for (angle, key) in wipers
        .angles
        .iter_mut()
        .zip(["Angle1", "Angle2", "Angle3", "Angle4"])
    {
        *angle = line.get(key).or(*angle);
    }
    if line.text("Drive").is_some() {
        wipers.drive = line.word("Drive").unwrap_or_default();
    }
    if line.text("Control").is_some() {
        wipers.control = line.word("Control").unwrap_or_default();
    }
    line.set(&mut wipers.min_pressure, "MinPress");
    line.set(&mut wipers.cab_wipers, "CabWipers");
    line.set(&mut wipers.reducer_max_pressure, "ReducerMax");
    // without any time the arm would jump
    if let Some(time) = line.get::<f64>("ManualTime")
        && time > 0.0
    {
        wipers.manual_stroke_time = time;
    }
}

/// A row of `WiperList:`
pub(super) fn wiper_row(def: &mut FizDef, row: &mut Row, line: &mut usize) {
    if !row.has(
        4,
        "mask of the wipers, time of a stroke, interval, wait at the far end",
    ) {
        return;
    }
    let mask: i32 = row.number();
    let scheme = WiperScheme {
        mask: u8::try_from(mask.clamp(0, 255)).unwrap_or_default(),
        stroke_time: row.number(),
        interval: row.number(),
        out_back_delay: row.number(),
    };
    row.place(&mut def.wipers.schemes, line, 16, |slot| *slot = scheme);
}
