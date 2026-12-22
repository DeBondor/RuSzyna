// SPDX-License-Identifier: MPL-2.0
//! The scripts of the content, kept away from the rest of the computer.
//!
//! - [`lua`]: the Lua scripts of sceneries. They reach the simulation through the trait [`World`] only, and files through
//!   the two folders of [`Folders`]; a script which fails, hangs or takes too much memory is stopped and reported.
//! - [`ladder`]: the programmable controller of a vehicle, in ladder logic, without Lua.
//!
//! What a replacement of the Python cab screens has to do is described in `README.md`; it isn't in this crate yet.

pub mod circuits;
pub mod files;
pub mod ladder;
pub mod lua;
pub mod pattern;
pub mod world;

pub use files::Folders;
pub use lua::{Level, Limits, LogLine, SceneryScripts, ScriptError, StopReason};
pub use world::{CellValues, CircuitId, HandlerCall, HandlerId, NewEvent, World};
