// SPDX-License-Identifier: MPL-2.0
//! The commands of memory cells which drivers on other machines take.

use rsz_core::glam::DVec3;
use rsz_core::{MemCellId, PlayerId, VehicleId};
use rsz_events::Passage;
use rsz_net::host::HostSession;

use crate::sim::Simulation;

/// Somebody who takes a command stands before the sign which gives it: with a long train, and wherever they like to stop \[m\].
const BEFORE: f64 = 500.0;

/// Whether the driver of a player can have taken the command of a cell. It is gone for everybody then, so only the one who drives a train
/// takes one, and only of a cell which a sign at the tracks near this train reads.
pub(super) fn can_take(
    simulation: &Simulation,
    session: &HostSession,
    by: PlayerId,
    cell: MemCellId,
) -> bool {
    let seat = session.seats().iter().find(|seat| seat.player == by);
    let Some(vehicle) = seat.map(|seat| seat.vehicle) else {
        return false;
    };
    if session.simulator(vehicle) != by {
        return false;
    }
    let train = session.fleet().members(vehicle);
    let ends = [train.first(), train.last()].into_iter().flatten();
    let place = |id: &VehicleId| -> Option<DVec3> {
        let vehicle = simulation.vehicles().vehicle(*id)?;
        Some(vehicle.state.frame.position)
    };
    let events = &simulation.events;
    let reads = |track| {
        let passages = [Passage::ByStart, Passage::ByEnd].into_iter();
        passages
            .flat_map(|passage| events.program().track_events(track, passage, true))
            .any(|event| events.sign(*event).is_some_and(|sign| sign.cell == Some(cell)))
    };
    ends.filter_map(place)
        .any(|place| simulation.network().near(place, BEFORE).into_iter().any(reads))
}
