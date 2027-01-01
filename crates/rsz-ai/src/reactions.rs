// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/orders.cpp
//! What a driver does about the commands of the scenery, and how he carries his orders out one after another.

use rsz_core::End;
use rsz_core::glam::DVec3;
use rsz_physics::VehicleCommand as C;
use rsz_physics::types::{Horns, LampSet, Scope, Side};
use rsz_scenery::timetable::Timetable;
use rsz_vehicle::lights::lamps_of;
use rsz_vehicle_def::fiz::{Couplings, DoorControl};

use crate::command::Command;
use crate::driver::Driver;
use crate::hints::Hint;
use crate::orders::{MOST_ORDERS, Orders};
use crate::scene::Scene;
use crate::service::{Guard, Run};
use crate::state::{BrakeTest, MOVEMENT, NO_MOVEMENT, Obstacle, StopReason};
use crate::told::Told;

/// `SetSignal` with the number of the signal Pc6, and with that of A1.
const SIGNAL_PC6: f64 = 30.0;
const SIGNAL_A1: f64 = 31.0;

/// The lamps of a number of `SetLights`; -1 for the usual ones.
fn lamps_asked(number: f64) -> Option<LampSet> {
    let number = number as i32;
    (number != -1).then(|| lamps_of(number))
}

impl Driver {
    /// Does what a command says, given by an event, a cell, a script, another player (`PutCommand`). `place` is where the sign
    /// with it stands. Returns false for one which isn't for a driver, but maybe for his vehicle.
    pub fn put_command(
        &mut self,
        scene: &mut Scene<'_, '_>,
        text: &str,
        values: [f64; 2],
        place: Option<DVec3>,
        reason: StopReason,
    ) -> bool {
        let Some(command) = Command::parse(text) else {
            return false;
        };
        // a scenery can give anything; what isn't a number means nothing
        let [first, second] = values.map(|value| if value.is_finite() { value } else { 0.0 });
        match command {
            Command::CabSignal => {
                scene.command(self.vehicle, C::ShpEvent);
            }
            Command::Overhead => {
                self.power.overhead.voltage = first;
                self.power.overhead.mode = second;
            }
            Command::EmergencyBrake => {
                // whoever drives; the vehicle does it in its next step
                let location = scene.position(self.vehicle);
                let brake = C::PutCommand {
                    text: "Emergency_brake".to_owned(),
                    value1: 1.0,
                    value2: 1.0,
                    location,
                };
                scene.command(self.vehicle, brake);
            }
            Command::Timetable(name) => self.take_timetable(scene, name, first, second, place),
            Command::SetVelocity => self.take_train_speed(scene, first, second, reason),
            Command::ReadAheadOnly => {}
            Command::ShuntVelocity => self.take_shunt_speed(scene, first, second, reason),
            Command::WaitForOrders => {
                if first > 0.0 && first > self.timers.stop {
                    // longer at the stop, and the same orders
                    self.timers.stop = first;
                } else {
                    self.assignment.list.set_current(Orders::WAIT);
                }
            }
            Command::PrepareEngine => {
                self.clear_orders(scene);
                if first == 0.0 {
                    self.order_next(scene, Orders::RELEASE_ENGINE);
                } else if first > 0.0 {
                    self.order_next(scene, Orders::PREPARE_ENGINE);
                }
            }
            Command::ChangeDirection => self.take_change_of_direction(scene, first, place),
            Command::SetSignal => {
                let on = second > 0.5;
                self.flags.signal_pc6 = on && first.round() == SIGNAL_PC6;
                self.flags.signal_a1 = on && first.round() == SIGNAL_A1;
                if !on {
                    self.check_vehicles(scene, Orders::WAIT);
                }
            }
            Command::ObeyTrain | Command::Bank => {
                self.start_engine_first(scene);
                self.order_next(
                    scene,
                    if command == Command::Bank {
                        Orders::BANK
                    } else {
                        Orders::OBEY_TRAIN
                    },
                );
                self.check_order(scene);
                if command == Command::Bank {
                    // in a train another driver leads the engine is got ready as a bank engine already
                    self.check_vehicles(scene, Orders::WAIT);
                }
            }
            Command::Shunt { loose } => self.take_shunting(scene, loose, first, second),
            Command::JumpToFirstOrder => {
                self.assignment.list.go_to(1);
                self.check_order(scene);
                self.orders_changed(scene, "JumpToFirstOrder");
            }
            Command::JumpToOrder => {
                if first == -1.0 {
                    self.next_order(scene, false);
                } else if first >= 0.0 && first < MOST_ORDERS as f64 {
                    // the first one only starts, for older sceneries
                    self.assignment.list.go_to((first as usize).max(1));
                    self.orders_changed(scene, "Jump_to_order");
                }
            }
            Command::WarningSignal => {
                if first > 0.0 && second > 0.0 {
                    self.timers.warning = first;
                    self.cue(scene, Hint::HornOn, second as f32);
                    let position = place.unwrap_or_else(|| scene.position(self.train.ends[End::Front]));
                    scene.tell(
                        self.vehicle,
                        Told::HornRequested {
                            time: first,
                            horns: Horns(second as i32 as u8),
                            position,
                        },
                    );
                }
            }
            Command::RadioChannel => {
                if first >= 0.0 {
                    // a person tunes his radio by himself
                    if !self.person {
                        self.service.radio_channel = first as i32;
                    }
                    self.tune_guard(first as i32);
                }
            }
            Command::SetLights => {
                self.assignment.lights[End::Front] = lamps_asked(first);
                self.assignment.lights[End::Rear] = lamps_asked(second);
                if self.assignment.list.current().any(Orders::OBEY_TRAIN) {
                    self.check_vehicles(scene, Orders::WAIT);
                }
            }
        }
        true
    }

