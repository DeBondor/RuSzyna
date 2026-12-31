// SPDX-License-Identifier: MPL-2.0
//! The scripts of the content, kept away from the rest of the computer.
//!
//! - [`lua`]: the Lua scripts of sceneries. They reach the simulation through the trait [`World`] only, and files through
//!   the two folders of [`Folders`]; a script which fails, hangs or takes too much memory is stopped and reported.
//!   [`events`] has the events they make.
//! - [`screen`]: the screens of cabs and signs in Lua and WebAssembly, which give plain pictures and commands.
//! - [`ladder`]: the programmable controller of a vehicle, in ladder logic, and how it is joined with the vehicle.

pub mod circuits;
pub mod events;
pub mod files;
pub mod ladder;
pub mod lua;
pub mod pattern;
pub mod request;
pub mod screen;
pub mod world;

pub use events::ScriptEvents;
pub use files::Folders;
pub use lua::{Level, Limits, LogLine, RestoreError, SaveError, SceneryScripts, ScriptError, StopReason};
pub use world::{
    Cause, CellValues, CircuitId, HandlerCall, HandlerId, LauncherId, NewEvent, SimulationTime, World,
};
