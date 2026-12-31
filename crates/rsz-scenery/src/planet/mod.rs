// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/worldgeometry.h, world/worldimport.h
//! A scenery on a globe instead of a plane.
//!
//! The simulation always goes by the plane of the scenery, as its files are written: `x` to the west, `y` up, `z` to the north. A
//! [`SceneryPlacement`] says where each point of that plane is on a [`Body`], and which way the axes of the scenery point there. The distance
//! and the direction from the zero of the scenery are kept, and so are the heights over the ground and the slopes against the local
//! vertical; lengths across shrink by 2 cm in a kilometre at 65 km from the zero. So a train runs on the globe as it does on the plane,
//! to the bit, and only who draws or looks at the sky has to know of the globe.
//!
//! - [`Body`]: the Earth, a made-up planet or the plane, its vertical at a point, and what goes along that vertical.
//! - [`SceneryPlacement`]: where a scenery lies, by its [`Georeference`](crate::Georeference) or in the middle of Poland.
//! - [`Plan`]: the plane of the scenery as seen from a place in the world of the globe.
//! - [`TileId`]: the squares a body is divided into, of the plane as well.
//! - [`Projection`]: the grid of a map, PUWG 1992 for one.
//!
//! The world of a globe has its zero in the middle of the body and its `z` through the pole, metres; places in it are millions of
//! metres long, so keep them in `f64`, or in [`Position`].
//!
//! ```
//! use rsz_core::glam::DVec3;
//! use rsz_scenery::planet::{Body, SceneryPlacement};
//!
//! let placement = SceneryPlacement::new(Body::FICTIONAL, None);
//! let place = placement.place(DVec3::new(-10_000.0, 0.0, 0.0)); // 10 km to the east
//! let there = placement.body.to_geodetic(place);
//! assert!((there.longitude.to_degrees() - 19.1456).abs() < 1e-4);
//! ```

mod body;
mod mercator;
mod placement;
mod plan;
mod tiles;

pub use body::{Body, BodyKind, Geodetic, Position, micrometres, micrometres_checked};
pub use mercator::{GridPlace, Projection};
pub use placement::{BlockFrame, MOST_BEND, Placement, SceneryPlacement, georeference_of};
pub use plan::{Plan, View};
pub use tiles::{
    CUBE_FACES, FaceCell, LOGIC_LEVEL, MOST_LEVEL, PLANE_FACE, PLANE_SIDE, SURROUNDINGS_LEVEL, TileFrame,
    TileId,
};
