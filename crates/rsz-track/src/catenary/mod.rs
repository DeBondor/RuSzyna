// SPDX-License-Identifier: MPL-2.0
//! Overhead lines made by types, as the newer sceneries have them: poles, brackets, portals, wires which hang by their tension, the
//! devices which tension them, and the direct current which goes through. And power lines beside the railway.
//!
//! - [`Plans`] is what a scenery says, [`Catenary`] the lines put together. [`Catenary::entries`] gives their contact wires as nodes of
//!   the older kind, so that [`crate::Wires`] has them for the pantographs together with the wires of older sceneries.
//! - [`Supply`] is their circuit: substations, outlets with breakers, sections, disconnectors, the voltage under load.
//! - [`WireShape`] tells how much lower or higher the wire is than the straight line between its supports, by the temperature, the
//!   ice and the pantograph.
//! - What is drawn are plain vertices made in code: [`Catenary::poles`] (instances), [`Catenary::bracket`],
//!   [`Catenary::device_shape`], [`Catenary::gantry_shape`], [`Catenary::span_lines`] from afar and [`Catenary::span_shape`] from near,
//!   [`Catenary::ropes`], [`Catenary::fixtures`]. [`Dust`] says how the dust and the snow lie on them.
//! - [`powerline`] has the power lines.
//!
//! `README.md` beside this file has a whole example and the numbers.

pub mod cable;
pub mod cantilever;
pub mod circuit;
pub mod crossing;
pub mod dust;
pub mod entry;
pub mod fitted;
pub mod powerline;
pub mod scene;
pub mod solid;
pub mod span;
pub mod support;
pub mod tension;
pub mod tensioner;
pub mod types;
pub mod wiring;

mod bracket;
mod bypass;
mod digits;
mod factors;
mod hang;
mod joint;
mod look;
mod moor;
mod overlap;
mod places;
mod plans;
mod plates;
mod poles;
mod read;
mod ropes;
mod shape;
mod strung;
mod supply;

#[cfg(test)]
mod tests;

pub use circuit::Resistances;
pub use dust::{Dust, DustFrame, DustRails};
pub use entry::{Plan, Switch};
pub use hang::{HungSpan, Net};
pub use look::{Carrier, Detail, Instance, Model, Poles, WireLine};
pub use plans::Plans;
pub use ropes::{RopeHolder, RopeSpan, Ropes};
pub use scene::Catenary;
pub use shape::{Weather, WireShape};
pub use supply::{Supply, SupplyState};
pub use support::Supports;
pub use types::Types;
