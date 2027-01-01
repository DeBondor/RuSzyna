// SPDX-License-Identifier: MPL-2.0
//! Sceneries: `.scn`, `.scm`, `.inc`, `.ctr` and timetables as plain data.
//!
//! [`read`] goes through a scenery with all it includes and hands it to a [`Visitor`] part by part: the tracks, wires,
//! models, vehicles, events and settings as [`Entry`] values in the order of the text, the triangles and the lines in
//! chunks. Everything is in the coordinates of the world: `origin`, `scale` and `rotate` are applied. Nothing here does
//! anything: names are only names, and no file but the text of the scenery is opened.
//!
//! [`Scenery`] keeps all of it, for small sceneries and for tests. [`read_header`] reads only what a launcher shows, and
//! [`ScenarioIndex`] has the same of a scenery whose files are gone. [`timetable::Timetable`] reads the timetable a trainset
//! names. [`read_packaged`] reads the maps of a scenery from the packages of the newer versions, see [`world`].
//!
//! ```
//! use rsz_scenery::{Item, Options, Scenery};
//! use rsz_text::{Diagnostics, MemoryFiles};
//!
//! let mut files = MemoryFiles::default();
//! files.insert("scenery/yard.scn", "origin 100 0 0 include lamp.inc yard_1 end endorigin");
//! files.insert("scenery/lamp.inc", "node 500 0 (p1)_lamp model 1 0 2 90 lamp.t3d none lights 1 endmodel");
//!
//! let diagnostics = Diagnostics::default();
//! let scenery = Scenery::read(&files, "yard.scn", &Options::default(), &diagnostics)?;
//! let Item::Model(lamp) = &scenery.entries[0].item else { panic!("the lamp comes first") };
//! assert_eq!(lamp.node.name.as_deref(), Some("yard_1_lamp"));
//! assert_eq!(lamp.position.x, 101.0);
//! assert!(diagnostics.is_empty());
//! # Ok::<(), rsz_scenery::Error>(())
//! ```

use std::sync::Arc;

pub mod cache;
mod condition;
pub mod config;
mod divide;
mod event;
mod event_read;
pub mod far;
mod geometry;
pub mod ground;
mod header;
pub mod heightmap;
pub mod heights;
mod includes;
mod index;
mod input;
mod lamp;
mod load;
mod model;
pub mod near;
mod nodes;
mod place;
pub mod planet;
pub mod powerline;
mod scene;
mod settings;
pub mod signal;
mod sources;
mod stretch;
mod terrain;
pub mod timetable;
mod track;
mod track_attributes;
mod traction;
mod vehicle;
mod weather;
pub mod world;

pub use condition::{Comparison, Condition, Operator, Pass};
pub use divide::OVERHANG;
pub use event::{Action, Animation, CellValues, Child, Command, DisconnectorState, Event, Parts};
pub use geometry::{CELL, LineLook, Lines, MOST_VERTICES, Surface, TemplateShape, Triangles, Vertex};
pub use ground::BinaryGround;
pub use header::{Georeference, Header, Link, Mark, read_header};
pub use includes::Includes;
pub use index::{FileText, IndexError, ScenarioIndex, SceneryStatement, SceneryTrainset};
pub use lamp::{LampState, MODEL_LIGHTS, Surroundings as LampSurroundings, USUAL_DARKNESS};
pub use model::Model;
pub use nodes::{CellCheck, Launcher, MemoryCell, Sound, Timing, Trigger};
pub use place::Place;
pub use scene::{
    Entry, Error, Item, Node, Options, Scenery, ShapesOf, Summary, Visitor, read, read_from, read_packaged,
};
pub use settings::{Atmosphere, CAMERAS, Camera, Time};
pub use sources::{LargeFile, LargeFiles, Sources};
pub use track::*;
pub use track_attributes::*;
pub use traction::*;
pub use vehicle::{Assignment, Load, OwnTrack, PERMANENT_COUPLING, Trainset, Vehicle};
pub use weather::{WeatherEntry, WeatherFault, weather_entries};

/// A name out of a scenery. The same name is shared by those who use it.
pub type Name = Arc<str>;
