// SPDX-License-Identifier: MPL-2.0
//! Signals as objects: what a signal tells a train ([`Indication`]), which aspect it shows for what is asked of it and for
//! the signal after it ([`SignallingSystem`]), and the signals of a line which follow one another ([`SignalNetwork`]).
//!
//! Most sceneries run their signals by events and memory cells written into templates, and these stay the truth. A
//! [`SignalNetwork`] understands the events of the templates (`<signal>_s10`) and gives the memory cell and the lights they
//! would write, so that drivers and events which read the cell see no difference. Newer sceneries write their signals as statements
//! (`node ... signal ... endsignal`), and those are run by such a network: [`SignalTable`] has them.
//!
//! [`FoundSignals`] are the signals of a real scenery: found among its events, with what each can show and by which event, so that
//! one can say what a signal means now ([`FoundSignal::shown`]) and ask it for an aspect in the scenery's own way.
//! [`scenery_routes`] are the routes a scenery sets by itself, with the conditions it has for them.

mod aliases;
mod cell;
mod found;
mod indication;
mod lamps;
mod network;
mod polish;
mod polish_table;
mod routes;
mod system;
mod written;

pub use aliases::{CellCondition, SignalAlias, SignalRequest, aliases_of, announcing_event};
pub use cell::{AspectOverride, CellContext, SignalCell, cell_of};
pub use found::{AspectEvent, Doubt, FoundSignal, FoundSignals, Outcome, Shown, cell_read_at, switch_events};
pub use indication::*;
pub use lamps::Lights;
pub use network::{SignalDefinition, SignalNetwork, SignalState};
pub use polish::PolishSignals;
pub use routes::{Cleared, SceneryRoute, scenery_routes, switches_thrown};
pub use system::{Day, SignallingSystem, edition_on, in_force_on, system, system_on};
pub use written::SignalTable;
pub(crate) use written::{Change, WrittenSignal, cell_suffix, kind_of, reading_suffix};
