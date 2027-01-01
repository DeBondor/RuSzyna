// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/dieselelectriccircuits.cpp, physics/components/groupedmotors/groupedmaincircuit.cpp, physics/components/sm41/maincircuit.cpp, physics/components/st43/maincircuit.cpp, physics/components/sp32/maincircuit.cpp, physics/components/st44/maincircuit.cpp
//! The main circuit of a diesel-electric by its parts. There are four of them; which one a file describes follows from its
//! sections, so that they are read once all of the file is known.

mod parts;
mod read;
mod selective;

use rsz_text::{Diagnostics, Location};
use serde::{Deserialize, Serialize};

pub use parts::*;
pub(super) use read::traction_motor;
pub use selective::*;

use super::line::{At, Line};
use super::tables::Row;
use crate::macros::data;

/// A main circuit by its parts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Circuit {
    /// A generator excited by an exciter with a carbon pile regulator.
    Exciter(Box<ExciterCircuit>),
    /// A generator with a regulator in the circuit of its separate winding.
    Compound(Box<CompoundCircuit>),
    /// An alternator with a rectifier.
    Alternator(Box<AlternatorCircuit>),
    /// A generator excited by an amplistat, with a branch for each motor.
    Selective(Box<SelectiveCircuit>),
}

data! {
    /// The motors on the generator, the same for three of the circuits.
    pub struct GroupedMotors {
        /// A motor.
        pub motor: SeriesMotor,
        /// Their groups.
        pub groups: MotorGroups,
        /// `LoadSchedule:`, the power on the shaft of the engine at each position of the controller [kW].
        pub schedule: Vec<f64>,
        /// What makes the engine idle.
        pub emergency: EmergencyContactor,
    }

    /// The circuit of a generator excited by an exciter.
    pub struct ExciterCircuit {
        /// The generator.
        pub generator: CompoundGenerator,
        /// The exciter and its regulator.
        pub exciter: Exciter,
        /// The field shunting of the motors.
        pub shunting: FieldShunting,
        /// The motors.
        pub motors: GroupedMotors,
        /// The stop of the rack with a group of motors out; 1, none.
        pub one_group_rack: f64 = 1.0,
    }

    /// The circuit of a generator with a regulator of its excitation.
    pub struct CompoundCircuit {
        /// The generator.
        pub generator: CompoundGenerator,
        /// Its regulator.
        pub regulator: FieldRegulator,
        /// The field shunting of the motors.
        pub weakening: RheostatWeakening,
        /// The motors.
        pub motors: GroupedMotors,
    }

    /// The circuit of an alternator with a rectifier.
    pub struct AlternatorCircuit {
        /// The alternator.
        pub alternator: Alternator,
        /// Its regulator.
        pub regulator: FieldRegulator,
        /// The field shunting of the motors.
        pub weakening: VoltageWeakening,
        /// The motors braking into resistors.
        pub brake: RheostaticBrake,
        /// The motors.
        pub motors: GroupedMotors,
    }
}

/// What a circuit needs to know of the vehicle to work.
pub(super) struct Vehicle {
    /// It is a diesel-electric.
    pub diesel_electric: bool,
    /// The moments of its engine are known.
    pub governor: bool,
    /// Its powered axles.
    pub powered_axles: i32,
    /// The last position of its controller.
    pub positions: i32,
    /// The rows of `DieselFillSteps:`, if they work.
    pub fill_steps: usize,
    /// Something sets the effort of its dynamic brake (`EDBrake` of `Engine:`).
    pub dynamic_brake: bool,
}

/// The sections of all the circuits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    MainGenerator,
    Exciter,
    PileRegulator,
    FieldShunting,
    TractionMotor,
    MotorGroups,
    EmergencyContactor,
    FieldRegulator,
    FieldWeakening,
    Alternator,
    RheostaticBrake,
    Excitation,
    Motors,
    GeneratorMagnetisation,
    GeneratorIronLoss,
    ExciterMagnetisation,
    TachoGenerator,
    ExcitationSteps,
    FieldRheostat,
    LoadSchedule,
    AlternatorLimit,
    ExcitationSettings,
}

