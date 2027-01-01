// SPDX-License-Identifier: MPL-2.0

//! Weather as part of the simulation: sky, wind, rain, snow, climate, state of the rails, sun and moon.
//!
//! [`World`] is the one state of the weather. A server and its clients make it of the same [`Setup`] and give it the same
//! [`Command`]s between the same steps, and it is the same on all of them, to the bit; whoever joins later gets a
//! [`Snapshot`]. The rest of the crate are the parts it is made of, of use on their own to a panel, an editor or a test.
//!
//! ```
//! use rsz_weather::{Command, Kind, Setup, Stations, World};
//!
//! let setup = Setup { seed: 7, ..Setup::default() };
//! let (mut world, faults) = World::new(&setup, Stations::builtin());
//! assert!(faults.is_empty());
//!
//! // the panel: a blizzard within ten minutes
//! world.apply(&Command::Preset { kind: Some(Kind::Blizzard), seconds: 600.0 })?;
//! // every step of the physics; the weather has steps of its own inside
//! for _ in 0..100 * 60 * 20 {
//!     world.advance(rsz_core::PHYSICS_DT);
//! }
//! assert!(world.snow().depth > 0.0);
//! assert_eq!(world.told().sky.name(), "snow");
//! # Ok::<(), rsz_weather::CommandError>(())
//! ```
//!
//! Units are SI with degrees Celsius for temperatures and degrees for directions, unless a name or a comment says
//! otherwise. Two kinds of directions are kept apart: a wind *described* says where it blows **from**, clockwise from the
//! north, as the reports do; a wind as a vector points where it blows **to**, x to the west and z to the north, as the
//! world is.

pub mod change;
pub mod climate;
pub mod clock;
pub mod clouds;
pub mod conditions;
pub mod georeference;
#[cfg(test)]
mod golden;
pub mod live;
pub mod metar;
mod num;
pub mod psychrometry;
pub mod rails;
pub mod section;
pub mod sky;
pub mod snow;
pub mod surface;
pub mod wind;
pub mod world;

pub use climate::{Kind, Stations};
pub use clock::{Clock, Date, Season};
pub use clouds::{CloudLayer, Genus};
pub use conditions::{Conditions, Place, Precipitation};
pub use psychrometry::Falling;
pub use sky::{Light, Moon, Observer, Sun};
pub use world::{
    Around, Choice, Command, CommandError, RailPart, Setup, SkyName, Snapshot, Told, View, World,
};
