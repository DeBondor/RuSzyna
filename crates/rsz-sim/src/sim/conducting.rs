// SPDX-License-Identifier: MPL-2.0
//! A person as the conductor of a train. They open and shut the doors of the whole train from any place in it, and the train leaves its
//! stops on their signal: the program waits for it, a person who drives is reminded of it. The original has only the conductor of the
//! scenery, a recording.
//!
//! The machine which leads keeps who serves which train and tells everybody. The doors are worked where the train moves.

use rsz_ai::service::{Conductor, Service};
use rsz_ai::{Driver, Telling, Told};
use rsz_core::glam::DVec3;
use rsz_core::{End, PlayerId, VehicleId};
use rsz_physics::VehicleCommand;
use rsz_physics::commands::WireCommand;
use rsz_physics::types::{Scope, Side};
use rsz_vehicle_def::fiz::{Couplings, DoorControl, Doors};
use serde::{Deserialize, Serialize};

use super::{FRAME, Simulation};
use crate::action::{Conducting, Refusal};
use crate::happening::Happening;
use crate::people::walker_of;

/// Faster than this a train counts as moving \[m/s\].
const STANDING: f64 = 0.1;
/// Whoever is farther from their train than this serves it no more \[m\].
const LEFT_BEHIND: f64 = 200.0;
/// Whether they are is looked at once in so many frames.
const LOOKED_EVERY: u64 = 50;
/// How long the signal in the doors sounds before they shut, where there is one \[s\].
const WARNING: f64 = 2.5;
/// How high above the ground somebody whistles \[m\].
const MOUTH: f64 = 1.6;
/// Couplings no coupler has: a command of the control cable goes no farther than the vehicle.
const NOWHERE: Couplings = Couplings(!0);

/// Doors which are about to shut.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Closing {
    pub(crate) vehicle: VehicleId,
    /// How long still \[s\].
    pub(crate) left: f64,
}

/// Doors people get in and out by.
fn has_doors(doors: &Doors) -> bool {
    doors.range != 0.0
}

/// The passengers open these by themselves, once they may.
fn is_by_hand(control: DoorControl) -> bool {
    matches!(control, DoorControl::Passenger | DoorControl::Mixed)
}

/// Whether a train stands at the station its timetable is at. Where it begins the driver hasn't looked for the stop point yet.
fn is_at_station(service: &Service) -> bool {
    service.at_stop || service.run.index <= 1
}

impl Simulation {
    /// The person who serves the train of a vehicle as its conductor.
    pub fn conductor_of(&self, vehicle: VehicleId) -> Option<Conductor> {
        let conductors = self.rail.drivers.conductors().iter();
        let mut own = conductors.filter(|own| self.rail.vehicles.same_train(own.vehicle, vehicle));
        own.next().copied()
    }

    /// Who leads the train of a vehicle, a person or the program.
    pub fn leader_of(&self, vehicle: VehicleId) -> Option<&Driver> {
        let drivers = &self.rail.drivers;
        let leader = self.rail.vehicles.driver_in_charge(vehicle);
        leader
            .and_then(|leader| drivers.get(leader))
            .or_else(|| drivers.get(vehicle))
    }

    /// Whether a player is in the train of a vehicle, or beside it.
    pub(super) fn is_with_train(&self, player: PlayerId, vehicle: VehicleId) -> bool {
        let who = walker_of(player);
        let aboard = match self.folk.walker(who).map(|walker| walker.frame) {
            Some(rsz_core::Frame::Vehicle(own)) => Some(own),
            Some(rsz_core::Frame::World) => self.beside(who).map(|(own, _)| own),
            None => None,
        };
        aboard.is_some_and(|own| self.rail.vehicles.same_train(own, vehicle))
    }

    /// Whether a player has the desk of the train of a vehicle. Of a guest only their own machine knows.
    pub(super) fn drives_train(&self, player: PlayerId, vehicle: VehicleId) -> bool {
        let desk = self.desks.of_player(player);
        desk.is_some_and(|own| self.rail.vehicles.same_train(own, vehicle))
    }

    /// Those who have a seat at a desk of the train they serve serve it no more.
    #[cfg(feature = "net")]
    pub(crate) fn relieve_drivers(&mut self, seats: &[(PlayerId, VehicleId)]) {
        let all = self.rail.drivers.conductors();
        if all.is_empty() {
            return;
        }
        let vehicles = &self.rail.vehicles;
        let drives = |own: &Conductor| {
            let mut seats = seats.iter();
            seats.any(|(player, seat)| *player == own.player && vehicles.same_train(*seat, own.vehicle))
        };
        let left: Vec<Conductor> = all.iter().filter(|own| !drives(own)).copied().collect();
        if left.len() != all.len() {
            self.rail.drivers.set_conductors(left);
        }
    }