impl Section {
    /// The sections with the words which name them.
    const NAMES: [(&'static str, Self); 22] = [
        ("MainGenerator:", Self::MainGenerator),
        ("Exciter:", Self::Exciter),
        ("PileRegulator:", Self::PileRegulator),
        ("FieldShunting:", Self::FieldShunting),
        ("TractionMotor:", Self::TractionMotor),
        ("MotorGroups:", Self::MotorGroups),
        ("EmergencyContactor:", Self::EmergencyContactor),
        ("FieldRegulator:", Self::FieldRegulator),
        ("FieldWeakening:", Self::FieldWeakening),
        ("Alternator:", Self::Alternator),
        ("RheostaticBrake:", Self::RheostaticBrake),
        ("DEExcitation:", Self::Excitation),
        ("DEMotors:", Self::Motors),
        ("GeneratorMagnetisation:", Self::GeneratorMagnetisation),
        ("GeneratorIronLoss:", Self::GeneratorIronLoss),
        ("ExciterMagnetisation:", Self::ExciterMagnetisation),
        ("TachoGenerator:", Self::TachoGenerator),
        ("ExcitationSteps:", Self::ExcitationSteps),
        ("FieldRheostat:", Self::FieldRheostat),
        ("LoadSchedule:", Self::LoadSchedule),
        ("AlternatorLimit:", Self::AlternatorLimit),
        ("DEExcitationSettings:", Self::ExcitationSettings),
    ];

    fn of(line: &str) -> Option<(&'static str, Self)> {
        Self::NAMES.into_iter().find(|(name, _)| line.starts_with(name))
    }

    /// Whether rows follow it.
    fn is_list(self) -> bool {
        matches!(
            self,
            Self::GeneratorMagnetisation
                | Self::GeneratorIronLoss
                | Self::ExciterMagnetisation
                | Self::TachoGenerator
                | Self::ExcitationSteps
                | Self::FieldRheostat
                | Self::LoadSchedule
                | Self::AlternatorLimit
                | Self::ExcitationSettings
        )
    }
}

/// The marks at the end of the lists. Any of them ends the list being read.
const LIST_ENDS: [&str; 9] = [
    "END-GM", "END-GIL", "END-EXM", "END-TG", "END-EXS", "END-FRH", "END-LSCH", "END-ALT", "END-DXS",
];

/// The lines of a main circuit, kept until all of the file is read.
#[derive(Default)]
pub(super) struct Lines {
    lines: Vec<(Location, String)>,
    /// The rows of a list are being read.
    pub list_open: bool,
}

impl Lines {
    /// Takes the line if it begins a section of a main circuit.
    pub fn take_section(&mut self, line: &str, place: &Location) -> bool {
        let Some((_, section)) = Section::of(line) else {
            return false;
        };
        self.list_open |= section.is_list();
        self.take_row(line, place);
        true
    }

    /// Takes the line if it ends the list being read.
    pub fn take_end(&mut self, line: &str, place: &Location) -> bool {
        let ends = self.list_open && ends_list(line);
        if ends {
            self.list_open = false;
            self.take_row(line, place);
        }
        ends
    }

    /// Takes a row of the list being read.
    pub fn take_row(&mut self, line: &str, place: &Location) {
        self.lines.push((place.clone(), line.to_owned()));
    }

