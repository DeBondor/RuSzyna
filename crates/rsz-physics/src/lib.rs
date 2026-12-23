// SPDX-License-Identifier: MPL-2.0
//! The physics of the vehicles: the circuits, the motors, the diesel engine, the air, the body on its wheels, the commands,
//! and the trains they make.
//!
//! A vehicle ([`Vehicle`]) is a definition shared by all of its kind ([`VehicleDefinition`]) and a state ([`VehicleState`]).
//! All vehicles are in a [`Fleet`], which steps them ([`fleet`]); one step is in [`step`]. The world gives plain values
//! ([`input`]) and gets distances and events ([`event`]) back. Whoever does something to a vehicle gives it a
//! [`VehicleCommand`].
//!
//! Not everything of the original is written yet. What is missing says so: [`unported()`] lists it, and
//! [`Fleet::take_unported`] tells what a run asked for in vain.

pub mod air;
pub mod body;
pub mod cab;
pub mod collisions;
pub mod commands;
pub mod controllers;
pub mod couplers;
pub mod definition;
pub mod diesel;
pub mod doors;
pub mod electrics;
pub mod event;
pub mod fleet;
pub mod input;
pub mod load;
mod numbers;
pub mod offtrack;
pub mod rig;
pub mod road;
pub mod security;
pub mod settings;
pub mod state;
pub mod step;
pub mod traction;
pub mod types;
mod unported;
pub mod vehicle;

pub use commands::{CommandError, CommandResult, VehicleCommand};
pub use definition::{DefinitionError, DefinitionWarning, VehicleDefinition};
pub use event::{Event, VehicleEvent};
pub use fleet::{Fleet, FleetSnapshot, FrameTime, Movement, RestoreError, Turn};
pub use input::{Neighbour, TrackShape, TrackSurface, VehicleInput, Weather};
pub use settings::Settings;
pub use state::{Detail, Driver, VehicleState};
pub use unported::list as unported;
pub use vehicle::{Placement, Vehicle};

/// Keeps the example of the README working.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct Readme;
