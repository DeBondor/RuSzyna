// SPDX-License-Identifier: MPL-2.0
//! People on foot: walk surfaces, the walker, moving frames, doors, gangways.
pub mod body;
pub mod build;
pub mod climb;
pub mod config;
pub mod crowd;
pub mod geom;
pub mod grid;
pub mod ground;
pub mod mesh;
mod near;
pub mod people;
pub mod person;
pub mod step;
pub mod vehicle;
pub mod world;

pub use body::Body;
pub use build::{BuildReport, CabHint, DriverHint, PartRole, RawPart, VehicleHints, build_vehicle};
pub use climb::{Usable, usable};
pub use config::WalkConfig;
pub use crowd::Crowd;
pub use people::People;
pub use person::{Mode, WalkAction, WalkEvent, WalkInput, Walker};
pub use step::{Step, step};
pub use vehicle::VehicleWalk;
pub use world::{LadderRef, SeatRef, VehicleMotion, WalkWorld};
