// SPDX-License-Identifier: MPL-2.0
//! Air brakes: distributors, driver valves, friction materials, blending.
//!
//! The crate knows no vehicle. A vehicle owns an [`AnyDistributor`] (the valve with the reservoirs and the cylinders)
//! and two [`AnyHandle`]s (the driver's valve of the train brake and the one of the independent brake), tells them the
//! pressures of its pipes every step, and puts the flows they return into the pipes.
//!
//! Units, everywhere in this crate, are those of the MaSzyna formulas and not SI:
//! - pressures in bar over the atmosphere, volumes in litres; the "volume" of air in a reservoir is its capacity times
//!   its pressure, and a flow is a volume of that kind, per second or per step as the function says;
//! - speeds in km/h, forces on the blocks in kN, masses in kg.
//!
//! The numbers and the order of the calculations are those of the C++, in `f64`, so that the two can be compared bit
//! for bit. Keep them so: `a * b * c` is not `a * (b * c)`.
//!
//! Every valve is a plain struct which can be cloned, compared and serialised, and that is its snapshot: the lists
//! `reservoirs()`, `latches()` and `pressures()` of the C++ have no counterpart here.

#[macro_use]
mod macros;

pub mod consist;
pub mod distributors;
pub mod flags;
pub mod flow;
pub mod friction;
pub mod handles;
pub mod kinds;
pub mod load;
#[cfg(test)]
mod original;
pub mod positions;
pub mod relay;
pub mod reservoir;

pub use consist::ConsistBlending;
pub use distributors::{
    AnyDistributor, Distributor, DistributorBase, DistributorConfig, DistributorInput, DistributorSetup,
    InitialState,
};
pub use flags::{BrakeDelays, BrakeStatus, DistributorSounds, OperatingModes, UniversalButtons};
pub use friction::{BrakeMaterial, FrictionPair};
pub use handles::{AnyHandle, DriverHandle, HandleBase, HandleInput, HandleParams, HandleSound};
pub use kinds::{BrakeSubsystem, BrakeSystem, DistributorKind, HandleKind, LocalBrakeKind};
pub use load::{LoadWeighing, load_coefficient};
pub use positions::{HandlePosition, PositionTable};
pub use reservoir::{BrakeCylinder, Reservoir};

/// The bore of the 1" brake pipe used in the flow calculations of the original.
pub const PIPE_BORE: f64 = 0.7917;
/// The section of the 1" brake pipe in litres per metre, which keeps volumes in litres and lengths in metres.
pub const PIPE_SECTION: f64 = 0.5067;
/// How many positions the handle of the independent brake has.
pub const LOCAL_BRAKE_POSITIONS: i32 = 10;
/// The most positions the handle of the train brake may have.
pub const MAIN_BRAKE_MAX_POSITION: i32 = 10;
/// How many positions the wheel of the hand brake has.
pub const HAND_BRAKE_POSITIONS: i32 = 20;

/// Keeps the example of the README working.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct Readme;
