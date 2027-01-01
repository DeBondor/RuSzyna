// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/speedtable.cpp (TableUpdateEvent and its parts)
//! The signals and the signs in the table.

use rsz_core::End;
use rsz_physics::VehicleCommand;

use super::scan::length_as_set;
use super::update::{Advice, Reckoning, Then};
use super::{PointFlags, SpeedPoint};
use crate::cell_command::is_for_driver;
use crate::command::{Reading, SignKind};
use crate::driver::Driver;
use crate::orders::Orders;
use crate::scene::Scene;
use crate::signal_scope::SpeedEnd;
use crate::state::{NO_MOVEMENT, StopReason, least_speed};

/// How long the reach of a magnet along the track is \[m\].
const MAGNET_REACH: f64 = 1.0;
/// A person who drove this far past a signal, or the length of the train and 100 m if that is more, is done with it \[m\].
pub(super) const LEFT_BEHIND: f64 = 250.0;

impl Driver {
    /// How far a person has to go past a sign to be done with it \[m\].
    pub(super) fn left_behind(&self) -> f64 {
        (self.train.length + 100.0).max(LEFT_BEHIND)
    }

    /// A place with an event (`TableUpdateEvent`).
    pub(super) fn read_event(
        &mut self,
        scene: &mut Scene<'_, '_>,
        state: &mut Reckoning,
        point: &mut SpeedPoint,
        index: usize,
    ) -> Then {
        use PointFlags as F;
        if point.flags.any(F::AREA_END) {
            // not a signal: it neither gives a command nor ends a limit
            self.read_area_end(point);
            return Then::Leave;
        }
        if point.flags.any(F::POINT_SPEED) {
            return if self.update_point_limit(scene, point) {
                Then::Leave
            } else {
                Then::Go
            };
        }
        let Some(reading) = point.event().and_then(|event| scene.around.signs.read(event)) else {
            return Then::Leave;
        };
        if point.distance < 0.0 && self.read_passed_event(scene, point, &reading, index) == Then::Leave {
            return Then::Leave;
        }
        if point.distance > 0.0 && self.read_event_ahead(scene, point, &reading, index) == Then::Leave {
            return Then::Leave;
        }
        if self.read_kind(scene, state, point, &reading, index) == Then::Leave {
            return Then::Leave;
        }
        self.read_command(scene, state, point, &reading);
        Then::Go
    }

    /// The end of the area of a signal (`TableUpdateSignalAreaEnd`): the reduced speed the signal showed ends there. On a line
    /// without the mark it holds to the next signal, or until no signal, switch nor stop is in sight.
    fn read_area_end(&mut self, point: &mut SpeedPoint) {
        let runs = self.assignment.list.current().any(Orders::OBEY_TRAIN);
        if point.distance >= -self.train.length {
            // the nearest one comes first. All of the train is to be past it, for the switches lie before it
            if self.speeds.area_end < 0.0 && runs {
                self.speeds.area_end = point.distance + self.train.length;
            }
            return;
        }
        if !runs {
            // it stays for a train order given before the next signal
            return;
        }
        // a signal passed at stop goes on holding the train, and one whose speed holds to the next signal too
        if self.speeds.signal_last > 0.0 && self.speeds.signal_speed_end != SpeedEnd::NextSignal {
            self.speeds.signal_last = -1.0;
        }
        point.clear();
    }