    /// The circuit the lines describe; none if they don't have the section which decides on one.
    pub fn read(self, diagnostics: &Diagnostics) -> Option<Circuit> {
        let has = |wanted: &[Section]| {
            self.lines
                .iter()
                .any(|(_, line)| Section::of(line).is_some_and(|(_, section)| wanted.contains(&section)))
        };
        let mut circuit = if has(&[Section::Exciter]) {
            Circuit::Exciter(Box::default())
        } else if has(&[Section::MainGenerator]) {
            Circuit::Compound(Box::default())
        } else if has(&[Section::Alternator]) {
            Circuit::Alternator(Box::default())
        } else if has(&[Section::Excitation, Section::Motors, Section::ExcitationSettings]) {
            Circuit::Selective(Box::default())
        } else {
            if let Some((place, line)) = self.lines.first() {
                let at = At {
                    place: place.clone(),
                    diagnostics,
                };
                let name = Section::of(line).map_or("", |(name, _)| name);
                at.warning(format!(
                    "{name} left out: a main circuit needs one of Exciter:, MainGenerator:, Alternator:, DEExcitation: or DEMotors:"
                ));
            }
            return None;
        };
        // the list being read; a list of another circuit is passed over
        let mut list: Option<(&'static str, Section)> = None;
        for (place, text) in &self.lines {
            let at = At {
                place: place.clone(),
                diagnostics,
            };
            if list.is_some() && ends_list(text) {
                list = None;
            } else if let Some((name, section)) = Section::of(text) {
                let line = Line::new(name, text, at.clone());
                if !circuit.read_section(section, &line) {
                    at.warning(format!(
                        "{name} is of another main circuit than the one of this vehicle; it is left out"
                    ));
                    if section.is_list() {
                        list = Some((name, section));
                    }
                    continue;
                }
                if section.is_list() {
                    list = Some((name, section));
                }
                line.finish();
            } else if let Some((name, section)) = list {
                circuit.read_row(section, &mut Row::new(name, text, at));
            }
        }
        Some(circuit)
    }
}

fn ends_list(line: &str) -> bool {
    LIST_ENDS.iter().any(|end| line.starts_with(end))
}

impl Circuit {
    /// The first of its sections, for the faults.
    fn name(&self) -> &'static str {
        match self {
            Self::Exciter(_) | Self::Compound(_) => "MainGenerator:",
            Self::Alternator(_) => "Alternator:",
            Self::Selective(_) => "DEExcitation:",
        }
    }

    /// The circuit if nothing it needs is missing; a vehicle runs without an incomplete one.
    pub(super) fn complete(mut self, vehicle: &Vehicle, at: &At) -> Option<Self> {
        let name = self.name();
        let result = match &mut self {
            Self::Exciter(circuit) => circuit.missing(vehicle),
            Self::Compound(circuit) => circuit.missing(vehicle),
            Self::Alternator(circuit) => {
                if circuit.weakening.on_voltage <= 0.0 && circuit.motors.groups.field_shares.len() > 1 {
                    at.warning("Alternator: the stages of field shunting need OnVoltage of FieldWeakening:");
                }
                if circuit.brake.is_defined() && !vehicle.dynamic_brake {
                    at.warning(
                        "RheostaticBrake: needs EDBrake of Engine: to set its effort, the vehicle has no dynamic brake without it",
                    );
                }
                circuit.missing(vehicle)
            }
            Self::Selective(circuit) => circuit.complete(vehicle, at),
        };
        match result {
            Ok(()) => Some(self),
            Err(what) => {
                at.error(format!(
                    "{name} the main circuit needs {what}; the vehicle runs without it"
                ));
                None
            }
        }
    }
}

type Missing = Result<(), String>;

fn need(has: bool, what: &str) -> Missing {
    if has { Ok(()) } else { Err(what.to_owned()) }
}

impl GroupedMotors {
    fn is_defined(&self) -> bool {
        self.motor.is_defined() && self.groups.is_defined()
    }

    /// The fields ahead of the armatures are worked out for two groups, a group to a bogie.
    fn fields_ahead(&self) -> Missing {
        need(
            !self.groups.has_fields_ahead() || (self.groups.groups == 2 && self.groups.by_bogie),
            "two groups with ByBogie=Yes in MotorGroups: for FieldShuntRes or BridgeRes",
        )
    }

    fn drive_all(&self, vehicle: &Vehicle) -> Missing {
        if i32::try_from(self.groups.motors()) == Ok(vehicle.powered_axles) {
            return Ok(());
        }
        Err(format!(
            "as many motors in MotorGroups: as powered axles, {}",
            vehicle.powered_axles
        ))
    }

