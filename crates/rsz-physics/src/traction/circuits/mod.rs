// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/dieselelectricmaincircuit.h, physics/components/dieselelectriccircuits.cpp, physics/components/groupedmotors/groupedmaincircuit.h, physics/components/groupedmotors/groupedmaincircuit.cpp
//! The main circuits of the diesel-electric locomotives which are modelled by their own parts.
//!
//! The definition has one of four, [`rsz_vehicle_def::fiz::Circuit`]; the state here is of the same one. [`update`] is a step
//! of it by what the vehicle gives ([`CircuitInputs`], [`EngineView`]); [`CircuitView`] answers what the vehicle asks its
//! circuit for, the virtual functions of `DieselElectricMainCircuit` in the original.
//!
//! | File | C++ |
//! |---|---|
//! | [`grouped`], [`groups`], `balance` | `groupedmotors/`: the motors in groups on one generator, shared by three of the models |
//! | [`exciter`], [`excitation`], [`shunting`] | `sm41/`: the generator with an exciter and a regulator of carbon piles |
//! | [`compound`], [`generator`] | `st43/`: the compound generator with a regulator |
//! | [`alternator`], [`rheostatic`] | `sp32/`: the alternator with a rectifier, the motors braking into resistors |
//! | [`selective`], [`branches`] | `st44/`: the selective excitation, a branch for each motor |

pub mod alternator;
mod balance;
pub mod branches;
pub mod compound;
pub mod excitation;
pub mod exciter;
pub mod generator;
pub mod grouped;
pub mod groups;
pub mod rheostatic;
pub mod selective;
pub mod shunting;
mod view;

use rsz_vehicle_def::fiz::Circuit;
use serde::{Deserialize, Serialize};

use crate::definition::VehicleDefinition;
use crate::diesel::governor::EngineMap;
use crate::diesel::state::GovernorState;

pub use view::CircuitView;

/// The most motors of a circuit (`DieselElectricMainCircuit::maxMotors`).
pub const MAX_MOTORS: usize = 8;
/// Under this force \[N\] the shares of the wheelsets are left alone (`leastSharedForce`).
pub const LEAST_SHARED_FORCE: f64 = 100.0;

/// The state of the main circuit of a diesel-electric.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CircuitState {
    /// Of [`rsz_vehicle_def::fiz::Circuit::Exciter`] (`sm41`).
    Exciter(Box<exciter::ExciterState>),
    /// Of [`rsz_vehicle_def::fiz::Circuit::Compound`] (`st43`).
    Compound(Box<compound::CompoundState>),
    /// Of [`rsz_vehicle_def::fiz::Circuit::Alternator`] (`sp32`).
    Alternator(Box<alternator::AlternatorState>),
    /// Of [`rsz_vehicle_def::fiz::Circuit::Selective`] (`st44`).
    Selective(Box<selective::SelectiveState>),
}

impl CircuitState {
    /// The state a new vehicle has, of the circuit of its definition.
    pub fn new(circuit: &Circuit) -> Self {
        match circuit {
            Circuit::Exciter(_) => Self::Exciter(Box::default()),
            Circuit::Compound(_) => Self::Compound(Box::default()),
            Circuit::Alternator(_) => Self::Alternator(Box::default()),
            Circuit::Selective(_) => Self::Selective(Box::default()),
        }
    }
}

/// What the vehicle gives its circuit in a step (`DieselElectricMainCircuit::Inputs`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CircuitInputs {
    /// The position of the controller, 0 with no power asked for.
    pub position: i32,
    /// The line contactors and the line breaker closed, the reverser set.
    pub contactors: bool,
    /// The revolutions of the engine \[1/s\].
    pub engine_revolutions: f64,
    /// The revolutions with the heating of the train on \[1/min\].
    pub heating_revolutions: f64,
    /// The speed of each motor \[rad/s\], in the direction the motors drive in.
    pub motor_omega: [f64; MAX_MOTORS],
    /// The powered axles the disconnector leaves the motors of.
    pub powered_axles: i32,
    /// The water is too hot.
    pub water_hot: bool,
    /// The oil is too hot.
    pub oil_hot: bool,
    /// The pressure of the brake pipe \[bar\].
    pub brake_pipe_pressure: f64,
    /// The vigilance device or the cab signal brakes.
    pub security_braking: bool,
    /// The excitation is cut off.
    pub excitation_cut: bool,
    /// The blowers of the motors run.
    pub blowers: bool,
    /// The stages of field shunting the driver lets in.
    pub stages: i32,
    /// The temperature of the air \[degrees C\].
    pub ambient: f64,
    /// The step \[s\].
    pub dt: f64,
    /// The effort the dynamic brake of the vehicle asks for, 0 to 1, for a circuit whose motors brake by themselves.
    pub brake_demand: f64,
    /// The line contactors closed and the fuse whole, whatever the line breaker and the reverser.
    pub line_contactors: bool,
    /// The excitation is held.
    pub excitation_held: bool,
    /// The emergency excitation is switched on.
    pub emergency_excitation: bool,
    /// The disconnector runs the vehicle on a part of its motors.
    pub part_motors: bool,
    /// The stage of field shunting as the relays of the vehicle set it.
    pub stage: i32,
}

