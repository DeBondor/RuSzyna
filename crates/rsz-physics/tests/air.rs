// SPDX-License-Identifier: MPL-2.0
//! The air and the brakes of vehicles and trains: the cases of tests/unit of the original, with their numbers, on the vehicles
//! of its tests, and on those of a real installation where it has converted ones.

mod support;

#[path = "air/cart.rs"]
mod cart;
#[path = "air/compressor.rs"]
mod compressor;
#[path = "air/driven.rs"]
mod driven;
#[path = "air/driving.rs"]
mod driving;
#[path = "air/handles.rs"]
mod handles;
#[path = "air/hauled.rs"]
mod hauled;
#[path = "air/hoses.rs"]
mod hoses;
#[path = "air/motors.rs"]
mod motors;
#[path = "air/real.rs"]
mod real;
#[path = "air/switches.rs"]
mod switches;
#[path = "air/train.rs"]
mod train;
#[path = "air/wagon.rs"]
mod wagon;