    /// An event the head is past (`tableUpdatePassedEvent`).
    fn read_passed_event(
        &mut self,
        scene: &mut Scene<'_, '_>,
        point: &mut SpeedPoint,
        reading: &Reading,
        index: usize,
    ) -> Then {
        for signal in [&mut self.table.next_signal, &mut self.table.next_stop_signal] {
            *signal = signal.filter(|signal| *signal != index);
        }
        match reading.kind {
            SignKind::EmergencyBrake => {
                self.radio_stop(scene);
                point.clear();
                Then::Leave
            }
            SignKind::Magnet => {
                // that of his own vehicle, behind the head by the vehicles it pushes; REF took that of the first vehicle, and a
                // wagon has none (pull request 1179)
                let own = scene
                    .body(self.vehicle)
                    .map_or(0.0, |body| body.definition.protection.security.magnet_location);
                let pushed = scene.from_head(self.train.ends[End::Front]).into_iter();
                let magnet = pushed
                    .take_while(|id| *id != self.vehicle)
                    .filter_map(|id| scene.body(id))
                    .fold(own, |sum, body| sum + body.definition.length());
                let passed = point.distance < -(magnet + MAGNET_REACH);
                let moves = scene
                    .body(self.vehicle)
                    .is_some_and(|body| body.speed() > NO_MOVEMENT);
                // found under a train which has turned round it isn't run over
                if point.distance < -magnet && (moves || !passed) {
                    scene.command(self.vehicle, VehicleCommand::SetCabSignalLock { on: self.person });
                    self.put_command(scene, &reading.text, reading.values, None, StopReason::Command);
                }
                if passed {
                    point.clear();
                    scene.command(self.vehicle, VehicleCommand::SetCabSignalLock { on: false });
                }
                Then::Leave
            }
            _ => Then::Go,
        }
    }

    /// An event ahead of the head (`tableUpdateEventAhead`).
    fn read_event_ahead(
        &mut self,
        scene: &Scene<'_, '_>,
        point: &mut SpeedPoint,
        reading: &Reading,
        index: usize,
    ) -> Then {
        if matches!(reading.kind, SignKind::EmergencyBrake | SignKind::Magnet) {
            // these work as they are run over
            return Then::Leave;
        }
        if !point.is_signal_for(self.assignment.list.current()) {
            return Then::Go;
        }
        // a car too near to stop goes on, rather than stop on the rails
        let speed = scene.body(self.vehicle).map_or(0.0, |body| body.speed());
        if self.is_car(scene)
            && point.velocity != -1.0
            && point.velocity < 1.0
            && point.distance < -0.5 + (self.braking.distance * 0.2).min(speed * 0.2)
        {
            point.clear();
            return Then::Leave;
        }
        // the one before was passed: this is the nearest now
        self.table.next_signal.get_or_insert(index);
        let known = self
            .table
            .next_stop_signal
            .and_then(|index| self.table.points.get(index));
        if known.is_none_or(|known| known.velocity != 0.0 && point.velocity == 0.0) {
            self.table.next_stop_signal = Some(index);
        }
        Then::Go
    }

    /// What the kind of the sign asks for (`tableUpdateEventKind`).
    fn read_kind(
        &mut self,
        scene: &mut Scene<'_, '_>,
        state: &mut Reckoning,
        point: &mut SpeedPoint,
        reading: &Reading,
        index: usize,
    ) -> Then {
        use PointFlags as F;
        if point.flags.any(F::OUTSIDE_STATION) {
            self.read_outside_station(scene, state, point);
        } else if point.flags.any(F::AUTOMATIC_BLOCK_STOP) {
            self.read_automatic_block(scene, state, point, reading);
        } else if point.is_signal_for(self.assignment.list.current()) {
            if point.distance < 0.0 {
                return self.read_signal_passed(scene, point, reading, index);
            }
            self.read_signal_ahead(scene, state, point);
        } else if point.flags.any(F::ROAD_SPEED) {
            return self.read_road_speed(scene, point);
        } else if point.flags.any(F::SECTION_SPEED) && point.distance < 0.0 {
            self.read_section_speed(point);
        }
        Then::Go
    }

