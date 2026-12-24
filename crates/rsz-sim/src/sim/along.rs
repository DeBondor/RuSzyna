// SPDX-License-Identifier: MPL-2.0
//! What only the bridge to a session does with a simulation.

use rsz_ai::{Driver, Orders};
use rsz_core::{MemCellId, PlayerId, VehicleId};
use rsz_input::{Command, Phase};
use rsz_vehicle::world::placing::Seat;

use super::{STEPS, Simulation, desks};
use crate::action::{Action, Leaving, Refusal};
use crate::people::walker_of;

impl Simulation {
    /// From now on another machine leads: it has the events, and all vehicles move there.
    pub(crate) fn play_along(&mut self, me: PlayerId) {
        self.rail.leads = false;
        self.rail.told = None;
        self.scripts = None;
        self.wildlife.follow_another();
        for id in self.rail.vehicles.ids() {
            self.rail.vehicles.set_replica(id, true);
        }
        let ids: Vec<PlayerId> = self.folk.players().map(|player| player.id).collect();
        for id in ids {
            self.folk.set_remote(id, id != me);
        }
    }

    /// The frames up to this one are left out: the trains and the weather are told anew anyway.
    pub(crate) fn leap_to(&mut self, frame: u64) {
        self.frame = self.frame.max(frame);
        self.sky.advance_to(self.frame * u64::from(STEPS));
    }

    /// The driver of a vehicle as another machine had him.
    pub(crate) fn put_driver(&mut self, vehicle: VehicleId, driver: Driver) {
        if self.rail.vehicles.vehicle(vehicle).is_none() {
            return;
        }
        if self.rail.drivers.get(vehicle).is_none() {
            let seat = if driver.flags.primary {
                Seat::HeadCab
            } else {
                Seat::Rider
            };
            let person = driver.person;
            self.rail.with_drivers(&mut self.events, |drivers, around| {
                drivers.seat(around, vehicle, seat, person)
            });
        }
        if let Some(own) = self.rail.drivers.get_mut(vehicle) {
            *own = driver;
        }
    }

    /// The person who drove a train is gone: the program has it, or it is braked.
    pub(crate) fn release_train(&mut self, vehicle: VehicleId, leaving: Leaving) {
        self.desks.drop_desk(vehicle);
        let rail = &mut self.rail;
        match leaving {
            Leaving::ToComputer => {
                rail.with_drivers(&mut self.events, |drivers, around| {
                    drivers.take_control(around, vehicle, true, true)
                });
            }
            Leaving::Braked => {
                rail.with_drivers(&mut self.events, |drivers, around| {
                    drivers.remove_driver(around, vehicle);
                });
            }
        }
        self.settle_events();
    }

    /// The driver of another machine took the command of a memory cell.
    pub(crate) fn take_cell(&mut self, cell: MemCellId) {
        self.events.take_command(&mut self.rail, cell);
        self.settle_events();
    }

    /// Who is at a desk, the driver first.
    pub(crate) fn set_crew(&mut self, vehicle: VehicleId, crew: Vec<PlayerId>) {
        self.desks.set_crew(vehicle, crew, &mut self.rail);
    }

    /// Somebody of the crew works the desk, wherever their machine is.
    pub(crate) fn work_desk(&mut self, by: PlayerId, action: &Action) -> Result<(), Refusal> {
        self.carry_out(by, action)
    }

    /// Does what somebody else was allowed by the machine which leads.
    pub(crate) fn act_as_asked(&mut self, action: &Action) -> Result<(), Refusal> {
        self.carry_out(PlayerId(0), action)
    }

    /// What a key for a cab means for a player who has no desk: something done to the vehicle they stand beside.
    pub(crate) fn meant_on_foot(&self, player: PlayerId, command: Command, phase: Phase) -> Option<Action> {
        if phase != Phase::Press || self.desks.of_player(player).is_some() {
            return None;
        }
        let (vehicle, end) = self.beside(walker_of(player))?;
        super::acts::on_foot(command, vehicle, end)
    }

    /// Whether a vehicle has a cab of a number.
    pub(crate) fn has_cab(&self, vehicle: VehicleId, cab: u8) -> bool {
        let known = self.rail.vehicles.vehicle(vehicle);
        let kind = known.and_then(|vehicle| self.content.depot.of_stock(&vehicle.stock));
        kind.is_some_and(|kind| desks::has_cab(&kind, cab))
    }

    /// A player sits beside a driver whose machine moves the train: the desk here shows what is done there.
    pub(crate) fn look_on(&mut self, player: PlayerId, vehicle: VehicleId, cab: u8) {
        let Some(own) = self.rail.vehicles.vehicle(vehicle) else {
            return;
        };
        if let Some(kind) = self.content.depot.of_stock(&own.stock)
            && desks::has_cab(&kind, cab)
        {
            self.desks.look_on(player, vehicle, cab, &kind, &mut self.rail);
        }
    }

    /// The driver looks his train over after it was joined with another one.
    pub(crate) fn recount_train(&mut self, vehicle: VehicleId) {
        let leader = self.rail.leader_near(vehicle);
        if let Some(leader) = leader {
            self.rail.with_drivers(&mut self.events, |drivers, around| {
                drivers.look_over(around, leader, Orders::CONNECT);
            });
        }
    }
}