    fn start_engine_first(&mut self, scene: &mut Scene<'_, '_>) {
        if !self.power.engine_active {
            self.order_next(scene, Orders::PREPARE_ENGINE);
        }
    }

    /// `Timetable:<name>` (`putCommandTimetable`): a new timetable, for a train a person drives too. The numbers are the speed at
    /// the start, and by how many minutes it is moved.
    fn take_timetable(
        &mut self,
        scene: &mut Scene<'_, '_>,
        name: &str,
        velocity: f64,
        minutes: f64,
        place: Option<DVec3>,
    ) {
        self.service.run = Run::none(name);
        self.service.guard = None;
        self.service.exchanged_at.clear();
        self.service.flags = Default::default();
        // the stops are those of the new timetable
        self.flags.shunt_past_stop = false;
        if name != "none" {
            let read = if name.is_empty() {
                Ok(Timetable::default())
            } else {
                scene.around.timetables.timetable(name)
            };
            let destination = match read {
                Ok(timetable) => {
                    self.service.run = Run::new(timetable.moved((minutes + 0.5).floor() as i32));
                    self.start_timetable(scene, name);
                    self.service.run.timetable.to.ascii.clone()
                }
                Err(unread) => {
                    let code = unread.fault.code();
                    scene.tell(
                        self.vehicle,
                        Told::TimetableUnreadable {
                            name: name.to_owned(),
                            code,
                        },
                    );
                    // as far as it could be read
                    self.service.run = Run::new(unread.read);
                    String::new()
                }
            };
            let train = self.service.run.name().to_owned();
            scene.tell(
                self.vehicle,
                Told::Destination {
                    vehicles: None,
                    station: destination,
                    train,
                },
            );
        }
        if let Some(place) = place {
            self.assignment.wanted_direction = self.direction_towards(scene, place, velocity);
            if !self.person {
                self.activation(scene);
            }
        }
        self.table.clear();
        self.make_orders(scene, velocity.abs());
    }

