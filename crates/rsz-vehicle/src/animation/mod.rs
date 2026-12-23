// SPDX-License-Identifier: MPL-2.0
//! What moves on the model of a vehicle, and what of it is shown.
//!
//! [`Parts`] finds the moving parts of a vehicle once; [`Parts::motions`] tells how each of them stands now, by the name of its
//! submodel, for a renderer or for the people who walk. [`look`] tells which of the couplers, hoses and lamps are shown.

pub mod doors;
pub mod interior;
pub mod look;
pub mod mirrors;
pub mod pantograph;
mod parts;
pub mod wheels;

pub use parts::{Moves, Part, Parts, Piece};
