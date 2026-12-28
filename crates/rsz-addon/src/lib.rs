// SPDX-License-Identifier: MPL-2.0
//! Add-ons which install by dropping an archive on the launcher.
//!
//! [`inspect`] looks at a `.zip` or a `.7z` as people really pack them and gives a [`Plan`]: what is in it, where it would
//! go, and what is wrong with it. [`Store::install`] carries the plan out, into a folder of the add-on's own outside of the
//! game. [`Store::layers`] and [`read_layers`] give the add-ons which are switched on as layers for [`rsz_vfs`].
//!
//! Archives are taken for hostile: nothing they say decides where a byte is written without having been checked, programs in
//! them are never installed, and scripts only after somebody said so. See [`Fault`] for what they are refused for.

mod archive;
mod check;
mod content;
#[cfg(test)]
mod crash;
mod error;
mod fault;
mod install;
mod layout;
mod limits;
mod manifest;
mod mark;
mod message;
mod names;
mod plan;
mod records;
mod state;
mod store;
#[cfg(test)]
mod store_tests;
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod testing;
mod watch;

pub use content::{Kind, ScriptLanguage};
pub use error::{Error, Result};
pub use fault::{Fault, Severity};
pub use install::{InstallOptions, Scripts};
pub use limits::Limits;
pub use manifest::{Dependency, MANIFEST, Manifest, compare_versions};
pub use message::{Language, Message, keys, template};
pub use plan::{Conflict, InspectOptions, Owner, Plan, PlannedFile, Relation, Script, inspect};
pub use records::FileRecord;
pub use state::{Addon, Package};
pub use store::{Overlap, Problem, Recovery, Store, Verification, mount, read_layers};
pub use watch::{Cancel, Progress, Reporter, Stage, Watch};

/// Compiles the example of the readme.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
