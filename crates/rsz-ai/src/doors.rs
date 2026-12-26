// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/doors.cpp
//! The doors, the passengers and the departure.

use rsz_physics::VehicleCommand as C;
use rsz_physics::controllers::positions;
use rsz_physics::types::{Scope, Side};
use rsz_vehicle::destination::Announcement;
use rsz_vehicle::load::Platforms;
use rsz_vehicle_def::fiz::{Couplings, DoorControl, EngineKind};

use rsz_core::End;

use crate::driver::Driver;
use crate::hints::Hint;
use crate::hints::done::motors_on;
use crate::orders::Orders;
use crate::scene::Scene;
use crate::service::{Conductor, opens_doors};
use crate::state::{MOVEMENT, StopReason};
use crate::told::Told;

/// The speed to go on at, past a signal of the automatic block or after a long wait \[km/h\].
const SLOW: f64 = 20.0;

impl Driver {
    /// Opens the doors at these platforms (`openDoors`).
    fn open_doors(&mut self, scene: &mut Scene<'_, '_>, platforms: Platforms) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let along = scene.way(self.vehicle) > 0;
        let permit_needed = own.definition.fiz.doors.permit_needed;
        let opens = opens_doors(own.definition, &self.service.flags);
        let steps = own.state.doors.step_enabled;
        if let Some(wanted) = self.service.flags.doorstep.filter(|wanted| *wanted != steps) {
            self.cue(
                scene,
                if wanted {
                    Hint::DoorStepsOn
                } else {
                    Hint::DoorStepsOff
                },
                0.0,
            );
        }
        let sides = [
            (Side::Right, Hint::RightDoorsPermit, Hint::RightDoorsOpen),
            (Side::Left, Hint::LeftDoorsPermit, Hint::LeftDoorsOpen),
        ];
        let sides = sides.map(|side| platforms.at(side.0, along).then_some(side));
        if permit_needed {
            for (_, permit, _) in sides.into_iter().flatten() {
                self.cue(scene, permit, 0.0);
            }
        }
        if opens {
            for (_, _, open) in sides.into_iter().flatten() {
                self.cue(scene, open, 0.0);
            }
        }
    }

    /// Closes them, after the signal of departure where there is one (`closeDoors`). He waits then a while before he goes.
    pub(crate) fn close_doors(&mut self, scene: &mut Scene<'_, '_>) {
        let (open, permitted) = (self.train.is_any_door_open(), self.train.is_any_door_permitted());
        if !open && !permitted {
            self.flags.door_opened = false;
            self.flags.departure_warned = false;
            return;
        }
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let config = &own.definition.fiz.doors;
        let control = config.close_control;
        if config.has_warning && !self.flags.departure_warned {
            if own.state.cab.departure_signal {
                self.cue(scene, Hint::DepartureSignalOff, 0.0);
                self.timers.action = self.dice.range(-0.2, 0.0);
                self.flags.departure_warned = true;
            } else {
                self.cue(scene, Hint::DepartureSignalOn, 0.0);
                self.timers.action = self.dice.range(-0.8, -0.3);
            }
            return;
        }
        if open && control.is_remote() {
            self.cue(scene, Hint::RightDoorsClose, 0.0);
            self.cue(scene, Hint::LeftDoorsClose, 0.0);
        }
        if permitted {
            self.cue(scene, Hint::RightDoorsForbid, 0.0);
            self.cue(scene, Hint::LeftDoorsForbid, 0.0);
        }
        self.close_doors_by_hand(scene);
        self.timers.action = self.dice.range(-3.5, -1.0);
        self.flags.door_opened = false;
        self.flags.departure_warned = false;
    }

    /// The doors the passengers work, which don't listen to the cab, in every vehicle whose passengers are done
    /// (`closeManualDoors`).
    fn close_doors_by_hand(&self, scene: &mut Scene<'_, '_>) {
        for id in scene.from_head(self.train.ends[End::Front]) {
            let done = scene.around.vehicles.exchange_time(id) == 0.0;
            let closes = scene.body(id).is_some_and(|body| {
                let doors = &body.definition.fiz.doors;
                let by_hand = matches!(doors.close_control, DoorControl::Passenger | DoorControl::Mixed);
                doors.auto_velocity == -1.0 && by_hand && (done || body.speed() > MOVEMENT)
            });
            if closes {
                for side in Side::BOTH {
                    let command = C::OperateDoors {
                        side,
                        open: false,
                        scope: Scope::Local,
                    };
                    scene.command(id, command);
                }
            }
        }
    }

    /// Closes the doors of a train which moves (`control_doors`). A person closes them as he takes power.
    pub(crate) fn control_doors(&mut self, scene: &mut Scene<'_, '_>) {
        if !self.train.is_any_door_open() {
            return;
        }
        let Some((own, motors)) = scene.body(self.vehicle).zip(scene.body(self.controlling)) else {
            return;
        };
        // a stop is told already at a crawl, so not at every jerk
        let moves = own.speed() > MOVEMENT;
        let takes_power = if motors.definition.engine() == EngineKind::DieselEngine {
            motors_on(&motors) > 0
        } else {
            positions::power_position(motors.definition, motors.state) > 0
        };
        if moves || (self.person && takes_power) {
            self.close_doors(scene);
        }
    }

    /// The conductor holds a door open for himself until the departure (`GuardOpenDoor`): in the first vehicle which has doors.
    pub(crate) fn guard_opens_door(&mut self, scene: &mut Scene<'_, '_>) {
        if !self.flags.guard_open_door {
            return;
        }
        if self.conductor.is_some() {
            // a person holds the door they want
            self.flags.guard_open_door = false;
            return;
        }
        let first = scene
            .from_head(self.train.ends[End::Front])
            .into_iter()
            .find(|id| {
                scene
                    .body(*id)
                    .is_some_and(|body| body.definition.fiz.doors.range != 0.0)
            });
        let Some(id) = first else {
            self.flags.guard_open_door = false;
            return;
        };
        let along = scene.way(id) > 0;
        for side in [Side::Left, Side::Right] {
            if self.service.platforms.at(side, along) {
                let command = C::OperateDoors {
                    side,
                    open: true,
                    scope: Scope::Local,
                };
                scene.command(id, command);
            }
        }
    }

    /// The train stands at its stop, and the person who serves it as its conductor hasn't given the signal to go.
    pub fn waits_for_conductor(&self) -> bool {
        let row = self.service.run.index;
        let waits = |conductor: Conductor| conductor.signal != Some(row);
        self.service.at_stop && self.conductor.is_some_and(waits)
    }

    /// Sets off by himself after a long wait, or past a signal of the automatic block (`check_departure`).
    pub(crate) fn check_departure(&mut self, scene: &mut Scene<'_, '_>) {
        let orders = self.assignment.list.current();
        let drives = Orders::SHUNTING.with(Orders::OBEY_TRAIN).with(Orders::BANK);
        if !orders.any(drives.with(Orders::CONNECT)) || self.speeds.signal != 0.0 {
            return;
        }
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let (speed, track) = (own.speed(), own.state.body.track.max_speed);
        if self.timers.waiting > 0.0 && track != 0.0 {
            if orders.any(drives) && self.flags.stop_here {
                // not from here without a signal
                self.timers.waiting = -self.timers.patience;
            } else if self.is_train(scene) {
                self.prepare_direction(scene);
                self.set_velocity(scene, SLOW, SLOW, StopReason::None);
                self.timers.waiting = 0.0;
                self.timers.warning = 1.5;
            } else if self.stop_reason == StopReason::Blocked
                && self.obstacle.distance > self.character.distance
            {
                // a car goes on only once what it stood for has gone
                self.prepare_direction(scene);
                self.set_velocity(scene, -1.0, -1.0, StopReason::None);
                self.timers.waiting = 0.0;
            }
        } else if self.speeds.next > 0.0
            && speed < 1.0
            && (self.assignment.couplings != Couplings(0) || !self.flags.stop_here)
        {
            let next = self.speeds.next;
            self.set_velocity(scene, next, next, StopReason::Signal);
        }
    }

    /// How long the exchange of the passengers still takes, and the doors for it (`check_load_exchange`).
    pub(crate) fn check_load_exchange(&mut self, scene: &mut Scene<'_, '_>) {
        self.service.exchange_time = 0.0;
        self.train.door_needed = false;
        if self.timers.stop > 0.0 {
            return;
        }
        for id in scene.from_head(self.train.ends[End::Front]) {
            let time = scene.around.vehicles.exchange_time(id);
            let Some((body, vehicle)) = scene.body(id).zip(scene.vehicle(id)) else {
                continue;
            };
            let speed = vehicle.state.exchange.speed(body.state, vehicle.state.along);
            self.train.door_needed |= time > 0.0 && speed == 0.0;
            self.service.exchange_time = self.service.exchange_time.max(time);
        }
        let way = scene.way(self.vehicle);
        let service = &mut self.service;
        if way != service.exchange_way {
            // he went to the other end of the train
            let platforms = &mut service.platforms;
            std::mem::swap(&mut platforms.left, &mut platforms.right);
            service.exchange_way = way;
        }
        // doors a person shut too early stay shut until they say that the train may go
        let opens_again = self.train.door_needed && !self.waits_for_conductor();
        if !self.service.run.is_technical() && (!self.flags.door_opened || opens_again) {
            self.flags.door_opened = true;
            self.hints.remove(Hint::LeftDoorsOpen);
            self.hints.remove(Hint::RightDoorsOpen);
            let platforms = self.service.platforms;
            self.open_doors(scene, platforms);
        }
    }

    /// Says something to the passengers (`announce`).
    pub(crate) fn announce(&mut self, scene: &mut Scene<'_, '_>, what: Announcement) {
        self.service.announced = Some(what);
        if self.train.cargo {
            // nobody would hear it
            return;
        }
        let run = &self.service.run;
        let name = |what| run.station_said(what).unwrap_or_default().to_owned();
        let (station, destination) = (name(what), name(Announcement::Destination));
        scene.tell(
            self.vehicle,
            Told::Announcement {
                what,
                station,
                destination,
            },
        );
    }
}
