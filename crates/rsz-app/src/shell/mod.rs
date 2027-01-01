// SPDX-License-Identifier: MPL-2.0
//! What is around the game: the command line, the log, the window, and the mode without one.

pub mod args;
mod card_times;
pub mod console;
#[cfg(feature = "diagnostics")]
mod diagnostics;
pub mod guard;
pub mod headless;
pub mod log;
mod mac;
mod others;
mod part_times;
mod presenter;
mod recovery;
pub mod start;
pub mod window;