    /// The way to a place, or away from it with a negative number.
    fn direction_towards(&self, scene: &Scene<'_, '_>, place: DVec3, sign: f64) -> i8 {
        let Some(vehicle) = scene.vehicle(self.vehicle) else {
            return 1;
        };
        let (to, front) = (place - vehicle.state.frame.position, vehicle.state.frame.front);
        if (to.x * front.x + to.z * front.z) * sign > 0.0 {
            1
        } else {
            -1
        }
    }

    /// The first stop of a timetable just given, and the voice of its conductor (`startTimetable`).
    fn start_timetable(&mut self, scene: &mut Scene<'_, '_>, name: &str) {
        if !self.person
            && let Some(own) = scene.body(self.vehicle)
        {
            // the doors as they were taken to be: closed. They open anew at the stop
            let doors = &own.definition.fiz.doors;
            let by_driver = matches!(doors.close_control, DoorControl::Driver | DoorControl::Mixed);
            let permit = doors.permit_needed;
            for side in Side::BOTH {
                if by_driver {
                    scene.command(
                        self.vehicle,
                        C::OperateDoors {
                            side,
                            open: false,
                            scope: Scope::Consist,
                        },
                    );
                }
            }
            for side in Side::BOTH {
                if permit {
                    scene.command(
                        self.vehicle,
                        C::PermitDoors {
                            side,
                            on: false,
                            scope: Scope::Consist,
                        },
                    );
                }
            }
        }
        self.flags.door_opened = false;
        let run = &mut self.service.run;
        let first = run.next_stop().to_owned();
        run.arrive(scene.around.clock, &first);
        run.advance();
        run.shown_from = run.index;
        self.service.next_stop = run.next_stop().to_owned();
        self.service.flags = run.stop_flags();
        self.service.announced = None;
        self.flags.primary = true;
        self.service.guard = scene.around.timetables.departure_call(name).map(|call| Guard {
            timetable: name.to_owned(),
            channel: call.by_radio.then_some(self.service.radio_channel),
        });
    }

    /// `SetVelocity` (`putCommandSetVelocity`).
    fn take_train_speed(&mut self, scene: &mut Scene<'_, '_>, now: f64, next: f64, reason: StopReason) {
        if now != 0.0 && self.assignment.list.current() != Orders::OBEY_TRAIN {
            self.start_engine_first(scene);
            self.order_next(scene, Orders::OBEY_TRAIN);
            self.check_order(scene);
        }
        self.flags.stop_here = now == 0.0;
        self.set_velocity(scene, now, next, reason);
    }

    /// `ShuntVelocity` (`putCommandShuntVelocity`).
    fn take_shunt_speed(&mut self, scene: &mut Scene<'_, '_>, now: f64, next: f64, reason: StopReason) {
        self.start_engine_first(scene);
        self.order_next(scene, Orders::SHUNT);
        if now != 0.0 {
            self.assignment.keep_vehicles = None;
            self.check_vehicles(scene, Orders::WAIT);
        }
        self.flags.press = false;
        self.set_velocity(scene, now, next, reason);
        self.flags.stop_here = now == 0.0;
        // one on the way stops too, where REF let it go on at the speed of before (pull request 1335)
        self.flags.shunt_hold = now == 0.0;
        if now.abs() > 2.0 {
            // -1 isn't a speed
            self.assignment.shunt_speed = now.abs();
        }
    }

    /// `Change_direction` (`putCommandChangeDirection`): to the other one, or towards a place, or away from it.
    fn take_change_of_direction(&mut self, scene: &mut Scene<'_, '_>, number: f64, place: Option<DVec3>) {
        let before = self.assignment.list.current();
        // he stops to turn round anyway, and goes on as he did before
        self.flags.shunt_hold = false;
        self.start_engine_first(scene);
        if number == 0.0 {
            self.assignment.wanted_direction = -self.assignment.direction;
        } else if let Some(place) = place {
            self.assignment.wanted_direction = self.direction_towards(scene, place, number);
        }
        if self.assignment.wanted_direction != self.assignment.direction {
            self.order_next(scene, Orders::CHANGE_DIRECTION);
        }
        if before.any(Orders::MOVING) {
            // the same goes on after it
            self.order_next(scene, before);
        } else if before.is_empty() {
            self.order_next(scene, Orders::SHUNT);
        }
        if scene
            .body(self.vehicle)
            .is_some_and(|body| body.speed() >= MOVEMENT)
        {
            self.flags.start_horn = false;
        }
    }

