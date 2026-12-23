// SPDX-License-Identifier: MPL-2.0
//! The map of a scenery as plain shapes a program can draw, its stations, the route ahead of a train as a strip, and a schematic
//! view of a station. The crate opens no window and reads no files.
//!
//! - [`Map`] is made once from the entries of a scenery. [`Live`] is the world as it is now.
//! - [`Map::draw`] gives the [`Shape`]s for a [`View`], [`Map::under`] what is under the mouse with the [`Order`]s a player may
//!   give there, as messages of `rsz-net`.
//! - [`Map::strip`] is the route ahead of a train, [`Map::schematic`] a station straightened into parallel tracks.
//! - [`Station`]s are found by name with [`Map::find_stations`]; [`Standing`] is where somebody on foot begins.
#![doc = include_str!("../README.md")]

mod besides;
mod draw;
mod index;
mod legend;
mod lines;
mod map;
mod orders;
mod plan;
mod platforms;
mod posts;
mod route;
mod scan;
mod schematic;
mod shapes;
mod signals;
mod stations;
mod switches;
#[cfg(test)]
mod testing;
mod text;
mod under;

pub use besides::Place;
pub use draw::DrawOptions;
pub use legend::legend;
pub use map::{HIGHLIGHT_DISTANCE, Live, Map, Options, VehicleMark, route_place, train_label};
pub use orders::{Doing, Order};
pub use plan::{Rect, View, plan, world};
pub use platforms::{Platform, PlatformSource, PlatformSurfaces, SizeOf, Standing};
pub use posts::{Kilometre, Post};
pub use route::{Span, Strip, StripEnd, StripItem, StripThing};
pub use schematic::{Neighbour, Piece, Schematic, SchematicPlatform, SchematicSignal};
pub use shapes::{Align, Role, Shape, Theme};
pub use signals::{Aspect, Signal, SignalEvent};
pub use stations::{Station, Stop, eyes_over};
pub use switches::{Control, ControlKind, CrossSwitch, CrossWay, Switch, SwitchState};
pub use text::{Label, Language, TEXTS};
pub use under::{Found, Thing};