    /// How long a train may not be given the signal to go yet \[s\]: it stands at a stop of its timetable, and its time hasn't come. Also where it
    /// begins, which the program leaves by the signals alone.
    pub fn seconds_to_signal(&self, vehicle: VehicleId) -> Option<f64> {
        let driver = self.leader_of(vehicle)?;
        let service = &driver.service;
        if !is_at_station(service) || driver.train.cargo || service.run.is_technical() {
            return None;
        }
        let clock = self.rail.outlook.clock;
        let departure = service.run.current().and_then(|stop| stop.departure);
        let minutes = rsz_ai::service::minutes_between(f64::from(clock.hour), clock.minutes(), departure);
        (minutes > 0.0).then_some(60.0 * minutes)
    }

    pub(super) fn conduct(
        &mut self,
        player: PlayerId,
        vehicle: VehicleId,
        what: Conducting,
    ) -> Result<(), Refusal> {
        if self.rail.vehicles.vehicle(vehicle).is_none() {
            return Err(Refusal::NoSuchThing);
        }
        match what {
            Conducting::Serve(true) => {
                match self.conductor_of(vehicle) {
                    Some(own) if own.player == player => return Err(Refusal::NothingToDo),
                    Some(_) => return Err(Refusal::HasConductor),
                    None => {}
                }
                self.change_conductors(|all| {
                    all.retain(|own| own.player != player);
                    all.push(Conductor {
                        player,
                        vehicle,
                        signal: None,
                    });
                });
                Ok(())
            }
            Conducting::Serve(false) => {
                self.is_conductor(player, vehicle)?;
                self.change_conductors(|all| all.retain(|own| own.player != player));
                Ok(())
            }
            Conducting::Signal => self.signal_departure(player, vehicle),
            Conducting::OpenDoors(side) => {
                self.train_stands(vehicle)?;
                self.open_train(vehicle, side)
            }
            Conducting::CloseDoors => self.close_train(vehicle),
        }
    }

    fn change_conductors(&mut self, change: impl FnOnce(&mut Vec<Conductor>)) {
        let mut all = self.rail.drivers.conductors().to_vec();
        change(&mut all);
        self.rail.drivers.set_conductors(all);
    }

    fn is_conductor(&self, player: PlayerId, vehicle: VehicleId) -> Result<(), Refusal> {
        match self.conductor_of(vehicle) {
            Some(own) if own.player == player => Ok(()),
            _ => Err(Refusal::NotConductor),
        }
    }

    fn train_stands(&self, vehicle: VehicleId) -> Result<(), Refusal> {
        let body = self.rail.vehicles.fleet().vehicle(vehicle);
        if body.is_some_and(|body| body.state.body.velocity.abs() > STANDING) {
            Err(Refusal::Moving)
        } else {
            Ok(())
        }
    }

    /// The signal to go. The recording of the scenery is played, if there is one for the train, and else a whistle.
    fn signal_departure(&mut self, player: PlayerId, vehicle: VehicleId) -> Result<(), Refusal> {
        self.is_conductor(player, vehicle)?;
        self.train_stands(vehicle)?;
        if self.seconds_to_signal(vehicle).is_some() {
            return Err(Refusal::TooEarly);
        }
        let leader = self.leader_of(vehicle);
        let (by, row, guard) = leader.map_or((vehicle, None, None), |driver| {
            let service = &driver.service;
            // the timetable of a person goes on by itself once the time has come
            let row = if is_at_station(service) {
                service.run.index
            } else {
                service.run.index.saturating_sub(1)
            };
            (driver.vehicle, Some(row), service.guard.clone())
        });
        let feet = self.folk.feet(walker_of(player)).ok_or(Refusal::NoPlayer)?;
        let motion = self.rail.vehicles.motion(by).ok_or(Refusal::NoSuchThing)?;
        let place = motion.pose.to_local(feet + DVec3::Y * MOUTH);
        self.change_conductors(|all| {
            for own in all.iter_mut().filter(|own| own.player == player) {
                own.signal = row;
            }
        });
        let (timetable, channel) =
            guard.map_or((String::new(), None), |guard| (guard.timetable, guard.channel));
        self.rail.out.push(Happening::Driver(Telling {
            by,
            what: Told::DepartureCall {
                timetable,
                channel,
                place: Some(place),
                person: Some(player),
            },
        }));
        Ok(())
    }

    /// The vehicles of a train, each with whether it stands as the first one does. All of them have to move here.
    fn own_train(&self, vehicle: VehicleId) -> Result<Vec<(VehicleId, bool)>, Refusal> {
        self.own(vehicle)?;
        Ok(self.rail.vehicles.train(vehicle, End::Front, Couplings::COUPLER))
    }

    fn doors_of(&self, vehicle: VehicleId) -> Option<Doors> {
        let body = self.rail.vehicles.fleet().vehicle(vehicle)?;
        let doors = &body.definition().fiz.doors;
        has_doors(doors).then(|| doors.clone())
    }

