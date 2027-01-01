// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/fizparser.cpp
//! The `.fiz` files: what the physics has to know of a type of vehicle.
//!
//! A file is a list of lines. A line which begins with the name of a section holds `Key=value` pairs; some sections are
//! followed by the rows of a table, up to a line which ends it. Values are read by the rules of the original, so that every
//! file gives the numbers it gives there, but nothing is passed over in silence: unknown sections and keys, values which
//! aren't numbers and rows which are too short are warnings.

mod air;
mod body;
mod brakes;
mod circuit;
mod control;
mod couplers;
mod dieselelectric;
mod doors;
mod electric;
mod engine;
mod finish;
mod lights;
pub(crate) mod line;
#[cfg(test)]
mod newer_tests;
mod power;
#[cfg(test)]
mod reference;
mod steam;
pub(crate) mod tables;
#[cfg(test)]
mod tests;
mod types;
mod valves;

use std::collections::BTreeSet;
use std::io;

use rsz_core::{ByEnd, End};
use rsz_text::{Diagnostics, Files, Message, Reader, Severity};

pub use air::*;
pub use body::*;
pub use brakes::*;
pub use circuit::*;
pub use control::*;
pub use couplers::*;
pub use dieselelectric::*;
pub use doors::*;
pub use electric::*;
pub use engine::*;
pub use lights::*;
pub use power::*;
pub use steam::*;
pub use types::*;
pub use valves::*;

use crate::macros::data;
use line::{At, Line};
use tables::Row;

data! {
    /// What a `.fiz` file says of a type of vehicle, in the units the physics of the original uses.
    ///
    /// Tables have the rows the file gives; their `Size` is beside them, for the original has room for all the rows and takes
    /// those which aren't given as zeroes. Look rows up with `get`.
    pub struct FizDef {
        /// `Param.` and `Dimensions:`
        pub body: Body,
        /// `Wheels:` and `Polach:`
        pub wheels: Wheels,
        /// `Load:`
        pub load: Load,
        /// `Headlights:`, `LightsList:` and `DimmerList:`
        pub lights: Lights,
        /// `WiperList:`
        pub wipers: Wipers,
        /// `Brake:`, the brakes of `Cntrl.`, `Blending:`, `DCEMUED:` and `SpringBrake:`
        pub brakes: Brakes,
        /// The compressed air of `Brake:`, and `CompressorList:`
        pub air: Air,
        /// `Doors:`
        pub doors: Doors,
        /// The mirrors of `Doors:`
        pub mirrors: Mirrors,
        /// `BuffCoupl.`, `BuffCoupl1.` and `BuffCoupl2.`
        pub couplers: ByEnd<Coupler>,
        /// `Cntrl.`, `UCList:`, `TurboPos:`, `SpeedControl:`, `Security:`, `Switches:` and `AI:`
        pub control: Control,
        /// `Power:`, `Light:` and `Clima:`
        pub power: Power,
        /// The heating of the train.
        pub heating: Heating,
        /// `Engine:`, what all the kinds of engines share.
        pub engine: Engine,
        /// The series motors: `Circuit:`, `RList:`, `MotorParamTable:`
        pub series: Series,
        /// The asynchronous motors: `Engine:`, `PmaxList:`, `ffList:`, `ffBrakeList:`
        pub induction: Induction,
        /// The diesel engine: `Engine:`, `DList:`, `DMList:`, `V2NList:`, `HTCList:`
        pub diesel: Diesel,
        /// The diesel engine with a generator: `Engine:`, `WWList:` and what goes with it.
        pub diesel_electric: DieselElectric,
        /// `SteamLocomotive:` and what goes with it: the detailed steam locomotive. Without it a steam engine has no model, as in
        /// the original.
        pub steam: Option<Box<Steam>>,
        /// `SteamTender:`
        pub steam_tender: Option<SteamTender>,
    }
}

