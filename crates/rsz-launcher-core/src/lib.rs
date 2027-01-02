// SPDX-License-Identifier: MPL-2.0
//! What the launcher does, without its window.
#![warn(missing_docs)]

pub mod addons;
pub mod classic;
pub mod date;
pub mod devices;
pub mod diagnosis;
pub mod find;
pub mod folders;
pub mod launcher;
pub mod library;
pub mod play;
pub mod portraits;
pub mod profile;
pub mod program;
pub mod recordings;
pub mod run;
pub mod saves;
pub mod sessions;
pub mod settings;
mod store;
pub mod system;
pub mod text;
pub mod train;
pub mod updates;

/// The examples of the readme are compiled with the tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
