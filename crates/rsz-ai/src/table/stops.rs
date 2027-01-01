// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/speedtable.cpp (TableUpdateStopPoint and its parts), vehicle/ai/driver.cpp (record_station), world/station.cpp
//! The stop points along the way (W4), by the timetable: where to stop, what to do there, and when to go on.

use rsz_core::End;
use rsz_scenery::timetable::stop_point_is_for;
use rsz_vehicle::destination::Announcement;
use rsz_vehicle::load::{Platforms, Stop};

use super::update::{Advice, Reckoning, Then};
use super::{PointFlags, SpeedPoint};
use crate::command::Reading;
use crate::driver::Driver;
use crate::hints::Hint;
use crate::math::within;
use crate::orders::Orders;
use crate::scene::Scene;
use crate::service::{Run, has_conductor};
use crate::state::MOVEMENT;
use crate::told::{StationVisit, Told, Visit};

/// A stop point counts for a standing train from no farther than this \[m\] (`passengerstopmaxdistance`).
pub(super) const FARTHEST_STOP: f64 = 400.0;
/// Within so many minutes of the departure the conductor opens his door.
const LAST_MOMENT: f64 = 0.1;

/// What kind of a stop a station is for the passengers (`update_load`).
fn passengers_at(run: &Run, platforms: Platforms) -> Stop {
    let stop = run.current();
    let name = stop.map_or("", |stop| &stop.station.ascii);
    let ware = stop.map_or("", |stop| &stop.ware);
    let (first, last) = run.passenger_stops();
    let is_last = last == Some(run.index);
    Stop {
        // one which is both counts as the last: everybody gets off and nobody gets on
        first: first == Some(run.index) && !is_last,
        last: is_last,
        // the original reads the texts, and so these letters within any word too
        maintenance: ware.contains("pt"),
        small: name.ends_with("po") || ware.contains("po"),
        platforms,
    }
}

impl Driver {
    /// A stop point (`TableUpdateStopPoint`). [`Then::Leave`]: as if it weren't there.
    pub(super) fn read_stop_point(
        &mut self,
        scene: &mut Scene<'_, '_>,
        state: &mut Reckoning,
        point: &mut SpeedPoint,
    ) -> Then {
        let orders = self.assignment.list.current();
        if !orders.any(Orders::SHUNTING.with(Orders::OBEY_TRAIN).with(Orders::BANK)) {
            return Then::Leave;
        }
        self.flags.stop_point_found = true;
        let Some(reading) = point.event().and_then(|event| scene.around.signs.read(event)) else {
            return Then::Leave;
        };
        if !stop_point_is_for(&reading.text, &self.service.next_stop) {
            self.read_other_stop(point, &reading);
            return Then::Leave;
        }
        if self.flags.shunt_past_stop {
            // it neither holds who shunts nor makes a train of him, and stays in the table for the train he may be again at it,
            // unless left behind (pull request 1337)
            if point.distance < -self.train.length {
                point.drop_flags();
            }
            point.velocity = -1.0;
            return Then::Leave;
        }
        if !self.flags.stop_points {
            // while the engine goes round its train the stops don't count
            point.drop_flags();
            point.velocity = -1.0;
            return Then::Leave;
        }
        self.tune_radio(scene);
        self.service.stop_in_sight = true;
        if self.service.run.is_stop() {
            self.read_stop(scene, state, point, &reading)
        } else {
            self.read_passed_station(scene, point, &reading)
        }
    }

    /// Whether the table has the stop point of the next stop, no farther than one counts from or under the train
    /// (`TableStandsAtStopPoint`).
    pub(crate) fn is_stop_point_near(&self, scene: &Scene<'_, '_>) -> bool {
        let counts = PointFlags::ENABLED.with(PointFlags::PASSENGER_STOP);
        self.table.points.iter().any(|point| {
            point.flags.has(counts)
                && point.distance <= FARTHEST_STOP
                && point.distance >= -self.train.length
                && (point.event().and_then(|event| scene.around.signs.read(event)))
                    .is_some_and(|reading| stop_point_is_for(&reading.text, &self.service.next_stop))
        })
    }

