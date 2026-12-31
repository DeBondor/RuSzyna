// SPDX-License-Identifier: MPL-2.0
//! The map of a scenery as plain shapes a program can draw, its stations, the route ahead of a train as a strip, and a schematic
//! view of a station. The crate opens no window and reads no files.
//!
//! - [`Map`] is made once from the entries of a scenery. [`Live`] is the world as it is now.
//! - [`Map::draw`] gives the [`Shape`]s for a [`View`], [`Map::under`] what is under the mouse with the [`Order`]s a player may
//!   give there, as messages of `rsz-net`.
//! - [`Map::strip`] is the route ahead of a train, [`Map::schematic`] a station straightened into parallel tracks.
//! - A route from a signal is chosen with [`Map::route_start`] and [`Map::route_end`]; those which are set are drawn from the
//!   [`Dispatched`] of a [`Moment`].
//! - [`Station`]s are found by name with [`Map::find_stations`]; [`Standing`] is where somebody on foot begins.
//!
//! ```
//! use std::sync::Arc;
//! use rsz_events::{Events, Linker};
//! use rsz_map::{DrawOptions, Live, Map, Options, View, plan};
//! use rsz_net::roles::Role;
//! use rsz_scenery::Scenery;
//! use rsz_text::{Diagnostics, MemoryFiles};
//! use rsz_track::{Names, Network, Settings, Wires};
//!
//! // the tracks find their events by the names of the program
//! struct Known<'a>(&'a rsz_events::Program);
//! impl Names for Known<'_> {
//!     fn event(&self, name: &str) -> Option<rsz_core::EventId> { self.0.event(name) }
//! }
//!
//! let mut files = MemoryFiles::default();
//! files.insert("scenery/halt.scn", "
//!     node -1 0 t track normal 0 1.435 0.15 25 20 0 flat vis rail 4 bed 0.2 0.5 1.1
//!         0 0 0 0 0 0 0 0 0 0 0 0 300 0 0 event2 board event2 sem_info endtrack
//!     event board putvalues 0 none -2 0 200 PassengerStopPoint:Nowa_Wieś 0 122 endevent
//!     node -1 0 a_sem_mem memcell -2 0 250 SetVelocity 0 0 none endmemcell
//!     event sem_info getvalues 0 a_sem_mem endevent
//!     event a_s2 updatevalues 0 a_sem_mem SetVelocity -1 -1 endevent");
//! let told = Diagnostics::default();
//! let entries = Scenery::read(&files, "halt.scn", &Default::default(), &told)?.entries;
//! let program = Linker::link(&entries, &Default::default(), &|_, _| true);
//! let network = Network::new(&entries, &Known(&program), Settings::default(), &told);
//! let wires = Wires::new(&entries, &told);
//! let events = Events::new(Arc::new(program), 1);
//!
//! let map = Map::new(&entries, &network, &wires, &events, &Options::default());
//! let station = map.find_stations("nowa wies").next().ok_or("no such station")?;
//! assert!(station.standing.is_some());
//!
//! let live = Live::new(&network, &wires, &events, &[]);
//! let view = View::of(map.bounds(), [640.0, 480.0], 20.0);
//! assert!(!map.draw(&view, &live, &live.marks(), &DrawOptions::default()).is_empty());
//!
//! let found = map.under(plan(map.signals()[0].position), 5.0, &live);
//! let order = &found[0].orders[0];
//! assert!(order.is_allowed(Role::Dispatcher.permissions()));
//! let message = order.change(); // for the host
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod besides;
mod dispatch;
mod draw;
mod index;
mod legend;
mod lines;
mod map;
mod moment;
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
pub use dispatch::{
    Dispatched, LockedRoute, ObstacleMark, ProposedRoute, RouteEnd, RoutePart, RouteState,
};
pub use draw::DrawOptions;
pub use legend::legend;
pub use map::{HIGHLIGHT_DISTANCE, Live, Map, Options, VehicleMark, route_place, train_label};
pub use moment::Moment;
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
