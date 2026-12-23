// SPDX-License-Identifier: MPL-2.0
//! The values of a vehicle which are compared with the original, by their names there: the members of `physics::Vehicle`,
//! as tools/cpp-reference writes them.

mod air;
mod diesel;
mod electrics;
mod motion;
mod rest;
mod traction;

use rsz_core::End;
use rsz_dynamics::adhesion::Wheelset;
use rsz_dynamics::coupler::Stop;
use rsz_dynamics::induction_motor::{InductionMotor, Inverter};
use rsz_physics::Vehicle;
use rsz_physics::couplers::state::CouplerState;
use rsz_physics::traction::circuits::CircuitState;
use rsz_physics::traction::circuits::alternator::AlternatorState;
use rsz_physics::traction::circuits::compound::CompoundState;
use rsz_physics::traction::circuits::exciter::ExciterState;
use rsz_physics::traction::circuits::generator::CompoundGeneratorState;
use rsz_physics::traction::circuits::grouped::GroupedState;
use rsz_physics::traction::circuits::selective::SelectiveState;
use rsz_vehicle_def::fiz::EngineKind;

/// A value as the original keeps it. One in single precision is written there as the shortest text which gives it back, which
/// is another number than the same one in double precision, so the two are compared as what they are.
#[derive(Clone, Copy, Debug)]
pub enum Number {
    Double(f64),
    Single(f32),
    /// One this vehicle doesn't keep: the original has something in the field which means nothing for it.
    Unknown,
}

/// The number of a vehicle which keeps one there.
pub fn known(value: Option<f64>) -> Number {
    value.map_or(Number::Unknown, Number::Double)
}

impl Number {
    pub fn double(self) -> f64 {
        match self {
            Self::Double(value) => value,
            Self::Single(value) => f64::from(value),
            Self::Unknown => f64::NAN,
        }
    }

    /// Whether the original has the very same one. A zero with a sign is a zero.
    pub fn is(self, theirs: f64) -> bool {
        match self {
            Self::Double(value) => value == theirs || (value.is_nan() && theirs.is_nan()),
            Self::Single(value) => value == theirs as f32 || (value.is_nan() && theirs.is_nan()),
            Self::Unknown => true,
        }
    }
}

impl From<f64> for Number {
    fn from(value: f64) -> Self {
        Self::Double(value)
    }
}

impl From<f32> for Number {
    fn from(value: f32) -> Self {
        Self::Single(value)
    }
}

macro_rules! whole_numbers {
    ($($kind:ty)*) => {
        $(impl From<$kind> for Number {
            fn from(value: $kind) -> Self {
                Self::Double(f64::from(value))
            }
        })*
    };
}

whole_numbers! { bool u8 u16 i32 u32 }

