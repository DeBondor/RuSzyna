// SPDX-License-Identifier: MPL-2.0
//! A simulation in a session of `rsz-net`.
//!
//! One machine leads: a [`HostBridge`] joins its simulation to a [`rsz_net::HostSession`]. The others play along: a [`ClientBridge`]
//! joins theirs to a [`rsz_net::ClientSession`]. Both are only machines of states, so two simulations can play together in one program
//! over [`rsz_net::virtual_net`].
//!
//! - Whoever drives a train moves it, and tells the others where it is. The one who leads moves everything else, runs the events, the
//!   weather, the drivers of the program and the animals.
//! - A train changes hands with the state of its vehicles and drivers ([`parcel::Parcel`]), taken on by the time it was on its way, so
//!   that nobody sees it jump.
//! - Everybody's own machine moves their person; the one who leads checks it. What a person does to a train another machine moves is
//!   asked for as an [`Action`], checked by the one who leads, and done where the train is.

mod beat;
mod client;
mod commands;
mod contact;
mod heard;
mod host;
mod inspecting;
mod line;
pub mod parcel;
mod telling;
mod world;

pub use beat::beat;
pub use client::{ClientBridge, Stage};
pub use heard::DeskNews;
pub use host::{Elsewhere, HostBridge, rights_of, settle, share};
pub use parcel::{Terms, channels, fit_seat};

use rsz_core::{PlayerId, VehicleId};
use rsz_input::{Command, Phase};
use rsz_net::crew::Seat;
use rsz_net::fleet::Fleet;
use rsz_net::message::{ControlPlace, Hold, Operation};

use crate::action::Action;
use crate::sim::Simulation;

/// The most frames done in a call: after a hitch the simulation catches up little by little.
const MOST_FRAMES: u32 = 25;

/// A command for a cab as the session sends it. A lever tells its value, a key whether it is held.
pub(crate) fn operation_of(vehicle: VehicleId, command: Command, phase: Phase, value: [f64; 2]) -> Operation {
    Operation {
        vehicle,
        place: ControlPlace::Cab,
        control: command.id(),
        value: value[0] as f32,
        hold: match phase {
            Phase::Press => Hold::Begin,
            Phase::Repeat => Hold::Once,
            Phase::Release => Hold::End,
        },
    }
}

/// Somebody at the desk of another machine works it.
pub(crate) fn operate(simulation: &mut Simulation, by: PlayerId, operation: &Operation) {
    if operation.place != ControlPlace::Cab {
        return;
    }
    let Some(command) = Command::from_id(operation.control) else {
        return;
    };
    let phase = match operation.hold {
        Hold::Begin => Phase::Press,
        Hold::Once => Phase::Repeat,
        Hold::End => Phase::Release,
    };
    let action = Action::Cab {
        command,
        phase,
        value: [operation.value.into(), 0.0],
    };
    if let Err(why) = simulation.work_desk(by, &action) {
        tracing::debug!(player = by.0, "a control isn't worked: {why:?}");
    }
}

/// Who sits in the cab beside the driver is of the crew of the desk here.
pub(crate) fn follow_seats(
    simulation: &mut Simulation,
    seats: &[Seat],
    fleet: &Fleet,
    is_own: impl Fn(VehicleId) -> bool,
) {
    let desks: Vec<(VehicleId, Vec<PlayerId>)> = simulation
        .desks()
        .iter()
        .filter(|(vehicle, _)| is_own(*vehicle))
        .map(|(vehicle, desk)| (vehicle, desk.crew.clone()))
        .collect();
    for (vehicle, crew) in desks {
        let mut aboard: Vec<&Seat> = seats
            .iter()
            .filter(|seat| !seat.absent && fleet.are_together(seat.vehicle, vehicle))
            .collect();
        aboard.sort_by_key(|seat| seat.stamp);
        let aboard: Vec<PlayerId> = aboard.iter().map(|seat| seat.player).collect();
        if !aboard.is_empty() && aboard != crew {
            simulation.set_crew(vehicle, aboard);
        }
    }
}