    /// The end of the station for shunting, W5 (`tableUpdateOutsideStation`).
    fn read_outside_station(&mut self, scene: &Scene<'_, '_>, state: &mut Reckoning, point: &SpeedPoint) {
        if self.assignment.list.current().any(Orders::OBEY_TRAIN) {
            // a train may go faster from there on, or already past the last switch
            state.velocity = -1.0;
            let speeds = &self.speeds;
            let holds_past = speeds.signal_last > 0.0 && speeds.signal_speed_end == SpeedEnd::NextSignal;
            if !holds_past && (point.distance < 0.0 || !self.flags.switch_found) {
                self.speeds.signal_last = -1.0;
            }
            return;
        }
        // for shunting it is a stop, to turn round
        state.velocity = 0.0;
        if !self.flags.switch_found {
            // but a signal which faces the other way is to be passed first
            let ahead = point.distance - self.margins.farthest;
            let faces_back = ahead > 0.0 && self.is_signal_facing_back(scene, ahead + self.train.length);
            if !faces_back {
                self.flags.track_end = true;
            }
        }
    }

    /// A signal of the automatic block at stop (`tableUpdateAutomaticBlockStop`).
    fn read_automatic_block(
        &mut self,
        scene: &Scene<'_, '_>,
        state: &mut Reckoning,
        point: &SpeedPoint,
        reading: &Reading,
    ) {
        let speed = scene.body(self.vehicle).map_or(0.0, |body| body.speed());
        if speed < 2.0 && point.distance < self.margins.farthest && self.obstacle.distance > 1000.0 {
            // it stands before it, and nothing is in sight: it goes on by sight, at the second speed
            self.table.skipped = point.event();
            self.flags.by_sight = true;
            self.speeds.restricted = reading.values[1];
        }
        if self.table.skipped != point.event() {
            state.velocity = reading.values[0];
        }
    }

    /// A signal behind the head (`tableUpdateSignalPassed`).
    fn read_signal_passed(
        &mut self,
        scene: &Scene<'_, '_>,
        point: &mut SpeedPoint,
        reading: &Reading,
        index: usize,
    ) -> Then {
        // the speed a road asks for before a place (a bus coming back from its bay) ends there: nothing farther on would end it, as a
        // signal does, and the car would keep to it for as long as there is a junction ahead
        if point.velocity > 0.0 && reading.of_road {
            if self.speeds.signal_last == 0.0 {
                // it told the car to stop before that
                self.speeds.signal_last = -1.0;
            }
            point.clear();
            return Then::Leave;
        }
        if self.person && point.distance < -self.left_behind() {
            self.speeds.signal = -1.0;
            point.clear();
            return Then::Leave;
        }
        self.speeds.signal_last = point.velocity;
        if !scene.around.settings.signal_scope {
            // he goes by what is in sight, as after any other signal
            point.speed_end = SpeedEnd::Unknown;
        }
        self.speeds.signal_speed_end = point.speed_end;
        self.speeds.signal_switches.enter();
        for before in self.table.points.iter_mut().take(index) {
            if before.flags.any(PointFlags::AREA_END) {
                // the end of the area of a signal before it isn't the end of the one of this signal
                before.clear();
            }
            if point.speed_end == SpeedEnd::Switches && before.flags.any(PointFlags::SWITCH) {
                // a long train may still be on them
                before.flags = before.flags.with(PointFlags::SWITCH_BEFORE_SIGNAL);
            }
        }
        Then::Go
    }

    /// The switches the signal passed last protects (`updateSignalSwitches`): a speed which holds up to them ends once the train
    /// has left them, whatever lies ahead (Ie-1 par. 4 ust. 8). The mark of the end of the area in a scenery works beside it. In
    /// REF every speed of a signal held on as long as another signal, a switch or a stop was in sight.
    pub(super) fn update_signal_switches(&mut self, scene: &Scene<'_, '_>) {
        use PointFlags as F;
        if self.speeds.signal_last <= 0.0 || self.speeds.signal_speed_end != SpeedEnd::Switches {
            return;
        }
        let mut ahead = false;
        for point in &self.table.points {
            if point.flags.has(F::EVENT.with(F::SIGNAL)) && point.distance > 0.0 {
                // the switches past the next signal are its own
                break;
            }
            let length = point.track().map_or(0.0, |track| {
                length_as_set(scene.around.network, track, point.route)
            });
            let clear = point.distance + length + self.train.length;
            if point.flags.any(F::SWITCH) && !point.flags.any(F::SWITCH_BEFORE_SIGNAL) && clear > 0.0 {
                ahead = true;
                self.speeds.switch_clear = clear;
            }
        }
        if self.speeds.signal_switches.left(ahead) {
            self.speeds.signal_last = -1.0;
        }
    }