/// A value of the vehicle by its name in the original.
pub type Column = (&'static str, fn(&Vehicle) -> Number);

macro_rules! columns {
    ($($name:literal => |$vehicle:ident| $value:expr;)*) => {
        &[$(($name, {
            fn value($vehicle: &rsz_physics::Vehicle) -> $crate::support::columns::Number {
                $crate::support::columns::Number::from($value)
            }
            value
        })),*]
    };
}

/// The same value of two places, 0 and 1.
macro_rules! places {
    ([$zero:expr, $one:expr] $($name:literal $rest:literal => |$vehicle:ident, $place:ident| $value:expr;)*) => {
        &[$(
            (concat!($name, "0", $rest), {
                fn value($vehicle: &rsz_physics::Vehicle) -> $crate::support::columns::Number {
                    let $place = $zero;
                    $crate::support::columns::Number::from($value)
                }
                value
            }),
            (concat!($name, "1", $rest), {
                fn value($vehicle: &rsz_physics::Vehicle) -> $crate::support::columns::Number {
                    let $place = $one;
                    $crate::support::columns::Number::from($value)
                }
                value
            }),
        )*]
    };
}

pub(crate) use {columns, places};

/// All that is compared.
pub fn all() -> Vec<Column> {
    [
        motion::ALONE,
        motion::ENDS,
        air::ALONE,
        electrics::ALONE,
        electrics::ENDS,
        traction::ALONE,
        traction::ENDS,
        diesel::ALONE,
        rest::ALONE,
        rest::SIDES,
    ]
    .concat()
}

/// The number of an end in the original.
fn number_of(end: End) -> i32 {
    match end {
        End::Front => 0,
        End::Rear => 1,
    }
}

/// Which part of the coupling of the physical model went solid, by the sign of its force in the original.
fn stop(coupler: &CouplerState) -> i32 {
    match coupler.pair.stop {
        Stop::None => 0,
        Stop::DrawGear => 1,
        Stop::Buffers => -1,
    }
}

/// A value of a wheelset, 0 without one.
fn wheelset(vehicle: &Vehicle, wheelset: usize, value: fn(&Wheelset) -> f64) -> f64 {
    let wheelsets = vehicle.state.body.wheels.wheelsets.wheelsets();
    wheelsets.get(wheelset).map_or(0.0, value)
}

/// A value of the induction motors, that of motors nobody ever ran for a vehicle without them.
fn motor(vehicle: &Vehicle, value: fn(&InductionMotor) -> f64) -> f64 {
    let motor = vehicle.state.traction.induction.as_ref();
    motor.map_or_else(|| value(&InductionMotor::default()), value)
}

fn inverter(vehicle: &Vehicle, index: usize, value: fn(&Inverter) -> f64) -> f64 {
    let motor = vehicle.state.traction.induction.as_ref();
    motor
        .and_then(|motor| motor.inverters.get(index))
        .map_or(0.0, value)
}

fn exciter(vehicle: &Vehicle, value: fn(&ExciterState) -> f64) -> f64 {
    match &vehicle.state.traction.circuit {
        Some(CircuitState::Exciter(circuit)) => value(circuit),
        _ => 0.0,
    }
}

fn compound(vehicle: &Vehicle, value: fn(&CompoundState) -> f64) -> f64 {
    match &vehicle.state.traction.circuit {
        Some(CircuitState::Compound(circuit)) => value(circuit),
        _ => 0.0,
    }
}

fn alternator(vehicle: &Vehicle, value: fn(&AlternatorState) -> f64) -> f64 {
    match &vehicle.state.traction.circuit {
        Some(CircuitState::Alternator(circuit)) => value(circuit),
        _ => 0.0,
    }
}

fn selective(vehicle: &Vehicle, value: fn(&SelectiveState) -> f64) -> f64 {
    match &vehicle.state.traction.circuit {
        Some(CircuitState::Selective(circuit)) => value(circuit),
        _ => 0.0,
    }
}

fn compound_generator(vehicle: &Vehicle, value: fn(&CompoundGeneratorState) -> f64) -> f64 {
    match &vehicle.state.traction.circuit {
        Some(CircuitState::Compound(circuit)) => value(&circuit.generator),
        Some(CircuitState::Exciter(circuit)) => value(&circuit.generator),
        _ => 0.0,
    }
}

/// The regulator of the ST43 or of the SP32.
fn regulator(vehicle: &Vehicle) -> f64 {
    compound(vehicle, |circuit| circuit.regulator) + alternator(vehicle, |circuit| circuit.regulator)
}

/// A value of the groups of motors of a circuit with its own parts.
fn groups(vehicle: &Vehicle, value: fn(&GroupedState) -> f64) -> f64 {
    match &vehicle.state.traction.circuit {
        Some(CircuitState::Compound(circuit)) => value(&circuit.shared),
        Some(CircuitState::Alternator(circuit)) => value(&circuit.shared),
        Some(CircuitState::Exciter(circuit)) => value(&circuit.shared),
        _ => 0.0,
    }
}

/// A value the vigilance device only has with `StandAwareDelay`, by its place in the snapshot.
fn standing(vehicle: &Vehicle, place: usize) -> Number {
    let state = vehicle.state.security.protection.security.snapshot();
    // the last one of any device is the cab
    known(state[..state.len() - 1].get(place).copied())
}

/// The fields the original has for the hyperbola of a diesel-electric and uses for series and induction motors too.
fn shared_with_diesels(vehicle: &Vehicle, value: f64) -> Number {
    let electric = [
        EngineKind::ElectricSeriesMotor,
        EngineKind::ElectricInductionMotor,
    ];
    known(electric.contains(&vehicle.definition().engine()).then_some(value))
}