    /// Lets the passengers open the doors of a side, where they need that, and opens those which the crew opens. The side is that of the
    /// vehicle; the others of the train may be turned round.
    fn open_train(&mut self, vehicle: VehicleId, side: Side) -> Result<(), Refusal> {
        let mut done = false;
        for (id, same_way) in self.own_train(vehicle)? {
            let Some(doors) = self.doors_of(id) else {
                continue;
            };
            let side = if same_way { side } else { side.other() };
            self.closing.retain(|closing| closing.vehicle != id);
            self.warn(id, &doors, false);
            if doors.permit_needed {
                done |= self.order(
                    id,
                    VehicleCommand::PermitDoors {
                        side,
                        on: true,
                        scope: Scope::Local,
                    },
                );
            }
            if doors.open_control.is_remote() {
                done |= self.order(id, by_cable(WireCommand::DoorOpen, &[side]));
            }
        }
        // where the passengers open the doors by themselves the crew has nothing to do with it
        if done { Ok(()) } else { Err(Refusal::NothingToDo) }
    }

    /// Shuts all doors of the train, after the signal in those which have one.
    fn close_train(&mut self, vehicle: VehicleId) -> Result<(), Refusal> {
        let train = self.own_train(vehicle)?;
        let mut done = false;
        for (id, _) in train {
            let Some(doors) = self.doors_of(id) else {
                continue;
            };
            done = true;
            if self.closing.iter().any(|closing| closing.vehicle == id) {
                continue;
            }
            if doors.has_warning {
                self.warn(id, &doors, true);
                self.closing.push(Closing {
                    vehicle: id,
                    left: WARNING,
                });
            } else {
                self.shut(id, &doors);
            }
        }
        if done { Ok(()) } else { Err(Refusal::NothingToDo) }
    }

    fn warn(&mut self, vehicle: VehicleId, doors: &Doors, on: bool) {
        if doors.has_warning {
            self.order(
                vehicle,
                VehicleCommand::SignalDeparture {
                    on,
                    scope: Scope::Local,
                },
            );
        }
    }

    fn shut(&mut self, vehicle: VehicleId, doors: &Doors) {
        if doors.close_control.is_remote() {
            self.order(vehicle, by_cable(WireCommand::DoorClose, &Side::BOTH));
        }
        for side in Side::BOTH {
            if is_by_hand(doors.close_control) {
                self.order(
                    vehicle,
                    VehicleCommand::OperateDoors {
                        side,
                        open: false,
                        scope: Scope::Local,
                    },
                );
            }
            self.order(
                vehicle,
                VehicleCommand::PermitDoors {
                    side,
                    on: false,
                    scope: Scope::Local,
                },
            );
        }
    }

    /// Gives a vehicle a command. Whether it did something.
    fn order(&mut self, vehicle: VehicleId, command: VehicleCommand) -> bool {
        self.command(vehicle, command).is_ok()
    }

    /// The doors which are about to shut, and who serves no more: they are gone, they drive the train by now, or it left without them.
    pub(super) fn follow_conductors(&mut self) {
        for closing in &mut self.closing {
            closing.left -= FRAME;
        }
        let due: Vec<Closing> = self
            .closing
            .extract_if(.., |closing| closing.left <= 0.0)
            .collect();
        for closing in due {
            if let Some(doors) = self
                .doors_of(closing.vehicle)
                .filter(|_| self.own(closing.vehicle).is_ok())
            {
                self.warn(closing.vehicle, &doors, false);
                self.shut(closing.vehicle, &doors);
            }
        }
        if !self.rail.leads
            || !self.frame.is_multiple_of(LOOKED_EVERY)
            || self.rail.drivers.conductors().is_empty()
        {
            return;
        }
        let stays = |own: &Conductor| {
            let Some(feet) = self.folk.feet(walker_of(own.player)) else {
                return false;
            };
            let is_near = |id: VehicleId| {
                let motion = self.rail.vehicles.motion(id);
                motion.is_some_and(|motion| motion.pose.position.distance(feet) < LEFT_BEHIND)
            };
            let train = self
                .rail
                .vehicles
                .train(own.vehicle, End::Front, Couplings::COUPLER);
            !self.drives_train(own.player, own.vehicle) && train.into_iter().any(|(id, _)| is_near(id))
        };
        let all = self.rail.drivers.conductors();
        let left: Vec<Conductor> = all.iter().filter(|own| stays(own)).copied().collect();
        if left.len() != all.len() {
            self.rail.drivers.set_conductors(left);
        }
    }
}

/// A command as the control cable gives it, for one vehicle: the doors which open from the cab don't answer to anything else.
fn by_cable(command: WireCommand, sides: &[Side]) -> VehicleCommand {
    let bits = sides.iter().map(|side| match side {
        Side::Left => 1,
        Side::Right => 2,
    });
    VehicleCommand::RunCommand {
        command,
        value1: f64::from(bits.sum::<i32>()),
        // seen from the front cab
        value2: 1.0,
        couplings: NOWHERE,
        argument: String::new(),
    }
}
