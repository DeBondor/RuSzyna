// SPDX-License-Identifier: MPL-2.0
//! What belongs to the [power lines](crate::catenary::powerline) beside their poles and conductors: the catalogues which come with sets of
//! models, the lamps drawn with models of the game, and whether a line is one which could stand.
//!
//! ```no_run
//! # fn show(files: &rsz_vfs::Vfs, entries: &[rsz_scenery::Entry], diagnostics: &rsz_text::Diagnostics) {
//! use rsz_track::catenary::powerline::PowerLines;
//! use rsz_track::power_lines::{LampModels, PowerCatalog, findings};
//!
//! let catalog = PowerCatalog::open(files, files).unwrap_or_default();
//! let mut lines = PowerLines::new(entries, &catalog.catalog, diagnostics);
//! // the lamps with a model of the game: their boxes are gone from the shapes of the poles afterwards
//! let lamps = LampModels::hang(&mut lines, &catalog, files, diagnostics);
//! for lamp in lamps.instances(&lines) {
//!     let _model = &lamps.models[lamp.model].model; // drawn with the transform `lamp.at`, lit as the pole `lamp.pole` is
//! }
//! // for who makes sceneries
//! for finding in findings(&lines, &catalog) {
//!     println!("{finding}");
//! }
//! # }
//! ```

mod catalog;
mod design;
mod fit;
mod lamps;

pub use catalog::{FileRemark, LampLook, PowerCatalog, SpunPole, Strength};
pub use design::{
    Bending, Finding, Pull, WireState, bending_of, clearance_in, equivalent_top_force, findings,
    greatest_tension, lamps_clash, least_clearance, tension_of, wire_states,
};
pub use fit::{FitAxis, FitMeasure, LampFit};
pub use lamps::{LampInstance, LampModel, LampModels};

#[cfg(test)]
mod tests;