    /// `Shunt` and `Loose_shunt` (`putCommandShunt`): how many vehicles to take, -1 all of them, and the couplings to couple with,
    /// 0 to uncouple.
    ///
    /// - `-3 -y`: couple to a whole standing train, turn round, and wait as a train;
    /// - `-2 -y`: the same, and wait for a signal for shunting; `-2 y`: without turning round;
    /// - `-1 -y`: couple to it and go back; `-1 y`: and go on;
    /// - `-1 0`: only shunt;
    /// - `0 0`: uncouple the engine; `1 0`: the engine with one vehicle;
    /// - `x y`: couple, then uncouple and take `x` vehicles.
    fn take_shunting(&mut self, scene: &mut Scene<'_, '_>, loose: bool, vehicles: f64, couplings: f64) {
        // the stop point of the next stop would make a train of who shunts, at every look while he stands there. It doesn't count
        // for who is told to shunt where he stands at it, nor for an engine told to leave its vehicles, wherever that is: without
        // them it isn't the train of the timetable. One which shunts to its first station still becomes a train there (pull
        // request 1337)
        let run = &self.service.run;
        if (self.stands_at_stop(scene) || self.leaves_vehicles(vehicles, couplings))
            && run.index < run.count()
        {
            self.flags.shunt_past_stop = true;
        }
        self.flags.shunt_hold = false;
        self.flags.stop_here = false;
        self.start_engine_first(scene);
        if couplings != 0.0 {
            self.plan_coupling(scene, loose, vehicles, couplings);
        } else if vehicles >= 0.0 {
            self.plan_uncoupling(scene);
        }
        if vehicles == -1.0 {
            self.flags.stop_here = false;
            self.timers.waiting = 0.0;
        }
        if vehicles < -1.5 {
            // until a signal lets it go
            self.flags.stop_here = true;
        }
        let next = match (vehicles < -2.5, loose) {
            (true, false) => Orders::OBEY_TRAIN,
            (true, true) => Orders::BANK,
            (false, false) => Orders::SHUNT,
            (false, true) => Orders::LOOSE_SHUNT,
        };
        self.order_next(scene, next);
        self.check_vehicles(scene, Orders::WAIT);
        self.assignment.keep_vehicles = (vehicles >= 0.0).then_some(vehicles as u32);
    }

    /// Whether he stands at the stop point of his next stop. One who doesn't drive yet hasn't looked at it, so the table tells.
    fn stands_at_stop(&self, scene: &Scene<'_, '_>) -> bool {
        let drives = Orders::SHUNTING.with(Orders::OBEY_TRAIN).with(Orders::BANK);
        let stands = scene.body(self.vehicle).is_some_and(|own| own.speed() < MOVEMENT);
        stands
            && if self.assignment.list.current().any(drives) {
                self.service.at_stop
            } else {
                self.is_stop_point_near(scene)
            }
    }

    /// Whether the numbers of `Shunt` tell him to go without the vehicles he has.
    fn leaves_vehicles(&self, vehicles: f64, couplings: f64) -> bool {
        vehicles >= 0.0 && couplings == 0.0 && self.train.ends[End::Front] != self.train.ends[End::Rear]
    }

