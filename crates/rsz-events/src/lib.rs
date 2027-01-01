// SPDX-License-Identifier: MPL-2.0
//! Events, memory cells and launchers: the logic by which sceneries run their signals and traffic.
//!
//! [`Program`] is what the scenery says: its events, memory cells, launchers and insulated sections, with their names
//! resolved. It never changes, and everybody who reads the same scenery makes the same one. [`Events`] runs it.
//! [`State`] is all that changes, and it is small: who joins a session late reads the scenery and gets the state.
//!
//! What an event does to the rest of the world leaves as an [`Effect`], and what it has to know of the vehicles is asked
//! of a [`World`]. Events run in the order the original runs them in.
//!
//! Tracks, wires, models, sounds and power sources are numbered by their kind, from 0, in the order the scenery has them.
//!
//! ```
//! use std::sync::Arc;
//! use rsz_core::{TrackId, VehicleId};
//! use rsz_events::{Effect, Events, Linker, Moment, Options, World};
//! use rsz_scenery::Scenery;
//! use rsz_text::{Diagnostics, MemoryFiles};
//!
//! #[derive(Default)]
//! struct Yard(Vec<Effect>);
//! impl World for Yard {
//!     fn vehicles_on(&self, _: TrackId) -> Vec<VehicleId> { Vec::new() }
//!     fn has_driver(&self, _: VehicleId) -> bool { false }
//!     fn driver_in_charge(&self, _: VehicleId) -> Option<VehicleId> { None }
//!     fn apply(&mut self, effect: Effect) { self.0.push(effect) }
//! }
//!
//! let mut files = MemoryFiles::default();
//! files.insert("scenery/yard.scn", "node -1 0 lamp model 0 0 0 0 lamp.t3d none endmodel
//!     event lamp_on lights 2 lamp 1 endevent");
//! let scenery = Scenery::read(&files, "yard.scn", &Default::default(), &Diagnostics::default())?;
//! let program = Arc::new(Linker::link(&scenery.entries, &Options::default(), &|_, _| true));
//!
//! let mut world = Yard::default();
//! let mut events = Events::new(program, 1);
//! events.launch_named(&mut world, "lamp_on", None);
//! for step in 0..=201 {
//!     events.begin_step(&mut world, Moment { now: f64::from(step) * 0.01, dt: 0.01, ..Moment::default() });
//!     events.finish_step(&mut world, &[]);
//! }
//! assert!(matches!(world.0[0], Effect::Lights { .. }));
//! # Ok::<(), rsz_scenery::Error>(())
//! ```

mod by_hand;
mod cell;
pub mod crew;
mod environment;
mod events;
mod heard;
mod ids;
mod launcher;
mod link;
mod loose;
mod motion;
mod program;
mod queue;
mod run;
mod section;
pub mod signalling;
mod signals;
mod standing;
mod state;
mod substitute;
mod world;

#[cfg(test)]
mod testing;

pub use cell::{Contents, SignCommand};
pub use environment::{Environment, EnvironmentChange};
pub use events::{Events, Moment, Sign};
pub use heard::Heard;
pub use ids::{LauncherId, PartId, PowerSourceId, SectionId, SoundId};
pub use launcher::loose::LooseLauncher;
pub use launcher::{Observer, TrainPlace};
pub use link::{HasSubmodel, Linker, Options};
pub use loose::LooseParts;
pub use motion::MovedPart;
pub use program::{ChildEvent, Fault, Passage, PowerPole, Problem, Program, Subject, Wanted};
pub use run::Question;
pub use section::delay_behind;
pub use standing::Standing;
pub use state::{Mismatch, QueuedRun, State};
pub use substitute::Substitutes;
pub use world::{Effect, Note, Play, SceneNode, TrainFacts, VehicleFacts, World};