    /// A stop point of another station than the next one (`tableUpdateOtherStopPoint`).
    fn read_other_stop(&mut self, point: &mut SpeedPoint, reading: &Reading) {
        if !self.service.stop_in_sight
            && point.distance > 0.0
            && point.distance < 1.15 * self.braking.distance + 300.0
        {
            // the train came another way: its timetable is moved to where it is
            if self.service.run.rewind(&reading.text) {
                self.service.next_stop = self.service.run.next_stop().to_owned();
                self.service.run.shown_from = self.service.run.index;
            }
        } else if point.distance < -self.train.length {
            point.drop_flags();
        }
    }

    /// The radio channel the timetable has for the station (`tableUpdateStationRadioChannel`). Not in shunting, which has channels
    /// of its own.
    fn tune_radio(&mut self, scene: &mut Scene<'_, '_>) {
        if !self
            .assignment
            .list
            .current()
            .any(Orders::OBEY_TRAIN.with(Orders::BANK))
        {
            return;
        }
        let Some(channel) = self.service.run.radio_channel() else {
            return;
        };
        self.tune_guard(channel);
        if self.service.radio_channel != channel {
            self.cue(scene, Hint::RadioChannel, channel as f32);
        }
    }

    /// The conductor goes to another channel, if he has a radio.
    pub(crate) fn tune_guard(&mut self, channel: i32) {
        if let Some(own) = self
            .service
            .guard
            .as_mut()
            .and_then(|guard| guard.channel.as_mut())
        {
            *own = channel;
        }
    }

    /// A station the train doesn't stop at (`tableUpdateStationPassed`).
    fn read_passed_station(
        &mut self,
        scene: &mut Scene<'_, '_>,
        point: &mut SpeedPoint,
        reading: &Reading,
    ) -> Then {
        point.velocity = -1.0;
        if point.distance >= FARTHEST_STOP * 0.5 {
            return Then::Go;
        }
        let counter = scene
            .body(self.vehicle)
            .map_or(0.0, |body| body.state.body.distance);
        self.service.stop_expires = Some(counter + 0.250 + 0.001 * self.train.length);
        let station = self.service.next_stop.clone();
        self.service.run.arrive(scene.around.clock, &station);
        self.record_station(scene, point, reading, StationVisit::Passed);
        self.update_delay();
        self.go_to_next_station();
        point.drop_flags();
        Then::Leave
    }

    fn go_to_next_station(&mut self) {
        self.service.run.advance();
        self.service.next_stop = self.service.run.next_stop().to_owned();
    }

    /// Whether the train is late (`UpdateDelayFlag`).
    pub(crate) fn update_delay(&mut self) {
        self.flags.late = self.service.run.latency() < 0.0;
    }

    /// Where within the platform the head stops, by the numbers of the stop point (`tableShiftStopPoint`): the first one under 0
    /// is how far before the point, over 0 where the middle of the train is to be; the second one is the length of the platform, or
    /// under 0 the longest train the board is for.
    fn shift_stop(&self, point: &mut SpeedPoint, reading: &Reading, nearest: f64) {
        let [first, second] = reading.values;
        let length = self.train.length;
        if second < 0.0 && length >= -second {
            point.drop_flags();
            return;
        }
        let wanted = if first < 0.0 {
            -first
        } else {
            first - nearest - length * 0.5
        };
        // the tail stays inside the platform, by as much as the head may stop short
        let moved = within(wanted, 0.0, second.abs() - nearest - length).max(0.0);
        point.come_nearer(moved);
        point.moved = Some(moved);
    }

    /// A stop of the train (`tableUpdateStationStop`).
    fn read_stop(
        &mut self,
        scene: &mut Scene<'_, '_>,
        state: &mut Reckoning,
        point: &mut SpeedPoint,
        reading: &Reading,
    ) -> Then {
        // those of a stop, whether the train makes for it by now or not
        let (nearest, farthest) = if self.is_train(scene) {
            self.train_margins(scene, true)
        } else {
            (self.margins.nearest, self.margins.farthest)
        };
        if point.moved.is_none() {
            self.shift_stop(point, reading, nearest);
        }
        let moved = point.moved.unwrap_or(0.0);
        if self.person && point.distance < -self.left_behind() - moved {
            self.record_station(scene, point, reading, StationVisit::Missed);
            self.let_go_of_stop(point);
            return Then::Leave;
        }
        // the whole train is to be at the platform; with one longer than it, or of no length given, the head near enough
        let room = reading.values[1].abs().max(2.0 * farthest + self.train.length);
        self.service.at_stop = point.distance <= FARTHEST_STOP
            && if self.flags.stop_closer {
                point.distance + self.train.length + (moved - nearest * 0.5) <= room
            } else {
                point.distance < state.signal_distance
            };
        if self.table.sign.is_none() {
            self.table.sign = point.event();
        }
        let speed = scene.body(self.vehicle).map_or(0.0, |body| body.speed());
        if speed > MOVEMENT {
            point.velocity = 0.0;
            if self.service.announced != Some(Announcement::Approaching)
                && point.distance < 750.0
                && point.distance > 250.0
            {
                self.announce(scene, Announcement::Approaching);
            }
            Then::Go
        } else if self.service.at_stop {
            self.stand_at_stop(scene, state, point, reading)
        } else {
            // for a moment it isn't there, so that the train draws up
            point.velocity = -1.0;
            Then::Go
        }
    }