/// Reads the file `name` of the folder, which is empty or ends with `/`. The faults of the text go to the diagnostics; only a
/// file which can't be opened is an error.
pub fn read_fiz(
    files: &dyn Files,
    folder: &str,
    name: &str,
    diagnostics: &Diagnostics,
) -> io::Result<FizDef> {
    Ok(Parser::default().run(Reader::open(files, folder, name, diagnostics)?))
}

/// Reads a text in the format of a `.fiz` file. `name` stands for the file in the messages.
pub fn read_fiz_text(
    files: &dyn Files,
    folder: &str,
    name: &str,
    text: &str,
    diagnostics: &Diagnostics,
) -> FizDef {
    Parser::default().run(Reader::from_text(files, folder, name, text, diagnostics))
}

/// The tables, in the order in which an open one gets a row: nothing but its end closes a table, so that several may be open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Table {
    BrakePressures,
    Motor,
    Motor0,
    Resistors,
    Universal,
    DieselPositions,
    Moments,
    Revolutions,
    Converter,
    MaxPower,
    PowerByVoltage,
    BrakingForce,
    Frequencies,
    BrakingFrequencies,
    Positions,
    EmergencyPositions,
    Curves,
    EmergencyCurves,
    ShuntedCurves,
    FullLoad,
    PartLoad,
    FillSteps,
    Circuit,
    Wipers,
    Dimmer,
    Lights,
    Compressor,
}

/// The marks which end the tables. A mark which begins with another one stands before it.
const ENDS: [(&str, &[Table]); 24] = [
    ("END-MPT", &[Table::Motor, Table::Motor0]),
    ("END-RL", &[Table::Resistors]),
    ("END-UCL", &[Table::Universal]),
    ("END-DL", &[Table::DieselPositions]),
    ("END-DML", &[Table::Moments]),
    ("END-V2NL", &[Table::Revolutions]),
    ("END-HTCL", &[Table::Converter]),
    ("END-PML", &[Table::MaxPower]),
    ("END-PVU", &[Table::PowerByVoltage, Table::BrakingForce]),
    ("END-EDF", &[Table::PowerByVoltage, Table::BrakingForce]),
    ("endff", &[Table::Frequencies, Table::BrakingFrequencies]),
    ("endwl", &[Table::Wipers]),
    ("endDimmerList", &[Table::Dimmer]),
    ("END-WWLE", &[Table::EmergencyPositions]),
    ("END-WWL", &[Table::Positions]),
    ("END-DGUE", &[Table::EmergencyCurves]),
    ("END-DGUS", &[Table::ShuntedCurves]),
    ("END-DGU", &[Table::Curves]),
    ("END-DFL", &[Table::FullLoad]),
    ("END-DPL", &[Table::PartLoad, Table::FillSteps]),
    ("END-DFS", &[Table::PartLoad, Table::FillSteps]),
    ("endL", &[Table::Lights]),
    ("endCL", &[Table::Compressor]),
    // the original doesn't know it, and takes it for a row; files have it in good faith
    ("END-BPT", &[]),
];

type Section = fn(&mut FizDef, &Line);

