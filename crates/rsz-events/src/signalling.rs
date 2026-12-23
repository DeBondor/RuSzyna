// SPDX-License-Identifier: MPL-2.0
//! Signals as objects: what a signal tells a train ([`Indication`]), which aspect it shows for what is asked of it and for
//! the signal after it ([`SignallingSystem`]), and the signals of a line which follow one another ([`SignalNetwork`]).
//!
//! The sceneries of today run their signals by events and memory cells written into templates; the game of the C++ version
//! doesn't use this part yet either. It stands ready for signals which work out their aspect themselves. A
//! [`SignalNetwork`] understands the events of the templates (`<signal>_s10`) and gives the memory cell and the lights they
//! would write, so that drivers and events which read the cell see no difference.

mod aliases;
mod cell;
mod indication;
mod network;
mod polish;
mod polish_table;
mod system;

pub use aliases::{CellCondition, SignalAlias, SignalRequest};
pub use cell::{AspectOverride, CellContext, SignalCell, cell_of};
pub use indication::*;
pub use network::{SignalDefinition, SignalNetwork, SignalState};
pub use polish::PolishSignals;
pub use system::{Day, SignallingSystem, edition_on, system, system_on};
