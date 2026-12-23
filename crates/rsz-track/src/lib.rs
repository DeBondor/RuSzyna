// SPDX-License-Identifier: MPL-2.0
//! Track geometry, switches, followers, overhead wire and its power.

pub mod buckle;
mod cells;
mod connect;
mod effect;
mod follower;
pub mod fork;
mod ground;
mod heat;
pub mod mesh;
mod network;
mod num;
mod pantograph;
mod power;
mod section;
mod segment;
mod settings;
mod state;
mod switch;
mod track;
mod uneven;
mod wire;

#[cfg(test)]
mod tests;

pub use connect::{Over, Turning};
pub use effect::Effect;
pub use follower::{Follower, Passage, Position, Run};
pub use heat::Heat;
pub use network::{Network, Spot};
pub use pantograph::{Contact, Slide, Touch, still};
pub use power::{Source, SourceId, SourceState};
pub use section::{Section, SectionId};
pub use segment::{Division, Fault, Placement, Segment, Shape};
pub use settings::{Buckling, Names, NoNames, Settings};
pub use state::{Blades, Changes, Link, RunOff, Snowfall, State, TrackState, Turn};
pub use switch::{Thrown, Train};
pub use track::{Events, SpeedEntries, Table, Track};
pub use uneven::{Amounts, Field, SIDE_PER_MM, UP_PER_MM, amounts_along};
pub use wire::{Opened, PowerState, Wire, Wires};

/// Whether a value is the one expected, as the tests of the original compare them (`doctest::Approx`).
#[cfg(test)]
pub(crate) fn approx(value: f64, expected: f64, epsilon: f64) -> bool {
    (value - expected).abs() < epsilon * (1.0 + value.abs().max(expected.abs()))
}