    /// The orders to couple, and to uncouple what isn't to be taken (`putCommandShuntCouple`).
    fn plan_coupling(&mut self, scene: &mut Scene<'_, '_>, loose: bool, vehicles: f64, couplings: f64) {
        self.assignment.couplings = Couplings(couplings.abs() as u32);
        self.order_next(scene, Orders::CONNECT);
        let direction = self.assignment.direction;
        if vehicles >= 0.0 {
            // the rest hangs behind once the train has turned round
            self.assignment.wanted_direction = -direction;
            self.order_push(scene, Orders::CHANGE_DIRECTION);
            self.order_push(scene, Orders::DISCONNECT);
            if couplings > 0.0 && loose {
                // and it goes on pushing the way it did
                self.assignment.wanted_direction = direction;
                self.order_push(scene, Orders::CHANGE_DIRECTION);
            }
        } else if couplings < 0.0 {
            self.assignment.wanted_direction = -direction;
            self.order_next(scene, Orders::CHANGE_DIRECTION);
        }
        self.timers.waiting = 0.0;
    }

    /// The orders to uncouple (`putCommandShuntUncouple`).
    fn plan_uncoupling(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let ahead = if own.state.controllers.direction_absolute > 0 {
            End::Front
        } else {
            End::Rear
        };
        let joined = |end: End| own.state.couplers[end].coupled.is_some();
        match (joined(ahead.other()), joined(ahead)) {
            (false, true) => {
                // the vehicles are ahead: they come behind first
                self.assignment.wanted_direction = -self.assignment.direction;
                self.order_next(scene, Orders::CHANGE_DIRECTION);
                self.order_push(scene, Orders::DISCONNECT);
            }
            (true, _) => self.order_next(scene, Orders::DISCONNECT),
            (false, false) => {
                // sceneries use it to have an engine stand by itself
                self.set_velocity(scene, 0.0, 0.0, StopReason::Coupling);
                self.flags.stop_here = true;
            }
        }
        self.timers.waiting = 0.0;
    }

    fn orders_changed(&self, scene: &mut Scene<'_, '_>, why: &str) {
        scene.tell(self.vehicle, Told::OrdersChanged { why: why.to_owned() });
    }

    /// Forgets all orders (`OrdersClear`).
    pub(crate) fn clear_orders(&mut self, scene: &mut Scene<'_, '_>) {
        self.assignment.list.clear();
        self.orders_changed(scene, "OrdersClear");
    }

    /// An order to be done next (`OrderNext`).
    pub(crate) fn order_next(&mut self, scene: &mut Scene<'_, '_>, orders: Orders) {
        if self.assignment.list.current() == orders {
            return;
        }
        if self.assignment.list.put_next(orders) {
            self.orders_changed(scene, "OrderNext");
        } else {
            scene.tell(self.vehicle, Told::OrderDropped(orders));
        }
    }

    /// An order after all others (`OrderPush`).
    pub(crate) fn order_push(&mut self, scene: &mut Scene<'_, '_>, orders: Orders) {
        if self.assignment.list.push(orders) {
            self.orders_changed(scene, "OrderPush");
        } else {
            scene.tell(self.vehicle, Told::OrderDropped(orders));
        }
    }

    /// Goes on to the next order (`JumpToNextOrder`). A change of the direction on top of another one is taken off first, unless
    /// `skip_turning`.
    pub(crate) fn next_order(&mut self, scene: &mut Scene<'_, '_>, skip_turning: bool) {
        let current = self.assignment.list.current();
        if !current.is_empty() {
            let turns_too = current.any(Orders::CHANGE_DIRECTION) && current != Orders::CHANGE_DIRECTION;
            if turns_too && !skip_turning {
                self.assignment
                    .list
                    .set_current(current.without(Orders::CHANGE_DIRECTION));
                self.check_order(scene);
                return;
            }
            self.assignment.list.advance();
        }
        self.check_order(scene);
        self.orders_changed(scene, "JumpToNextOrder");
    }

