// SPDX-License-Identifier: MPL-2.0
//! The driver's cab: its controls, gauges, lamps, screens and sounds, and what each command does with them.
//!
//! A [`Cab`] joins a definition (the cabs of a `.mmd`, in a [`CabKit`]), a vehicle of a [`rsz_physics::Fleet`] and the commands of
//! [`rsz_input`]. It is `TTrain` of the original. It draws and plays nothing: whoever does takes plain data from it.
//!
//! - in: [`Cab::receive`] for every command, [`Cab::update`] once a frame before the physics;
//! - out, for the eye: [`Cab::poses`] for the submodels, [`Cab::light_level`], [`Cab::screens`] with [`Cab::screen_state`];
//! - out, for the ear: [`Cab::noise`];
//! - out, for others: [`Cab::take_orders`], the commands it gave to vehicles, which another computer repeats, and
//!   [`Cab::take_requests`], what the world has to do.
//!
//! [`guide`] is for people who sit in such a cab for the first time: what each control is, what state it is in, and what to do next.

#![warn(missing_docs)]

pub mod aid;
#[cfg(test)]
mod bench;
mod cab;
mod commands;
mod desk;
pub mod gauge;
pub mod guide;
pub mod handover;
pub mod hands;
mod kit;
mod lamp;
mod memory;
mod panel;
mod parts;
mod place;
mod requests;
mod screens;
mod sound;
mod units;
mod update;
mod work;

pub use cab::{
    BreakerControl, Cab, CabInput, CabRequest, CabSettings, Crew, Lighting, Meters, Order, RadioCall,
    Receiver, RoomLight, Standing, Tachometer,
};
pub use commands::is_handled;
pub use gauge::{Gauge, Movement, Pose, Subject};
pub use kit::CabKit;
pub use lamp::Lamp;
pub use memory::CabMemory;
pub use panel::Panel;
pub use parts::{CabParts, Whence};
pub use requests::carry_out;
pub use screens::{CabScreen, ScreenFacts};
pub use sound::{CabNoise, Cues, Loop, SoundCue, SoundSource};
pub use units::{Consist, Member, Units, train};
pub use update::Surroundings;

/// Keeps the example of the README working.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct Readme;