    /// A signal ahead of the head (`tableUpdateSignalAhead`).
    fn read_signal_ahead(&mut self, scene: &Scene<'_, '_>, state: &mut Reckoning, point: &SpeedPoint) {
        self.flags.signal_found = true;
        state.signal_distance = point.distance.min(state.signal_distance);
        if point.distance > state.signal_distance {
            return;
        }
        if self.is_train(scene) && self.obstacle.distance < point.distance {
            // it shows for the vehicle before it. For this one it is a stop, lest what lies beyond should count
            self.speeds.signal_next = 0.0;
            state.velocity = 0.0;
            return;
        }
        self.speeds.signal_next = point.velocity;
        if state.velocity < 0.0 {
            state.velocity = self.train.max_speed;
            self.speeds.signal = self.train.max_speed;
        }
    }

    /// The speed of the line, W27 (`TableUpdateRoadVelocity`): a lower one holds from the head on, a higher one once all of the
    /// train is past the sign. The first look past it handles the sign, then it is only kept for the rear.
    fn read_road_speed(&mut self, scene: &Scene<'_, '_>, point: &mut SpeedPoint) -> Then {
        if point.distance >= 0.0 {
            return Then::Go;
        }
        if self.is_on_road(scene) {
            self.speeds.road = point.velocity;
            return Then::Go;
        }
        let rear_past = point.distance < -self.train.length;
        if rear_past {
            // but not past a lower one the head has come to since
            self.speeds.road = least_speed(point.velocity, self.road_speed_beyond(point));
        } else if point.velocity == least_speed(point.velocity, self.speeds.road) {
            self.speeds.road = point.velocity;
        }
        if !point.flags.any(PointFlags::ROAD_SPEED_HELD) {
            return Then::Go;
        }
        if rear_past {
            point.clear();
        }
        Then::Leave
    }

    /// Whether his vehicle is a road vehicle and nothing else.
    fn is_on_road(&self, scene: &Scene<'_, '_>) -> bool {
        scene
            .body(self.vehicle)
            .is_some_and(|body| body.definition.category_flag() == 2)
    }

    /// The lowest speed of the line of the signs past a given one which the head has passed (`held_road_velocity_beyond`).
    fn road_speed_beyond(&self, sign: &SpeedPoint) -> f64 {
        let counts = PointFlags::ENABLED.with(PointFlags::ROAD_SPEED);
        self.table
            .points
            .iter()
            .filter(|point| point.flags.has(counts) && point.distance < 0.0 && point.distance > sign.distance)
            .fold(-1.0, |lowest, point| least_speed(lowest, point.velocity))
    }

    /// A limit for a stretch behind the head, W9 (`tableUpdateSectionSpeed`).
    fn read_section_speed(&mut self, point: &mut SpeedPoint) {
        let limit = &mut self.speeds.limit_last;
        let lowers = point.velocity == least_speed(point.velocity, *limit) && point.velocity != *limit;
        let rear_past = point.distance < -self.train.length;
        if point.section == 0.0 {
            // it was for the point only
            point.clear();
        } else if lowers {
            // a lower one holds at once
            *limit = point.velocity;
        } else if point.section < 0.0 {
            // it holds to the next one
            if rear_past {
                *limit = point.velocity;
                point.clear();
            }
        } else if rear_past && point.velocity != *limit {
            // a higher one once the train is out of the one before
            *limit = point.velocity;
        } else if point.distance < -self.train.length - point.section {
            *limit = -1.0;
            point.clear();
        }
    }

