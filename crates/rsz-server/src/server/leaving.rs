// SPDX-License-Identifier: MPL-2.0
//! What becomes of a train whose driver has left it or is lost.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use rsz_core::{PlayerId, VehicleId};
use rsz_net::HOST;
use rsz_net::host::HostSession;
use rsz_sim::net::HostBridge;
use rsz_sim::{Action, Leaving, Simulation};

use crate::config::DriverLeavePolicy;

/// Who drove what after the last frame, and trains which are to go.
#[derive(Debug, Default)]
pub(super) struct Abandoned {
    driving: BTreeMap<PlayerId, VehicleId>,
    /// Trains to be taken away, since when nobody is in them.
    empty: BTreeMap<VehicleId, Instant>,
}

impl Abandoned {
    /// Looks after the trains. Right after [`HostBridge::step`] and with the same lock of the session: only then does the simulation have the
    /// trains which came back to it. `patience` is how long an empty train stays before it's taken away.
    pub fn look_after(
        &mut self,
        bridge: &mut HostBridge,
        simulation: &mut Simulation,
        session: &mut HostSession,
        policy: DriverLeavePolicy,
        patience: Duration,
    ) {
        let driving = session
            .seats()
            .iter()
            .filter(|seat| !seat.absent && session.simulator(seat.vehicle) == seat.player)
            .map(|seat| (seat.player, seat.vehicle))
            .collect();
        let before = std::mem::replace(&mut self.driving, driving);
        for (player, vehicle) in before {
            let left = !self.driving.contains_key(&player);
            if left && session.simulator(vehicle) == HOST && simulation.vehicles().vehicle(vehicle).is_some()
            {
                self.leave(simulation, player, vehicle, policy);
            }
        }
        if !self.empty.is_empty() {
            self.take_away(bridge, simulation, session, patience);
        }
    }

    fn leave(
        &mut self,
        simulation: &mut Simulation,
        player: PlayerId,
        vehicle: VehicleId,
        policy: DriverLeavePolicy,
    ) {
        let by_computer = simulation.driver(vehicle).is_some_and(|driver| !driver.person);
        let (player, id) = (player.0, vehicle.0);
        match policy {
            DriverLeavePolicy::PlayerChoice => {}
            // a train nobody drives is braked already
            DriverLeavePolicy::Brake if !by_computer => {
                tracing::info!(player, vehicle = id, "a train without its driver is braked");
            }
            DriverLeavePolicy::Brake => {
                give_over(simulation, vehicle, Leaving::Braked);
                tracing::info!(
                    player,
                    vehicle = id,
                    "a train is braked, not left to the computer"
                );
            }
            DriverLeavePolicy::Ai => {
                if !by_computer {
                    give_over(simulation, vehicle, Leaving::ToComputer);
                }
                tracing::info!(player, vehicle = id, "the computer drives on");
            }
            DriverLeavePolicy::Remove => {
                self.empty.insert(vehicle, Instant::now());
            }
        }
    }

    fn take_away(
        &mut self,
        bridge: &mut HostBridge,
        simulation: &mut Simulation,
        session: &mut HostSession,
        patience: Duration,
    ) {
        let mut ripe = Vec::new();
        self.empty.retain(|vehicle, since| {
            // gone, or somebody drives it again
            if simulation.vehicles().vehicle(*vehicle).is_none() || session.simulator(*vehicle) != HOST {
                return false;
            }
            let members = session.fleet().members(*vehicle);
            let is_used = members
                .iter()
                .any(|one| simulation.folk().aboard(*one).next().is_some())
                || session.seats().iter().any(|seat| members.contains(&seat.vehicle));
            if is_used {
                *since = Instant::now();
            }
            let is_ripe = since.elapsed() >= patience;
            if is_ripe {
                ripe.push(*vehicle);
            }
            !is_ripe
        });
        for vehicle in ripe {
            match bridge.act(simulation, session, &Action::Remove(vehicle)) {
                Ok(()) => tracing::info!(vehicle = vehicle.0, "an empty train was taken away"),
                Err(why) => {
                    tracing::warn!(vehicle = vehicle.0, why = why.text()[0], "an empty train stays");
                }
            }
        }
    }
}

/// Leaves a train which moves here to the computer, or braked: as somebody does who sits down in it and gets up again.
fn give_over(simulation: &mut Simulation, vehicle: VehicleId, to: Leaving) {
    let taken = [1_u8, 2, 0].into_iter().any(|cab| {
        simulation
            .act_from_afar(HOST, &Action::TakeCab { vehicle, cab })
            .is_ok()
    });
    if !taken || simulation.act_from_afar(HOST, &Action::LeaveCab(to)).is_err() {
        tracing::warn!(
            vehicle = vehicle.0,
            "a train couldn't be given over and stays as it is"
        );
    }
}