/// The engine as its circuit sees it.
#[derive(Clone, Copy, Debug)]
pub struct EngineView<'a> {
    /// What the engine gives at a rack and revolutions.
    pub map: EngineMap<'a>,
    /// Its governor now.
    pub governor: &'a GovernorState,
    /// The revolutions of the engine at each position of the controller, from 0 to the last \[1/min\] (`WWList:`).
    pub position_revolutions: &'a [f64],
}

/// A step of the circuit of a vehicle by what the vehicle gives. A state which isn't of the circuit of the definition stays
/// as it is.
pub fn update(
    definition: &VehicleDefinition,
    state: &mut CircuitState,
    input: &CircuitInputs,
    engine: &EngineView<'_>,
) {
    let Some(circuit) = &definition.fiz.diesel_electric.circuit else {
        return;
    };
    match (circuit, state) {
        (Circuit::Exciter(config), CircuitState::Exciter(state)) => state.update(config, input),
        (Circuit::Compound(config), CircuitState::Compound(state)) => state.update(config, input, engine),
        (Circuit::Alternator(config), CircuitState::Alternator(state)) => state.update(config, input, engine),
        (Circuit::Selective(config), CircuitState::Selective(state)) => {
            state.update(config, selective_motors(definition), input, engine);
        }
        _ => {}
    }
}

/// The motors of the circuit with a branch for each: one on every wheelset, powered or not.
fn selective_motors(definition: &VehicleDefinition) -> usize {
    usize::try_from(definition.fiz.wheels.axles)
        .unwrap_or(0)
        .min(MAX_MOTORS)
}

#[cfg(test)]
pub(crate) mod testing {
    //! The definitions the original proposes for its locomotives, read from its sources: `RSZ_CPP_DIR`.

    use std::path::PathBuf;
    use std::sync::Arc;

    use rsz_text::{Diagnostics, FileBytes, Files};
    use rsz_vehicle_def::fiz::{read_fiz, read_fiz_text};

    use crate::definition::VehicleDefinition;

    struct Disk(PathBuf);

    impl Files for Disk {
        fn open(&self, path: &str) -> std::io::Result<FileBytes> {
            std::fs::read(self.0.join(path)).map(FileBytes::new)
        }
    }

    /// The file of a definition, whose name may have its extension already.
    fn file_of(name: &str) -> String {
        if name.contains('.') {
            name.to_owned()
        } else {
            format!("{name}.fiz")
        }
    }

    /// A definition below `docs`; none without the sources.
    pub fn proposed(folder: &str, name: &str) -> Option<Arc<VehicleDefinition>> {
        let sources = crate::sources::sources()?;
        let faults = Diagnostics::default();
        let fiz = read_fiz(
            &Disk(sources),
            &format!("docs/{folder}/"),
            &file_of(name),
            &faults,
        )
        .expect("the definition of the original");
        Some(VehicleDefinition::new(name, fiz).expect("a whole definition"))
    }

    /// The same with texts of it changed, as (from, to); none without the sources.
    pub fn proposed_changed(
        folder: &str,
        name: &str,
        changes: &[(&str, &str)],
    ) -> Option<Arc<VehicleDefinition>> {
        proposed_telling(folder, name, changes, &Diagnostics::default())
    }

    /// The same, with what is told of the file.
    pub fn proposed_telling(
        folder: &str,
        name: &str,
        changes: &[(&str, &str)],
        faults: &Diagnostics,
    ) -> Option<Arc<VehicleDefinition>> {
        let sources = crate::sources::sources()?;
        let (folder, file) = (format!("docs/{folder}/"), file_of(name));
        let bytes = std::fs::read(sources.join(&folder).join(&file)).expect("the file of the original");
        let mut text = String::from_utf8_lossy(&bytes).replace('\r', "");
        for (from, to) in changes {
            assert!(text.contains(from), "{from} is in the file");
            text = text.replacen(from, to, 1);
        }
        let fiz = read_fiz_text(&Disk(sources), &folder, &file, &text, faults);
        Some(VehicleDefinition::new(name, fiz).expect("a whole definition"))
    }

    /// The comparison of doctest's `Approx`: relative to the larger of the values, and to 1.
    #[track_caller]
    pub fn approx(actual: f64, expected: f64, epsilon: f64) {
        assert!(
            (actual - expected).abs() < epsilon * (1.0 + actual.abs().max(expected.abs())),
            "{actual} is not {expected} within {epsilon}"
        );
    }
}
