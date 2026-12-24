// SPDX-License-Identifier: MPL-2.0
//! Animals beside the line and birds in the air: where they are and what they do. The crate draws nothing and knows no models: it
//! is told of the world as plain values, and gives [`Instance`]s with a place, a direction and a stance.
//!
//! - [`game`]: deer and wild boars on the line. The host decides with a [`Keeper`], everybody else follows with [`Herds`].
//! - [`Ambient`]: sparrows, ravens, butterflies, flies and moths, a picture of each computer's own within a [`Budget`].
//! - [`glass`]: the insects on the windscreens.
//! - [`figure`]: small shapes of our own, for a caller without models.
//!
//! ```
//! use rsz_core::glam::DVec3;
//! use rsz_wildlife::*;
//!
//! // a straight line along z on flat ground
//! let points: Vec<DVec3> = (0..400).map(|i| DVec3::Z * f64::from(i) * 10.0).collect();
//! let way = Points { points: &points, step: 10.0, plain: f64::INFINITY };
//! let land = |_: DVec3, _: f64| Some(Ground { height: -0.3, water: false });
//! let sky = Sky::default();
//!
//! // the host
//! let mut keeper = Keeper::new(7, Settings::default());
//! let train = Train::new(1, DVec3::ZERO, DVec3::Z, 30.0, &way);
//! keeper.put(0.0, &train, false, 1000.0, &land).unwrap();
//! keeper.update(0.1, 0.1, &Around { trains: &[train], walkers: &[], land: &land, sky: &sky });
//!
//! // another player gets the changes over the network and sees the same
//! let mut herds = Herds::new();
//! for change in keeper.take_changes() {
//!     assert!(herds.apply(&change));
//! }
//! let (mut here, mut there) = (Vec::new(), Vec::new());
//! keeper.herds().show(0.1, &mut here);
//! herds.show(0.1, &mut there);
//! assert_eq!(here, there);
//! assert_eq!(here[0].kind, Kind::Deer);
//!
//! // without a model of a deer
//! let mut mesh = figure::Mesh::default();
//! figure::shape(here[0].kind, here[0].stance, &mut mesh);
//! let _to_the_world = here[0].matrix(DVec3::ZERO);
//! ```

#![allow(
    clippy::neg_cmp_op_on_partial_ord,
    reason = "a comparison negated on purpose refuses what is not a number, too"
)]

mod ambient;
pub mod figure;
pub mod flock;
pub mod game;
pub mod glass;
mod input;
pub mod insects;
mod motion;
mod stance;
#[cfg(feature = "track")]
mod track;

pub use ambient::{Ambient, Budget, Level, Nearby};
pub use game::{Around, Change, Herds, Keeper, KeeperState, Refusal, Settings, Snapshot};
pub use input::{
    Bed, Falling, Ground, Land, NoWay, Place, Points, Season, Sky, Switches, Train, Way, Wire,
    is_platform_model, is_water_material, platform_is_near,
};
pub use stance::{Baked, Clip, Instance, Kind, LOOKS, Species, Stance};
#[cfg(feature = "track")]
pub use track::TrackWay;