/// The sections of values.
const SECTIONS: [(&str, Section); 42] = [
    ("Param.", body::param),
    ("Load:", body::load),
    ("Dimensions:", body::dimensions),
    ("Wheels:", body::wheels),
    ("Polach:", body::polach),
    ("Cooling:", dieselelectric::cooling),
    ("DEMotor:", dieselelectric::generator_motor),
    ("Brake:", brakes::brake),
    ("Doors:", doors::doors),
    ("BuffCoupl.", |def, line| couplers::couplers(def, line, None)),
    ("BuffCoupl1.", |def, line| {
        couplers::couplers(def, line, Some(End::Front))
    }),
    ("BuffCoupl2.", |def, line| {
        couplers::couplers(def, line, Some(End::Rear))
    }),
    ("TurboPos:", control::turbo),
    ("Cntrl.", control::control),
    ("Headlights:", body::headlights),
    ("Blending:", brakes::blending),
    ("DCEMUED:", brakes::emu_dynamic),
    ("SpringBrake:", brakes::spring),
    ("Light:", power::light),
    ("Security:", control::security),
    ("Clima:", power::climate),
    ("Power:", power::power),
    ("SpeedControl:", control::speed_control),
    ("Engine:", engine::engine),
    ("Switches:", control::switches),
    ("Circuit:", electric::circuit),
    ("EimEDLevel:", electric::braking_levels),
    ("SupplySystem1:", |def, line| {
        electric::supply_system(def, 1, line)
    }),
    ("SupplySystem2:", |def, line| {
        electric::supply_system(def, 2, line)
    }),
    ("SupplySystem3:", |def, line| {
        electric::supply_system(def, 3, line)
    }),
    ("SupplySystem4:", |def, line| {
        electric::supply_system(def, 4, line)
    }),
    ("AI:", control::ai),
    ("SteamLocomotive:", steam::locomotive),
    ("SteamTender:", steam::tender),
    ("SteamBoiler:", steam::boiler),
    ("SteamSuperheater:", steam::superheater),
    ("SteamRegulator:", steam::regulator),
    ("SteamDraught:", steam::draught),
    ("SteamFuel:", steam::fuel),
    ("SteamCylinders:", steam::cylinders),
    ("SteamValveGear:", steam::valve_gear),
    ("SteamAuxiliaries:", steam::auxiliaries),
];

/// The sections which open a table.
const TABLES: [(&str, Table, Section); 25] = [
    ("MotorParamTable:", Table::Motor, engine::clutch),
    ("MotorParamTable0:", Table::Motor0, |_, _| {}),
    ("RList:", Table::Resistors, electric::resistors),
    ("UCList:", Table::Universal, control::universal),
    ("DList:", Table::DieselPositions, engine::diesel_list),
    ("DMList:", Table::Moments, |_, _| {}),
    ("HTCList:", Table::Converter, |_, _| {}),
    ("PmaxList:", Table::MaxPower, |_, _| {}),
    // given again, these two take the place of the ones before
    ("PvsU:", Table::PowerByVoltage, |def, _| {
        def.induction.power_by_voltage = Curve::default();
    }),
    ("EDFList:", Table::BrakingForce, |def, _| {
        def.induction.braking.force_by_speed = Curve::default();
    }),
    ("V2NList:", Table::Revolutions, |_, _| {}),
    ("ffList:", Table::Frequencies, electric::frequencies),
    (
        "ffBrakeList:",
        Table::BrakingFrequencies,
        electric::braking_frequencies,
    ),
    ("WWList:", Table::Positions, |_, _| {}),
    ("WWListEmergency:", Table::EmergencyPositions, |_, _| {}),
    ("DEGenUI:", Table::Curves, |_, _| {}),
    ("DEGenUIEmergency:", Table::EmergencyCurves, |_, _| {}),
    ("DEGenUIShunt:", Table::ShuntedCurves, |_, _| {}),
    ("DieselFullLoad:", Table::FullLoad, |_, _| {}),
    ("DieselPartLoad:", Table::PartLoad, |def, line| {
        dieselelectric::part_load(&mut def.diesel_electric.governor, line);
    }),
    ("DieselFillSteps:", Table::FillSteps, |def, _| {
        dieselelectric::fill_steps(&mut def.diesel_electric.governor);
    }),
    ("WiperList:", Table::Wipers, lights::wipers),
    ("DimmerList:", Table::Dimmer, lights::dimmer),
    ("LightsList:", Table::Lights, lights::lights),
    ("CompressorList:", Table::Compressor, air::compressor_list),
];

/// What the loop over the lines keeps between them.
#[derive(Default)]
struct Parser {
    def: FizDef,
    open: BTreeSet<Table>,
    /// How many rows were read since a table was opened: one count for all of them.
    line: usize,
    circuit: circuit::Lines,
    /// The sections met, for those which must not be missing.
    sections: BTreeSet<&'static str>,
}

