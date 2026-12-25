// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulation.cpp (process_commands: consistreleaser, fillcompressor, dynamicmove, consistteleport, pullalarmchain), widgets/vehicleparams.cpp
//! What the buttons of the panel of a vehicle do.

use rsz_core::{TrackId, VehicleId};
use rsz_physics::VehicleCommand;
use rsz_scenery::Item;

use super::{Simulation, placing};
use crate::action::{Refusal, Tending};

/// The pressure a main reservoir is filled to \[bar\].
const FULL_RESERVOIR: f64 = 8.0;
/// A train slower than this may be moved by hand \[m/s\].
const AT_REST: f64 = 0.01;

impl Simulation {
    /// Does what an instructor asks for, to a train which moves here.
    pub(super) fn tend(&mut self, vehicle: VehicleId, what: Tending) -> Result<(), Refusal> {
        let vehicle = self.own(vehicle)?;
        match what {
            Tending::ToStart => {
                let track = self.first_track(vehicle).ok_or(Refusal::NothingToDo)?;
                // back on the rails first: a vehicle beside them can't be moved along
                self.rail.vehicles.repair_train(vehicle);
                let length = placing::train_of(&self.rail, vehicle)
                    .into_iter()
                    .filter_map(|(id, _)| Some(self.rail.vehicles.vehicle(id)?.stock.definition.length()))
                    .sum();
                placing::move_train(&mut self.rail, vehicle, track, length)
            }
            Tending::Shift(distance) => {
                if !distance.is_finite() {
                    return Err(Refusal::Impossible);
                }
                let body = self.rail.vehicles.fleet().vehicle(vehicle);
                if body.is_none_or(|body| body.state.body.velocity.abs() >= AT_REST) {
                    return Err(Refusal::Moving);
                }
                let rail = &mut self.rail;
                if rail.vehicles.shift_train(&mut rail.network, vehicle, distance) {
                    self.settle_events();
                    Ok(())
                } else {
                    Err(Refusal::Impossible)
                }
            }
            Tending::FillReservoir => self.command(
                vehicle,
                VehicleCommand::FillMainReservoir {
                    pressure: FULL_RESERVOIR,
                },
            ),
            Tending::Refuel => {
                let litres = self.tank_of(vehicle).ok_or(Refusal::NothingToDo)?;
                self.command(vehicle, VehicleCommand::GensetFuel { litres })
            }
            Tending::BreakPipe => self.command(vehicle, VehicleCommand::AlarmChainSwitch { on: true }),
            Tending::Releasers(on) => {
                for (id, _) in placing::train_of(&self.rail, vehicle) {
                    match self.command(id, VehicleCommand::BrakeReleaser { on }) {
                        // some have none, or have it so already
                        Ok(()) | Err(Refusal::NothingToDo) => {}
                        Err(why) => return Err(why),
                    }
                }
                Ok(())
            }
        }
    }

    /// How much fuel the tank of the generator set of a vehicle holds \[l\]. None: it has no such tank.
    pub(crate) fn tank_of(&self, vehicle: VehicleId) -> Option<f64> {
        let body = self.rail.vehicles.fleet().vehicle(vehicle)?;
        let genset = body.definition().fiz.power.genset.as_ref()?;
        (genset.fuel_capacity > 0.0).then_some(genset.fuel_capacity)
    }

    /// The track the scenery puts the train of a vehicle on (`initial_track_name`). None for one which came later, or whose track isn't
    /// there. The original has the track under the vehicle itself, which is another one only in a train longer than its first track.
    pub fn first_track(&self, vehicle: VehicleId) -> Option<TrackId> {
        let vehicle = self.rail.vehicles.vehicle(vehicle)?;
        let is_it = |known: &rsz_scenery::Vehicle| {
            let name = known.node.name.as_ref();
            name.is_some_and(|name| name.eq_ignore_ascii_case(vehicle.name()))
        };
        let track = self.content.trains.iter().find_map(|item| match item {
            Item::Trainset(trainset) => trainset.vehicles.iter().any(is_it).then_some(&trainset.track),
            Item::Vehicle(known) if is_it(known) => known.own_track.as_ref().map(|own| &own.track),
            _ => None,
        })?;
        self.rail.network.find(track)
    }
}