    /// The stop point doesn't count any more, and neither does the speed it held the train with.
    fn let_go_of_stop(&mut self, point: &mut SpeedPoint) {
        point.drop_flags();
        point.velocity = -1.0;
        if point.distance <= 0.0 && self.table.sign == point.event() {
            self.speeds.signal_last = -1.0;
        }
    }

    /// The train stands at its stop (`tableUpdateStandingAtStop`).
    fn stand_at_stop(
        &mut self,
        scene: &mut Scene<'_, '_>,
        state: &mut Reckoning,
        point: &mut SpeedPoint,
        reading: &Reading,
    ) -> Then {
        if self.person {
            // handed to the computer now, the train doesn't draw up
            self.flags.stop_closer = false;
        }
        let station = self.service.next_stop.clone();
        if self.service.run.arrive(scene.around.clock, &station)
            && self.arrive_at_stop(scene, point, reading) == Then::Leave
        {
            return Then::Leave;
        }
        if self.assignment.list.current().any(Orders::SHUNTING) {
            self.order_next(scene, Orders::OBEY_TRAIN);
            self.check_vehicles(scene, Orders::WAIT);
        }
        if self.service.run.index >= self.service.run.count() {
            self.finish_route(scene, point);
            return Then::Leave;
        }
        let clock = scene.around.clock;
        let (hour, minute) = (f64::from(clock.hour), clock.minutes());
        let is_for_nobody = self.train.cargo || self.service.run.is_technical();
        if is_for_nobody || self.service.run.is_time_to_go(hour, minute) {
            if !is_for_nobody && self.waits_for_conductor() {
                self.cue(scene, Hint::WaitConductor, self.service.run.index as f32);
                if !self.person {
                    return Then::Go;
                }
                // a person is only reminded: the timetable goes on, whether they wait or not
            }
            self.depart(scene, state, point, reading);
            return Then::Leave;
        }
        // it waits for its time (`tableUpdateDepartureWait`)
        self.cue(scene, Hint::WaitDepartureTime, 0.0);
        if has_conductor(&self.service.flags) && self.service.run.is_time_to_go(hour, minute + LAST_MOMENT) {
            self.flags.guard_open_door = true;
            self.guard_opens_door(scene);
        }
        Then::Go
    }

    /// Once, as the train comes to a stand at the station (`tableUpdateStationArrival`).
    fn arrive_at_stop(
        &mut self,
        scene: &mut Scene<'_, '_>,
        point: &mut SpeedPoint,
        reading: &Reading,
    ) -> Then {
        self.record_station(scene, point, reading, StationVisit::Stopped);
        self.service.flags = self.service.run.stop_flags();
        if self.service.run.index < self.service.run.count() {
            // nobody blows the horn on leaving a station
            self.flags.start_horn = false;
            self.flags.start_horn_now = false;
        }
        self.update_delay();
        if self.service.exchanged_at != self.service.next_stop {
            self.service.exchanged_at = self.service.next_stop.clone();
            self.service.exchange_way = scene.way(self.vehicle);
            let number = reading.values[1].abs().floor() as i64 % 10;
            self.service.platforms = Platforms::from_number(number as i32);
            let stop = passengers_at(&self.service.run, self.service.platforms);
            let time = scene
                .around
                .vehicles
                .arrive_at_stop(self.train.ends[End::Front], stop);
            self.wait(f64::from(time));
            self.announce(scene, Announcement::Current);
            self.service.announce_next = true;
        }
        if !self.service.run.turns_round() {
            return Then::Go;
        }
        // here the train turns round, by its timetable
        if self.flags.push_pull {
            self.flags.stop_here = true;
            if self.assignment.list.following() != Orders::CHANGE_DIRECTION {
                self.order_push(scene, Orders::CHANGE_DIRECTION);
                // never the last station, which nobody turns round at by the timetable
                self.order_push(scene, Orders::OBEY_TRAIN);
            }
        } else {
            // the engine may go on past the stop before its time
            self.flags.stop_points = false;
            self.flags.stop_here = false;
        }
        self.next_order(scene, false);
        // it doesn't draw up to the stop point facing the other way
        self.flags.stop_closer = false;
        point.drop_flags();
        point.velocity = -1.0;
        Then::Leave
    }