impl Parser {
    fn run(self, reader: Reader) -> FizDef {
        let (mut read, at) = self.read(reader);
        finish::finish(&mut read.def, read.circuit.read(at.diagnostics), &at);
        let needed = ["Param.", "Dimensions:", "Wheels:"];
        let missing: Vec<&str> = needed
            .into_iter()
            .filter(|name| !read.sections.contains(name))
            .collect();
        if !missing.is_empty() {
            let english = "the file describes no vehicle, for it has no {sections}";
            let message =
                Message::new("vehicle.no-sections", english).with("sections", missing.join(" and no "));
            at.tell(Severity::Error, message);
        }
        read.def
    }

    /// Reads the lines, and tells the place of the last one.
    fn read(mut self, mut reader: Reader) -> (Self, At) {
        let diagnostics = reader.diagnostics();
        let mut last = None;
        while let Some(token) = reader.line() {
            let at = At {
                place: token.location(),
                diagnostics,
            };
            self.read_line(token.text, &at);
            last = Some(at);
        }
        let at = last.unwrap_or_else(|| At {
            place: reader.location(),
            diagnostics,
        });
        (self, at)
    }

    fn read_line(&mut self, text: &str, at: &At) {
        // who made the file
        if text.trim_start().starts_with("Author") {
            return;
        }
        if text.contains('#') {
            if !text.trim_start().starts_with('#') {
                at.warning("the line is left out, for it has a #; a comment has to be on a line of its own, or after //");
            }
            return;
        }
        let text = text.trim_start_matches(' ').trim_end_matches('\r');
        if text.is_empty() {
            self.open.remove(&Table::BrakePressures);
            return;
        }
        let only_pressures = || self.open.iter().all(|table| *table == Table::BrakePressures);
        if text.trim_end() == "end" && only_pressures() {
            // that of an include on the line before it, where the original doesn't look for it any more and makes nothing of
            // it. The table of the pressures is open after each `Cntrl.`, whether it has rows or not
            return;
        }
        if !(self.end(text, at) || self.section(text, at) || self.table(text, at)) {
            self.row(text, at);
        }
    }

    /// The end of a table.
    fn end(&mut self, text: &str, at: &At) -> bool {
        let circuit = self.circuit.take_end(text, &at.place);
        let found = ENDS.iter().find(|(mark, _)| text.starts_with(mark));
        if circuit {
            self.open.remove(&Table::Circuit);
        } else if let Some((mark, tables)) = found {
            let open = tables.iter().filter(|table| self.open.remove(table)).count();
            if open == 0 && !tables.is_empty() {
                at.warning(format!("{mark} without the table it ends"));
            }
        } else {
            return false;
        }
        self.open.remove(&Table::BrakePressures);
        true
    }

    /// A section of values.
    fn section(&mut self, text: &str, at: &At) -> bool {
        if self.circuit.take_section(text, &at.place) {
            self.open.remove(&Table::BrakePressures);
            if self.circuit.list_open {
                self.open.insert(Table::Circuit);
            }
            return true;
        }
        let Some((name, read)) = SECTIONS.iter().find(|(name, _)| text.starts_with(name)) else {
            return false;
        };
        self.known(name, at);
        let line = Line::new(name, text, at.clone());
        read(&mut self.def, &line);
        line.finish();
        if *name == "Cntrl." {
            self.open.insert(Table::BrakePressures);
        } else {
            self.open.remove(&Table::BrakePressures);
        }
        true
    }

    fn known(&mut self, name: &'static str, at: &At) {
        if !self.sections.insert(name) {
            let english = "{section} is given again; what it says goes over what was said before";
            at.tell(
                Severity::Info,
                Message::new("vehicle.section-again", english).with("section", name),
            );
        }
    }

