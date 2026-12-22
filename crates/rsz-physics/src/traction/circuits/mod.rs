// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/dieselelectricmaincircuit.h, physics/components/dieselelectriccircuits.cpp
//! The main circuits of the diesel-electric locomotives which are modelled by their own parts.
//!
//! The definition has one of four, [`rsz_vehicle_def::fiz::Circuit`]; the state here is of the same one. In the original
//! `DieselElectricMainCircuit` is their common interface. **Colleague A** writes each model in its file: a function
//! `update(&definition, &mut state, &CircuitInputs)` and the values the vehicle asks for in [`CircuitOutputs`].
//!
//! | File | C++ |
//! |---|---|
//! | [`grouped`] | `groupedmotors/`: the motors in groups on one generator, shared by three of the models |
//! | [`exciter`] | `sm41/`: the generator with an exciter and a regulator of carbon piles |
//! | [`compound`] | `st43/`: the compound generator with a regulator |
//! | [`alternator`] | `sp32/`: the alternator with a rectifier |
//! | [`selective`] | `st44/`: the selective excitation |

pub mod alternator;
pub mod compound;
pub mod exciter;
pub mod grouped;
pub mod selective;

use serde::{Deserialize, Serialize};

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
    pub fn new(circuit: &rsz_vehicle_def::fiz::Circuit) -> Self {
        use rsz_vehicle_def::fiz::Circuit;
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

/// What the vehicle takes from its circuit after a step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CircuitOutputs {
    /// The current of the generator \[A\] (`Current`).
    pub current: f64,
    /// The voltage of the generator \[V\] (`Voltage`).
    pub voltage: f64,
    /// The greatest current of a motor \[A\] (`GreatestMotorCurrent`).
    pub greatest_motor_current: f64,
    /// The moment of each motor \[N m\], in the direction it drives in (`MotorMoment`).
    pub motor_moments: [f64; MAX_MOTORS],
    /// The power taken from the shaft of the engine \[W\] (`ShaftPower`).
    pub shaft_power: f64,
    /// The power of the exciter \[W\] (`ExciterPower`).
    pub exciter_power: f64,
    /// The stage of field shunting (`Stage`).
    pub stage: i32,
    /// A protection holds the engine without load (`IsIdleForced`).
    pub idle_forced: bool,
    /// The engine is held at its idle revolutions (`IsEngineHeldIdling`).
    pub engine_held_idling: bool,
    /// An overcurrent relay tripped (`IsOvercurrentTripped`).
    pub overcurrent_tripped: bool,
}
