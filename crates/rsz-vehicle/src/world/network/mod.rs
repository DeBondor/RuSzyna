// SPDX-License-Identifier: MPL-2.0
//! The vehicles as the network sees them.
//!
//! One machine moves a train by its forces, and tells the others with [`VehicleWorld::train_place`] where it is, and with
//! [`VehicleWorld::levels`] and [`VehicleWorld::switched`] what goes on in its vehicles. There the vehicles are replicas
//! ([`VehicleWorld::set_replica`]): they go along the tracks as [`VehicleWorld::show_train`] says, without forces, and their wheels,
//! pantographs and doors are moved by what is known of them. [`VehicleWorld::hand_over`] gives a train to another machine, which
//! goes on from exactly the same state.
//!
//! Here are the values only. How they are packed and when they are sent is up to `rsz-net`.
//!
//! [`VehicleWorld::train_place`]: super::VehicleWorld::train_place
//! [`VehicleWorld::levels`]: super::VehicleWorld::levels
//! [`VehicleWorld::switched`]: super::VehicleWorld::switched
//! [`VehicleWorld::set_replica`]: super::VehicleWorld::set_replica
//! [`VehicleWorld::show_train`]: super::VehicleWorld::show_train
//! [`VehicleWorld::hand_over`]: super::VehicleWorld::hand_over

mod hand_over;
mod heard;
mod limits;
mod replica;
mod values;

pub use hand_over::{HandOverError, TrainState};
pub use heard::{Calls, DoorMoves, Heard, VALVE_SOUNDS};
pub use limits::{Limits, Unsound, check, check_command};
pub use replica::{ShownPlace, TrainPlace};
pub use values::{Level, Switched, changed};

pub(super) use heard::Tally;
pub(super) use replica::Replica;
