// SPDX-License-Identifier: MPL-2.0
//! Vehicle definitions as typed data, so that nothing which simulates, draws or plays a vehicle has to see their text.
//!
//! - [`fiz`]: how a vehicle drives, from its `.fiz`;
//! - [`mmd`]: how it looks, moves and sounds, from its `.mmd`, with its [`cab`]s, their [`screens`] and [`sound`]s;
//! - [`vehicle`]: both of them for a vehicle of a scenery;
//! - [`textures`]: the databases of vehicles and skins for the launcher;
//! - [`load`]: the weights of the loads.
//!
//! The files are asked for by [`rsz_text::Files`], and faults of their text go to [`rsz_text::Diagnostics`].
#![warn(missing_docs)]
#![allow(rustdoc::broken_intra_doc_links)] // units stand in brackets, as [m]

mod macros;

pub mod cab;
pub mod fiz;
pub mod load;
pub mod mmd;
pub mod screens;
pub mod sound;
pub mod textures;
pub mod vehicle;

pub use fiz::{FizDef, read_fiz};
pub use mmd::{Mmd, read_mmd};
pub use textures::{VehicleDatabase, read_textures};
pub use vehicle::{VehicleDef, VehicleSource, read_vehicle};