    /// A section which opens a table.
    fn table(&mut self, text: &str, at: &At) -> bool {
        let Some((name, table, read)) = TABLES.iter().find(|(name, ..)| text.starts_with(name)) else {
            return false;
        };
        self.known(name, at);
        self.open.remove(&Table::BrakePressures);
        if let Some(open) = self.open.iter().find(|open| *open < table) {
            // its rows would go to that one
            at.warning(format!(
                "{name} the table before it ({open:?}) has no end; the rows go there"
            ));
        }
        let line = Line::new(name, text, at.clone());
        read(&mut self.def, &line);
        // most lists give the number of their rows, which few of the tables here care for
        _ = line.text("Size");
        line.finish();
        match table {
            Table::PartLoad => _ = self.open.remove(&Table::FillSteps),
            Table::FillSteps => _ = self.open.remove(&Table::PartLoad),
            Table::PowerByVoltage => _ = self.open.remove(&Table::BrakingForce),
            Table::BrakingForce => _ = self.open.remove(&Table::PowerByVoltage),
            _ => {}
        }
        self.open.insert(*table);
        if *table != Table::Dimmer {
            self.line = 0;
        }
        true
    }

    /// A row of the table which is open.
    fn row(&mut self, text: &str, at: &At) {
        let Some(table) = self.open.first().copied() else {
            let name = text.split([' ', '\t']).next().unwrap_or_default();
            let english = "`{word}` is no section, and no table is open; the line is left out";
            at.tell(
                Severity::Warning,
                Message::new("vehicle.no-table", english).with("word", name),
            );
            return;
        };
        let name = TABLES
            .iter()
            .find(|(_, known, _)| *known == table)
            .map_or("Cntrl. table:", |(name, ..)| name);
        let row = &mut Row::new(name, text, at.clone());
        let (def, line) = (&mut self.def, &mut self.line);
        let governor = &mut def.diesel_electric.governor;
        let generator = &mut def.diesel_electric.generator;
        // the rows which have an argument in them count too
        let mut counted = true;
        match table {
            Table::BrakePressures => brakes::pressure_row(def, row),
            Table::Motor => electric::motor_row(def, row),
            Table::Motor0 => electric::motor_row0(def, row),
            Table::Moments => engine::moment_row(def, row),
            Table::Revolutions => engine::revolutions_row(def, row),
            Table::Converter => engine::converter_row(def, row),
            Table::MaxPower => electric::power_row(def, row),
            Table::PowerByVoltage => electric::power_share_row(def, row),
            Table::BrakingForce => electric::braking_force_row(def, row),
            Table::Curves => dieselelectric::curve_row(&mut generator.curves, row),
            Table::EmergencyCurves => dieselelectric::curve_row(&mut generator.emergency_curves, row),
            Table::ShuntedCurves => dieselelectric::curve_row(&mut generator.shunted_curves, row),
            Table::FullLoad => dieselelectric::full_load_row(governor, row),
            Table::PartLoad => dieselelectric::part_load_row(governor, row),
            Table::FillSteps => dieselelectric::fill_step_row(governor, row),
            Table::Circuit => self.circuit.take_row(text, &at.place),
            _ => {
                counted = false;
                match table {
                    Table::Resistors => electric::resistor_row(def, row, line),
                    Table::Universal => control::universal_row(def, row, line),
                    Table::DieselPositions => electric::diesel_position_row(def, row, line),
                    Table::Frequencies => electric::frequency_row(&mut def.induction.frequencies, row, line),
                    Table::BrakingFrequencies => {
                        electric::frequency_row(&mut def.induction.braking_frequencies, row, line)
                    }
                    Table::Positions => {
                        dieselelectric::position_row(&mut def.diesel_electric.positions, true, row, line);
                    }
                    Table::EmergencyPositions => {
                        dieselelectric::position_row(
                            &mut def.diesel_electric.emergency_positions,
                            false,
                            row,
                            line,
                        );
                    }
                    Table::Wipers => lights::wiper_row(def, row, line),
                    Table::Lights => lights::lights_row(def, row, line),
                    Table::Compressor => air::compressor_row(def, row, line),
                    _ => {
                        lights::dimmer_row(def, row);
                        counted = true;
                    }
                }
            }
        }
        if counted {
            self.line += 1;
        }
    }
}
