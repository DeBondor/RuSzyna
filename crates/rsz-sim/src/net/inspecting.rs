// SPDX-License-Identifier: MPL-2.0
//! The panel of a vehicle another machine moves: whoever looks at it asks the host twice a second, and the host asks the machine which
//! moves the vehicle, or looks for itself.

use std::collections::{BTreeMap, BTreeSet};

use rsz_core::{PlayerId, VehicleId};
use rsz_net::HOST;
use rsz_net::client::ClientSession;
use rsz_net::host::HostSession;
use rsz_vehicle::world::network::{Limits, check};

use super::client::ClientBridge;
use super::host::HostBridge;
use super::parcel::{ASKING, ToHost, ToPlayer, write};
use crate::inspect::Inspection;
use crate::sim::Simulation;

/// The panels get new values so often \[s\], however often somebody asks.
const EVERY: f64 = 0.5;
/// Who hasn't asked for so long doesn't look any more \[s\].
const LOOKS_FOR: f64 = 2.0;

/// Who looks at which vehicle.
#[derive(Debug, Default)]
pub(super) struct Inspecting {
    /// The vehicle, and since when nothing was heard of the player \[s\].
    by: BTreeMap<PlayerId, (VehicleId, f64)>,
    last: f64,
}

impl Inspecting {
    pub fn look(&mut self, player: PlayerId, vehicle: VehicleId, now: f64) {
        self.by.insert(player, (vehicle, now));
    }

    /// Who looks at a vehicle.
    fn at(&self, vehicle: VehicleId) -> impl Iterator<Item = PlayerId> + '_ {
        let looks = self.by.iter().filter(move |(_, (at, _))| *at == vehicle);
        looks.map(|(player, _)| *player)
    }
}

impl HostBridge {
    /// Looks after the panels which are open: here, and those of the others.
    pub(super) fn show_panels(&mut self, simulation: &mut Simulation, session: &mut HostSession) {
        let now = session.time();
        if now - self.inspecting.last < EVERY {
            return;
        }
        self.inspecting.last = now;
        self.inspecting
            .by
            .retain(|_, (_, since)| now - *since < LOOKS_FOR);
        let mut wanted: BTreeSet<VehicleId> =
            self.inspecting.by.values().map(|(vehicle, _)| *vehicle).collect();
        wanted.extend(simulation.looks.at);
        for vehicle in wanted {
            let simulator = session.simulator(vehicle);
            if simulator != HOST {
                session.tell_player(simulator, ASKING, write(&ToPlayer::Inspect(vehicle)));
                continue;
            }
            // while its state is on the way here there is nothing to be told
            let is_here = simulation.vehicles().vehicle(vehicle);
            if is_here.is_none_or(|known| known.is_replica()) || self.inspecting.at(vehicle).next().is_none()
            {
                continue;
            }
            if let Some(inspection) = simulation.inspect(vehicle) {
                self.show_inspection(session, vehicle, inspection);
            }
        }
    }

    fn show_inspection(&self, session: &mut HostSession, vehicle: VehicleId, inspection: Inspection) {
        let message = write(&ToPlayer::Inspected(vehicle, Box::new(inspection)));
        for player in self.inspecting.at(vehicle) {
            session.tell_player(player, ASKING, message.clone());
        }
    }

    /// The machine which moves a vehicle tells how it is.
    pub(super) fn pass_inspection(
        &mut self,
        simulation: &mut Simulation,
        session: &mut HostSession,
        by: PlayerId,
        vehicle: VehicleId,
        inspection: Inspection,
    ) {
        if session.simulator(vehicle) != by || check(&inspection, &Limits::STATE).is_err() {
            return;
        }
        self.show_inspection(session, vehicle, inspection.clone());
        simulation.hear_inspection(vehicle, inspection);
    }
}

impl ClientBridge {
    /// The player looks at the panel of a vehicle which moves elsewhere: the host is asked how it is.
    pub(super) fn ask_for_panel(&mut self, simulation: &Simulation, session: &mut ClientSession) {
        let now = session.time();
        let Some(vehicle) = simulation.looks.at.filter(|_| now - self.looked >= EVERY) else {
            return;
        };
        self.looked = now;
        if !session.is_own(vehicle) {
            session.tell(ASKING, write(&ToHost::Inspect(vehicle)));
        }
    }
}

/// Tells the host how a vehicle of the own train is.
pub(super) fn tell_of_own(simulation: &mut Simulation, session: &mut ClientSession, vehicle: VehicleId) {
    if session.is_own(vehicle)
        && let Some(inspection) = simulation.inspect(vehicle)
    {
        let message = ToHost::Inspected(vehicle, Box::new(inspection));
        session.tell(ASKING, write(&message));
    }
}