    /// The command of the sign (`tableUpdateEventCommand`). Of several the first one counts.
    fn read_command(
        &mut self,
        scene: &Scene<'_, '_>,
        state: &mut Reckoning,
        point: &mut SpeedPoint,
        reading: &Reading,
    ) {
        use PointFlags as F;
        if point.flags.any(F::SHUNT_SIGNAL) {
            self.read_shunt_signal(state, point);
        } else if !point.flags.any(F::SECTION_SPEED) && state.advice == Advice::None {
            if state.velocity < 0.0 || state.velocity >= 1.0 {
                self.read_go_signal(scene, state, point);
            } else if point.distance > 0.0 && reading.of_road {
                // the signs beyond a closed crossing aren't for who waits before it
                state.advice = Advice::Nothing;
            } else if reading.to_take {
                self.read_cell_command(scene, state, point);
            }
        }
    }

    /// A signal for shunting (`tableUpdateShuntSignal`).
    fn read_shunt_signal(&mut self, state: &mut Reckoning, point: &mut SpeedPoint) {
        if state.velocity == 0.0 && self.assignment.list.current().any(Orders::OBEY_TRAIN) {
            // its stop isn't for a train
            state.velocity = -1.0;
            if point.flags.any(PointFlags::ELAPSED) {
                point.clear();
            }
        } else if state.advice == Advice::None && state.velocity != 0.0 {
            state.advice = Advice::ShuntVelocity;
            if self.speeds.signal == 0.0 {
                // for who stands to set off
                self.speeds.signal = state.velocity;
            }
            if point.distance < 0.0 {
                self.speeds.signal = state.velocity;
                point.clear();
            }
        }
    }

    /// A signal which lets the train go (`tableUpdateGoSignal`).
    fn read_go_signal(&mut self, scene: &Scene<'_, '_>, state: &mut Reckoning, point: &mut SpeedPoint) {
        state.advice = Advice::SetVelocity;
        if self.speeds.signal == 0.0 {
            self.speeds.signal = -1.0;
        }
        if point.distance >= 0.0 {
            return;
        }
        self.speeds.signal = if state.velocity == 0.0 { 0.0 } else { -1.0 };
        if point.event() != self.table.skipped || point.velocity != self.speeds.restricted {
            // another one than that passed at stop, or it has changed since: no more by sight
            self.flags.by_sight = false;
            self.speeds.restricted = -1.0;
        }
        // handled once, and then dropped; but a sign with the speed of the line is kept for the rear (`TableDropPassedEvent`)
        let is_held = point.flags.any(PointFlags::ROAD_SPEED)
            && !self.is_on_road(scene)
            && point.distance >= -self.train.length;
        if is_held {
            point.flags = point.flags.with(PointFlags::ROAD_SPEED_HELD);
        } else {
            point.clear();
        }
    }

    /// A cell with a command to be done once the train stands before it (`tableUpdateCellCommand`).
    fn read_cell_command(&mut self, scene: &Scene<'_, '_>, state: &mut Reckoning, point: &SpeedPoint) {
        self.table.sign = point.event();
        let ahead = self.obstacle.vehicle;
        let has_driver = ahead.is_some_and(|id| {
            scene.others.contains_key(&id)
                || scene
                    .vehicle(id)
                    .is_some_and(|vehicle| vehicle.state.owner.is_some())
        });
        let pushes = (self.assignment.list.current()).any(Orders::LOOSE_SHUNT.with(Orders::BANK));
        if !is_for_driver(point.distance, self.obstacle.distance, has_driver, pushes) {
            // it is for the vehicle before it. Wagons he pushes take no commands (pull request 1375)
            return;
        }
        // persons stop wherever they like and expect it to work all the same
        let near = if self.person {
            self.margins.farthest.max(LEFT_BEHIND)
        } else {
            self.margins.farthest
        };
        if self.flags.stop_here || point.distance <= near {
            state.advice = Advice::TakeCommand;
        }
    }
}
