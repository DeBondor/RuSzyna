// SPDX-License-Identifier: MPL-2.0
//! The simulation as a whole: a scenery with its trains, drivers, signals, weather and people, without pictures, sounds or a network.
//!
//! - [`load::Content`] is a scenery read: what never changes while it is played. Any number of simulations run on one.
//! - [`Simulation`] is one of them. [`Simulation::step`] takes it on by a frame of [`FRAME`] seconds, always the same way: from the
//!   same start and the same [`Action`]s comes the same state, to the bit, on any number of threads.
//! - [`Action`] is what players do. Each is checked for whether they may and whether their person can reach it.
//! - [`Happening`] is what happened, for the ear, the eye and the log; [`Simulation::view`] is how everything stands, for a renderer.
//! - [`Saved`] is the whole state, to be saved and to be sent to who joins.
//! - [`net`] joins a simulation to a session of `rsz-net`.
//!
//! ```no_run
//! use rsz_core::glam::DVec3;
//! use rsz_sim::load::{Content, Watch, Wish};
//! use rsz_sim::{Rules, Simulation};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! # let files: rsz_vfs::Vfs = rsz_vfs::Vfs::new(Vec::new())?;
//! let wish = Wish { scenery: "testowo_jazda.scn".into(), ..Wish::default() };
//! let content = Content::load(files, &wish, &Watch::new())?;
//! let mut simulation = Simulation::new(&content, Rules::default());
//! let me = simulation.enter_alone("Player", DVec3::new(-5.2, 1.5, 30.0), 0.0);
//! for _ in 0..50 {
//!     simulation.step();
//! }
//! for happening in simulation.take_happenings() {
//!     println!("{happening:?}");
//! }
//! # let _ = me;
//! # Ok(())
//! # }
//! ```

pub mod action;
pub mod happening;
pub mod inspect;
pub mod load;
pub mod movement;
#[cfg(feature = "net")]
pub mod net;
pub mod objects;
pub mod pace;
pub mod people;
pub mod planet;
pub mod record;
pub mod regions;
pub mod rules;
pub mod save;
mod script;
pub mod signals;
pub mod sim;
pub mod trackside;
pub mod trial;
pub mod view;

pub use action::{Action, Conducting, Leaving, Refusal, Right, Rights, Tending};
pub use happening::Happening;
pub use inspect::Inspection;
pub use people::{Player, walker_of};
pub use rules::{Difficulty, Rules};
pub use save::{RestoreError, SaveError, Saved};
pub use sim::{EndedLog, FRAME, STEPS, Simulation};
pub use view::{ShakePose, WorldView};

/// The example of the README has to compile.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
