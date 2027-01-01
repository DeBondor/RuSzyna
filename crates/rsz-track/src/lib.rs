// SPDX-License-Identifier: MPL-2.0
//! The tracks and the overhead wire of a scenery, joined, and the movement along them.
//!
//! - [`Network`] is made from the entries of a scenery. What never changes is in [`Track`] and [`Segment`]; what does
//!   (switches, vehicles, damage, limits, buckles, snow) is in [`TrackState`], and [`Network::save`] gives all of it as a small
//!   [`State`].
//! - [`Follower`] is an axle. It goes along the tracks, over switches and crossings, and tells what it set off as [`Effect`]s:
//!   the crate itself runs no events.
//! - [`Wires`] is the overhead wire with its power sources: the voltage under a load, and the wire a pantograph touches.
//! - [`mesh`] gives what is to be drawn, as plain vertices.
//! - [`wayside`] has the points of the train protection beside the line and the track side of the ETCS, [`road`] the roads, junctions and
//!   level crossings of newer sceneries, [`check`] the check of the tracks.
//!
//! ```
//! use rsz_core::VehicleId;
//! use rsz_track::{Follower, Network, NoNames, Run, Settings, Train, Wires};
//!
//! let diagnostics = rsz_text::Diagnostics::default();
//! # let entries: Vec<rsz_scenery::Entry> = Vec::new();
//! // `entries` are those of `rsz_scenery::Scenery`, in the order of the text
//! let mut network = Network::new(&entries, &NoNames, Settings::default(), &diagnostics);
//! let mut wires = Wires::new(&entries, &diagnostics);
//!
//! let mut run = Run {
//!     vehicle: VehicleId(0),
//!     train: Train { speed_kmh: 72.0, braking: false, pantographs: true },
//!     primary: true,
//!     on_rails: true,
//!     driver: true,
//!     cab_occupied: true,
//!     intended: None,
//!     others: &[],
//!     wish: &mut |_, _| None,
//! };
//! let (mut axle, mut effects) = (Follower::default(), Vec::new());
//! if let Some(track) = network.find("track_1") {
//!     axle.put(&mut network, track, true, &mut run, &mut effects);
//!     axle.advance(&mut network, 0.2, &mut run, &mut effects); // metres
//!     println!("{:?}", axle.placement());
//! }
//! network.update(0.01, &mut effects); // blades, seconds
//! wires.update(0.01, &mut Vec::new());
//! // now `effects` are to be carried out, in their order
//! let saved: rsz_track::State = network.save();
//! ```

mod across;
pub mod buckle;
pub mod catenary;
mod cells;
pub mod check;
mod connect;
mod coverage;
mod effect;
mod follower;
pub mod fork;
mod ground;
mod heat;
pub mod look;
mod map;
pub mod mesh;
mod network;
mod num;
mod pantograph;
pub mod parted;
mod power;
pub mod power_lines;
pub mod rail_joints;
pub mod road;
mod section;
mod segment;
mod settings;
mod state;
pub mod sweep;
mod swept;
mod switch;
mod track;
mod uneven;
pub mod wayside;
mod wire;
mod words;

#[cfg(test)]
mod tests;

pub use connect::{Over, Turning};
pub use coverage::{STOP_MARGIN, STOP_STEP, STOP_WALK_BACK, StopSearch, WireAhead, wire_shortfall};
pub use effect::Effect;
pub use follower::{Follower, Passage, Position, Run};
pub use heat::Heat;
pub use map::{MapLine, MapMarks, MapPath};
pub use network::{Network, Spot};
pub use pantograph::{Contact, Slide, Touch, still};
pub use power::{Source, SourceId, SourceState};
pub use section::{Section, SectionId};
pub use segment::{Division, Fault, Placement, Segment, Shape};
pub use settings::{Buckling, Names, NoNames, Settings};
pub use state::{Blades, Changes, Link, RunOff, Snowfall, State, TrackState, Turn};
pub use swept::Cleared;
pub use switch::{Thrown, Train};
pub use track::{Events, SpeedEntries, Table, Track};
pub use uneven::{Amounts, Field, SIDE_PER_MM, UP_PER_MM, amounts_along};
pub use wire::{Opened, PowerState, Wire, Wires};
pub use words::Described;

/// Whether a value is the one expected, as the tests of the original compare them (`doctest::Approx`).
#[cfg(test)]
pub(crate) fn approx(value: f64, expected: f64, epsilon: f64) -> bool {
    (value - expected).abs() < epsilon * (1.0 + value.abs().max(expected.abs()))
}