    /// Prepares for the order which became the current one (`OrderCheck`).
    pub(crate) fn check_order(&mut self, scene: &mut Scene<'_, '_>) {
        let orders = self.assignment.list.current();
        if orders != Orders::OBEY_TRAIN {
            self.assignment.lights = Default::default();
        }
        let shunts = Orders::SHUNTING.with(Orders::CONNECT);
        if orders.any(shunts.with(Orders::OBEY_TRAIN).with(Orders::BANK)) {
            self.check_vehicles(scene, Orders::WAIT);
        }
        if orders.any(shunts) {
            // so that the doors are seen to before it goes
            self.flags.door_opened = true;
        }
        let orders = self.assignment.list.current();
        if orders.any(Orders::CHANGE_DIRECTION) {
            self.assignment.wanted_direction = -self.assignment.direction;
        } else if orders == Orders::OBEY_TRAIN {
            self.flags.stop_points = true;
        } else if orders == Orders::DISCONNECT {
            self.assignment.keep_vehicles.get_or_insert(0);
        } else if orders == Orders::CONNECT {
            self.flags.stop_points = false;
        } else if orders.is_empty() {
            self.clear_orders(scene);
        }
    }

    /// The orders by the timetable (`OrdersInit`). The speed tells what the train is to do: 0 to sleep, 0.01 to wait for a signal
    /// to shunt, less than 1 to wait for one to go, more to go at once.
    pub(crate) fn make_orders(&mut self, scene: &mut Scene<'_, '_>, velocity: f64) {
        self.clear_orders(scene);
        self.order_push(scene, Orders::PREPARE_ENGINE);
        if self.service.run.count() == 0 {
            self.order_push(scene, Orders::SHUNT);
        } else {
            // a unit which turns round at its first station shunts there; the stop point makes a train of it
            let run = &self.service.run;
            let begins_at_first = run
                .stop(1)
                .is_some_and(|stop| stop.station.ascii == run.timetable.from.ascii);
            let shunts = (velocity > 0.0 && velocity < 0.02)
                || (run.turns_round() && self.flags.push_pull && begins_at_first);
            let count = run.count();
            self.order_push(scene, if shunts { Orders::SHUNT } else { Orders::OBEY_TRAIN });
            let turning: Vec<usize> = (1..=count)
                .filter(|index| {
                    self.service
                        .run
                        .stop(*index)
                        .is_some_and(|stop| stop.ware.contains('@'))
                })
                .collect();
            for index in turning {
                if self.flags.push_pull {
                    self.order_push(scene, Orders::CHANGE_DIRECTION);
                } else {
                    // the engine leaves its train, and goes round it
                    self.order_push(scene, Orders::DISCONNECT);
                    self.order_push(scene, Orders::SHUNT);
                }
                if index < count {
                    self.order_push(scene, Orders::OBEY_TRAIN);
                }
            }
            self.order_push(scene, Orders::SHUNT);
        }
        if velocity == 0.0 {
            self.set_velocity(scene, 0.0, 0.0, StopReason::Asleep);
        } else {
            let goes = velocity >= 1.0 || velocity < 0.02;
            self.flags.stop_here = !goes;
            if goes {
                self.flags.stop_closer = true;
            }
            self.assignment.list.go_to(1);
            self.check_order(scene);
            if velocity >= 1.0 {
                self.set_velocity(scene, velocity, -1.0, StopReason::None);
            } else {
                self.set_velocity(scene, 0.0, 0.0, StopReason::Asleep);
            }
        }
        self.orders_changed(scene, "OrdersInit");
    }

    /// Keeps the engine running while there is something to do (`handle_engine`).
    pub(crate) fn handle_engine(&mut self, scene: &mut Scene<'_, '_>) {
        let powered = scene
            .body(self.vehicle)
            .is_some_and(|body| body.state.electrics.low_voltage.power_24v);
        if self.assignment.list.current().is_empty() && !self.power.engine_active && powered {
            // a person woke the vehicle up: from now on he looks ahead
            self.order_next(scene, Orders::PREPARE_ENGINE);
        }
        if self.assignment.list.current() == Orders::PREPARE_ENGINE && self.prepare_engine(scene) {
            self.next_order(scene, false);
        }
        let busy = Orders::CHANGE_DIRECTION
            .with(Orders::CONNECT)
            .with(Orders::DISCONNECT)
            .with(Orders::SHUNTING)
            .with(Orders::OBEY_TRAIN)
            .with(Orders::BANK);
        if self.assignment.list.current().any(busy) && !self.power.engine_active {
            self.prepare_engine(scene);
        }
    }

