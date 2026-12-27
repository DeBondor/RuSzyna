// SPDX-License-Identifier: MPL-2.0
//! Reads the content of the game with all the parsers, follows what it names, and tells what is missing or wrong: in which
//! file and line, in plain words, and how to repair it.
//!
//! ```no_run
//! use std::sync::Arc;
//!
//! use rsz_addon::Language;
//! use rsz_check::{Options, TextOptions, Watch, check};
//! use rsz_vfs::{Layer, LayerSource, Vfs};
//!
//! let game = Layer::scan(LayerSource::installation("D:/MaSzyna"))?;
//! let addon = Layer::scan(LayerSource::addon("my-wagon", "D:/work/my-wagon"))?;
//! let vfs = Vfs::new(vec![Arc::new(game), Arc::new(addon)])?;
//!
//! let options = Options { layer: Some("my-wagon".into()), ..Options::default() };
//! let watch = Watch::default(); // a clone of watch.cancel stops the check from another thread
//! let report = check(&vfs, &options, &watch)?;
//! println!("{}", report.to_text(&TextOptions::new(Language::Polish)));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! The content is never changed, and nothing of it is run: of scripts it is only seen whether they are there.

mod check;
mod entries;
mod fault;
mod find;
mod hints;
mod materials;
mod models;
mod output;
mod package;
mod recorder;
mod report;
pub mod room;
mod sceneries;
#[cfg(test)]
mod testing;
pub mod texts;
mod textures;
mod track_foul;
mod tracks;
mod vehicles;
mod watch;
mod work;

pub use check::{Error, Options, Terrain, check};
pub use fault::{Fault, Hint, Kind};
pub use output::TextOptions;
pub use package::{Package, PackageError};
pub use report::{Group, LayerInfo, MOST_FAULTS, Report, shape};
pub use watch::{Progress, Stage, Watch};
