// SPDX-License-Identifier: MPL-2.0
//! Sceneries: .scn, .scm, .inc, .ctr and timetables as plain data.

use std::sync::Arc;

mod condition;
mod event;
mod event_read;
mod geometry;
mod header;
mod input;
mod load;
mod model;
mod nodes;
mod place;
mod scene;
mod settings;
mod terrain;
pub mod timetable;
mod track;
mod track_attributes;
mod traction;
mod vehicle;

pub use condition::{Comparison, Condition, Operator, Pass};
pub use event::{Action, Animation, CellValues, Child, Command, DisconnectorState, Event, Parts};
pub use header::{Georeference, Header, Link, Mark, read_header};
pub use geometry::{CELL, LineLook, Lines, MOST_VERTICES, Surface, Triangles, Vertex};
pub use model::Model;
pub use nodes::{CellCheck, Launcher, MemoryCell, Sound, Timing, Trigger};
pub use place::Place;
pub use scene::{Entry, Error, Item, Node, Options, Scenery, Summary, Visitor, read};
pub use settings::{Atmosphere, CAMERAS, Camera, Time};
pub use track::*;
pub use track_attributes::*;
pub use traction::*;
pub use vehicle::{Assignment, Load, OwnTrack, PERMANENT_COUPLING, Trainset, Vehicle};

/// A name out of a scenery. The same name is shared by those who use it.
pub type Name = Arc<str>;