    /// Does his order (`handle_orders`).
    pub(crate) fn handle_orders(&mut self, scene: &mut Scene<'_, '_>) {
        match self.assignment.list.current() {
            Orders::RELEASE_ENGINE => {
                if self.release_engine(scene) {
                    self.next_order(scene, false);
                }
            }
            Orders::OBEY_TRAIN => self.do_train(scene),
            Orders::LOOSE_SHUNT => self.release_vehicles_ahead(scene),
            Orders::CONNECT => self.do_connect(scene),
            Orders::DISCONNECT => self.do_disconnect(scene),
            Orders::JUMP_TO_FIRST => {
                let list = &mut self.assignment.list;
                if list.position() > 1 {
                    list.go_to(1);
                } else {
                    list.advance();
                }
                self.orders_changed(scene, "Jump_to_first_order");
            }
            // told to turn round in the middle of coupling: a person may be slow enough for it
            _ if self.flags.connect => self.do_connect(scene),
            _ => {}
        }
        self.do_change_direction(scene);
    }

    /// Turns round once the train stands (`UpdateChangeDirection`).
    fn do_change_direction(&mut self, scene: &mut Scene<'_, '_>) {
        if !self.assignment.list.current().any(Orders::CHANGE_DIRECTION) {
            return;
        }
        let stands =
            |scene: &Scene<'_, '_>, id| scene.body(id).is_some_and(|body| body.speed() < NO_MOVEMENT);
        if !self.person && stands(scene, self.vehicle) {
            // he may go to the other cab, or to another vehicle
            self.activation(scene);
        }
        if stands(scene, self.vehicle) && self.assignment.direction == self.assignment.wanted_direction {
            // there needn't be a signal in sight the other way, to take the place of the old one
            self.speeds.signal = -1.0;
            self.speeds.signal_next = -1.0;
            // what was found lay the other way (pull request 1336)
            self.obstacle = Obstacle::default();
            self.prepare_engine(scene);
            self.next_order(scene, false);
            let shunts = self
                .assignment
                .list
                .current()
                .any(Orders::SHUNTING.with(Orders::CONNECT));
            if shunts && !self.flags.stop_here {
                self.flags.start_horn = false;
                let speed = self.assignment.shunt_speed;
                self.set_velocity(scene, speed, speed, StopReason::None);
            }
        }
    }

    /// A train on the line (`UpdateObeyTrain`): the conductor gives his signal once the way is free and the stop is over.
    fn do_train(&mut self, scene: &mut Scene<'_, '_>) {
        self.update_next_stop(scene);
        if !(self.flags.guard_signal && self.speeds.desired > 0.0) {
            return;
        }
        self.flags.guard_signal = false;
        self.flags.guard_open_door = false;
        let Some(guard) = self.service.guard.clone() else {
            return;
        };
        let width = scene
            .body(self.vehicle)
            .map_or(0.0, |body| body.definition.fiz.body.width);
        // beside the train, some way back
        let place = DVec3::new(-0.75 * width, 1.7, (-0.2 * self.train.length).min(-20.0));
        let place = guard.channel.is_none().then_some(place);
        scene.tell(
            self.vehicle,
            Told::DepartureCall {
                timetable: guard.timetable,
                channel: guard.channel,
                place,
                person: None,
            },
        );
        // he listens to it first
        self.timers.action = -5.0;
    }

    /// The brake test begins anew with another train or another work.
    pub(crate) fn forget_brake_test(&mut self) {
        self.braking.test = BrakeTest::default();
    }
}