    /// The train may leave the station (`tableUpdateStationDeparture`).
    fn depart(
        &mut self,
        scene: &mut Scene<'_, '_>,
        state: &mut Reckoning,
        point: &mut SpeedPoint,
        reading: &Reading,
    ) {
        self.service.at_stop = false;
        self.record_station(scene, point, reading, StationVisit::Ready);
        let counter = scene
            .body(self.vehicle)
            .map_or(0.0, |body| body.state.body.distance);
        self.service.stop_expires = Some(counter + 0.050 + 0.001 * self.train.length);
        self.go_to_next_station();
        // the train weighs something else now
        self.check_vehicles(scene, Orders::WAIT);
        // with an odd first number the train doesn't draw up to a signal at stop
        self.flags.stop_here = reading.values[0].abs().floor() as i64 % 2 != 0;
        self.flags.stop_closer = true;
        self.let_go_of_stop(point);
        if state.advice == Advice::None {
            state.advice = Advice::Ready;
        }
        if self.service.guard.is_some() && has_conductor(&self.service.flags) && self.conductor.is_none() {
            self.flags.guard_signal = true;
        }
    }

    /// The last station of the timetable (`tableUpdateEndOfRoute`).
    fn finish_route(&mut self, scene: &mut Scene<'_, '_>, point: &mut SpeedPoint) {
        self.service.next_stop = self.service.run.next_stop().to_owned();
        self.service.run = Run::none("none");
        scene.tell(self.vehicle, Told::DestinationOver);
        self.flags.stop_closer = false;
        if !self.flags.push_pull {
            self.flags.stop_points = false;
        }
        self.service.stop_expires = None;
        self.let_go_of_stop(point);
        self.next_order(scene, false);
        // it stays until a signal lets it go
        self.flags.stop_here = true;
        self.flags.start_horn = true;
    }

    /// Tells of the train at a station (`record_station`).
    fn record_station(
        &self,
        scene: &mut Scene<'_, '_>,
        point: &SpeedPoint,
        reading: &Reading,
        kind: StationVisit,
    ) {
        let run = &self.service.run;
        let time =
            |time: Option<rsz_scenery::timetable::Clock>| time.map(rsz_scenery::timetable::Clock::minutes);
        let moved = point.moved.unwrap_or(0.0);
        let visit = Visit {
            kind,
            row: run.index,
            station: self.service.next_stop.clone(),
            position: reading.position,
            distance: point.distance + moved,
            stop_at: moved,
            train_length: self.train.length,
            platform: reading.values[1],
            arrival: time(run.current().and_then(|stop| stop.arrival)),
            departure: time(run.current().and_then(|stop| stop.departure)),
        };
        scene.tell(self.vehicle, Told::Station(visit));
    }

    /// The stop point is behind: the next station comes first in what the player sees, and is said to the passengers
    /// (`UpdateNextStop`).
    pub(crate) fn update_next_stop(&mut self, scene: &mut Scene<'_, '_>) {
        let counter = scene
            .body(self.vehicle)
            .map_or(0.0, |body| body.state.body.distance);
        if self.service.stop_expires.is_none_or(|expires| counter <= expires) {
            return;
        }
        self.service.run.shown_from = self.service.run.index;
        self.service.stop_expires = None;
        if std::mem::take(&mut self.service.announce_next) {
            self.announce(scene, Announcement::Next);
        }
    }

    /// Whether a place is a stop for passengers held by the table now, for tests and panels.
    pub fn stop_ahead(&self) -> Option<&SpeedPoint> {
        let counts = PointFlags::ENABLED.with(PointFlags::PASSENGER_STOP);
        self.table.points.iter().find(|point| point.flags.has(counts))
    }
}