    /// What a circuit whose regulator holds the rack of the governor needs besides.
    fn regulated(&self, vehicle: &Vehicle) -> Missing {
        need(vehicle.governor, "DieselTorqueModel=Yes")?;
        self.fields_ahead()?;
        need(!self.schedule.is_empty(), "LoadSchedule:")?;
        self.drive_all(vehicle)
    }
}

impl CompoundCircuit {
    fn missing(&self, vehicle: &Vehicle) -> Missing {
        need(vehicle.diesel_electric, "EngineType=DieselElectric")?;
        need(
            self.motors.is_defined() && self.regulator.steps.len() > 1,
            "TractionMotor:, MotorGroups:, FieldRheostat:",
        )?;
        self.motors.regulated(vehicle)
    }
}

impl RheostaticBrake {
    /// The circuit has this brake.
    pub fn is_defined(&self) -> bool {
        self.resistance > 0.0 && self.field_current > 0.0
    }
}

impl AlternatorCircuit {
    fn missing(&self, vehicle: &Vehicle) -> Missing {
        need(vehicle.diesel_electric, "EngineType=DieselElectric")?;
        need(
            self.alternator.limit.len() > 1
                && self.alternator.efficiency > 0.0
                && self.alternator.rated_speed > 0.0,
            "AlternatorLimit: of two rows or more",
        )?;
        need(
            self.motors.is_defined() && self.regulator.plates > 1,
            "TractionMotor:, MotorGroups:, Plates of FieldRegulator:",
        )?;
        self.motors.regulated(vehicle)
    }
}

impl ExciterCircuit {
    fn missing(&self, vehicle: &Vehicle) -> Missing {
        need(vehicle.diesel_electric, "EngineType=DieselElectric")?;
        let exciter = &self.exciter;
        let excited = exciter.magnetisation.points().len() > 1
            && exciter.tacho_flux.points().len() > 1
            && !exciter.steps.is_empty()
            && exciter.potentiometer > 0.0;
        need(
            self.motors.is_defined() && excited,
            "TractionMotor:, MotorGroups: and Exciter: with its tables",
        )?;
        need(vehicle.governor, "DieselTorqueModel=Yes")?;
        self.motors.fields_ahead()?;
        need(vehicle.fill_steps > 0, "GovernorDroop and DieselFillSteps:")?;
        self.exciter_missing(vehicle)?;
        self.motors.drive_all(vehicle)
    }

    /// The values the circuits of the exciter are divided by, and what the rest needs of them.
    fn exciter_missing(&self, vehicle: &Vehicle) -> Missing {
        let (exciter, generator) = (&self.exciter, &self.generator);
        need(exciter.tacho_resistance > 0.0, "TachoRes in PileRegulator:")?;
        need(
            exciter.pile_min_resistance > 0.0 && exciter.pile_max_resistance >= exciter.pile_min_resistance,
            "PileMinRes over 0 and PileMaxRes not under it in PileRegulator:",
        )?;
        need(
            exciter.separate_series_resistor > 0.0,
            "SeparateSeriesRes in Exciter:",
        )?;
        need(
            exciter.shunt_series_resistor + exciter.feedback_resistor > 0.0,
            "ShuntSeriesRes or FeedbackRes in Exciter:",
        )?;
        need(generator.field_resistance > 0.0, "FieldRes in MainGenerator:")?;
        need(
            generator.magnetisation.points().len() >= 2 || generator.emf_saturation > 0.0,
            "GeneratorMagnetisation: or EmfSat in MainGenerator:",
        )?;
        need(
            self.shunting.pickup_current <= 0.0 || self.shunting.engine_position > 0,
            "EnginePosition in FieldShunting:",
        )?;
        let rows = usize::try_from(vehicle.positions).unwrap_or(0) + 1;
        if exciter.steps.len() != rows || vehicle.fill_steps != rows {
            return Err(format!(
                "a row of ExcitationSteps: and of DieselFillSteps: for each position from 0 to {}",
                vehicle.positions
            ));
        }
        need(
            exciter.steps.first().is_none_or(|step| !step.contactors),
            "the line contactors of ExcitationSteps: open on position 0",
        )
    }
}
