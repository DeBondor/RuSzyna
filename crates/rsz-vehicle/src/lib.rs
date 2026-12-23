// SPDX-License-Identifier: MPL-2.0
//! Vehicles in the world: axles on the track, neighbours, trains, animation and load.

pub mod animation;
pub mod destination;
pub mod driver_figure;
pub mod flank;
pub mod joints;
#[cfg(test)]
mod layout;
pub mod lights;
pub mod load;
mod num;
pub mod odometer;
pub mod parameters;
pub mod road;
pub mod sections;
pub mod shake;
pub mod smoke;
pub mod snow_wake;
pub mod universal_drag;
pub mod world;
