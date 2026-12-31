// SPDX-License-Identifier: MPL-2.0
//! Vehicles in the world: axles on the track, neighbours, trains, animation and load.
//!
//! [`world::VehicleWorld`] has all of them. A frame, with a turn for every driver in the middle:
//!
//! ```
//! use rsz_physics::{CommandResult, FrameTime, VehicleCommand};
//! use rsz_track::{Network, Wires};
//! use rsz_vehicle::world::{Report, Surroundings, VehicleWorld};
//!
//! fn frame(world: &mut VehicleWorld, network: &mut Network, wires: &mut Wires, steps: u32) -> Report {
//!     let frame = FrameTime::of_steps(steps);
//!     let mut opened = Vec::new(); // the breakers of the substations which opened
//!     wires.update(frame.total(), &mut opened);
//!     let mut around = Surroundings::of(network, wires);
//!     world.begin(&mut around, frame);
//!     for id in world.ids() {
//!         if world.prepare(id, around.network, frame).is_some() {
//!             // whoever drives it gives his commands here
//!             let _done: CommandResult = world.command(id, VehicleCommand::AcknowledgeLoadExchange);
//!         }
//!     }
//!     world.finish(&mut around, frame) // what came of it, for the events, the sounds and the network
//! }
//!
//! let mut network = Network::new(&[], &rsz_track::NoNames, Default::default(), &Default::default());
//! let mut wires = Wires::new(&[], &Default::default());
//! let mut world = VehicleWorld::new(&network, Default::default(), Default::default(), 1);
//! assert_eq!(frame(&mut world, &mut network, &mut wires, 2), Report::default());
//! assert_eq!(world.time(), 0.02);
//! ```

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
pub mod own_wipers;
pub mod parameters;
pub mod road;
pub mod sections;
pub mod shake;
pub mod smoke;
pub mod snow_wake;
pub mod steam;
pub mod universal_drag;
pub mod world;
