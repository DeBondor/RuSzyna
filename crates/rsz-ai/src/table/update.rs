// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/speedtable.cpp (TableUpdate and its parts for the tracks)
//! Reading the table: how fast the train may go, where it has to be slower, and which command waits there.

use rsz_core::VehicleId;
use rsz_physics::VehicleCommand;

use super::scan::length_as_set;
use super::{PointFlags, SpeedPoint};
use crate::driver::Driver;
use crate::orders::Orders;
use crate::scene::Scene;
use crate::signal_scope::SpeedEnd;
use crate::state::{BEYOND_SIGHT, least_speed};
use crate::track_end;

/// What the table asks the driver to do besides going at some speed (`TCommandType`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Advice {
    /// Nothing.
    #[default]
    None,
    /// The departure from the stop is due; a signal may still hold the train.
    Ready,
    /// A signal lets the train go.
    SetVelocity,
    /// A signal lets it shunt.
    ShuntVelocity,
    /// A cell has a command, to be taken standing before it.
    TakeCommand,
    /// Taken note of, and nothing to do.
    Nothing,
}

/// What the places gone through so far come to (`TableUpdateState`). The speeds wanted are in [`crate::state::Speeds`] at once.
pub(super) struct Reckoning {
    pub acceleration: f64,
    pub velocity: f64,
    pub distance: f64,
    pub signal_distance: f64,
    pub advice: Advice,
    /// The limit in force goes on through all places seen.
    pub limit_goes_on: bool,
}

/// What becomes of the rest of a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Then {
    /// On to the next step.
    Go,
    /// Done with it.
    Leave,
}

impl Driver {
    /// Reads the table (`TableUpdate`): changes the speed wanted, the next one and how far it is, and the acceleration.
    pub(crate) fn read_table(&mut self, scene: &mut Scene<'_, '_>) -> Advice {
        let mut state = Reckoning {
            acceleration: 0.0,
            velocity: 0.0,
            distance: 0.0,
            signal_distance: 10_000.0,
            advice: Advice::None,
            limit_goes_on: true,
        };
        self.table.sign = None;
        self.service.at_stop = false;
        self.speeds.next_is_stop = false;
        self.service.stop_in_sight = false;
        scene.command(self.vehicle, VehicleCommand::SetCabSignalLock { on: false });
        self.flags.track_end = false;
        self.flags.switch_found = false;
        self.flags.signal_found = false;
        self.flags.stop_point_found = false;
        self.speeds.area_end = -1.0;
        self.update_point_limits(scene);
        let mut index = 0;
        while index < self.table.points.len() {
            if self.read_point(scene, &mut state, index) {
                break;
            }
            index += 1;
        }
        self.apply_point_limits(scene);
        self.update_signal_switches(scene);
        let nothing_found =
            !(self.flags.signal_found || self.flags.switch_found || self.flags.stop_point_found);
        let runs = self.assignment.list.current().any(Orders::OBEY_TRAIN);
        let speeds = &mut self.speeds;
        let holds_to_next = speeds.signal_speed_end == SpeedEnd::NextSignal;
        if speeds.signal_last >= 0.0 && !holds_to_next && nothing_found && runs {
            speeds.signal_last = -1.0;
        }
        if speeds.limit_end.distance > 0.0 && state.limit_goes_on {
            speeds.limit_end.distance = BEYOND_SIGHT;
        }
        // the speed of a signal ends where its area does, if that is marked, else past the switches
        let marked = speeds.signal_last > 0.0 && speeds.area_end >= 0.0;
        let end = if marked {
            speeds.area_end
        } else {
            speeds.switch_clear
        };
        if speeds.signal_last >= 0.0 && end >= 0.0 {
            speeds.limit_end.distance = speeds.limit_end.distance.max(end);
        }
        let stands = scene.body(self.vehicle).is_none_or(|body| body.speed() < 0.01);
        if self.service.at_stop && stands {
            speeds.desired = 0.0;
        } else {
            for limit in [
                speeds.signal_last,
                speeds.limit_last,
                speeds.road,
                speeds.restricted,
            ] {
                speeds.desired = least_speed(speeds.desired, limit);
            }
        }
        speeds.first_signal = state.signal_distance;
        state.advice
    }

    /// Reads a place of the table (`tableUpdatePoint`). Returns true when what lies after it doesn't matter.
    fn read_point(&mut self, scene: &mut Scene<'_, '_>, state: &mut Reckoning, index: usize) -> bool {
        // worked on as a copy, for what is done here may look at the other places
        let mut point = self.table.points[index];
        if !point.flags.any(PointFlags::ENABLED) {
            return false;
        }
        let stop = self.read_point_copy(scene, state, &mut point, index);
        if let Some(place) = self
            .table
            .points
            .get_mut(index)
            .filter(|place| place.source == point.source)
        {
            *place = point;
        }
        stop
    }

    fn read_point_copy(
        &mut self,
        scene: &mut Scene<'_, '_>,
        state: &mut Reckoning,
        point: &mut SpeedPoint,
        index: usize,
    ) -> bool {
        use PointFlags as F;
        if point.is_rails_end() {
            if self.is_train(scene) {
                self.read_rails_end(scene, state, point);
            }
            return self.speeds.next == 0.0;
        }
        if point.flags.any(F::PASSENGER_STOP) && self.read_stop_point(scene, state, point) == Then::Leave {
            return false;
        }
        state.velocity = point.velocity;
        let length = point.track().map_or(0.0, |track| {
            length_as_set(scene.around.network, track, point.route)
        });
        if point.flags.any(F::SWITCH) {
            self.flags.switch_found = true;
            self.speeds.switch_clear = point.distance + length + self.train.length;
        } else if point.flags.any(F::EVENT) && self.read_event(scene, state, point, index) == Then::Leave {
            return false;
        }
        if state.velocity >= 0.0 && self.read_speed(scene, state, point, length) == Then::Leave {
            return false;
        }
        // where nothing limits the speed, the limit in force can't go on. Limits go on through switches as a rule, and limits at a
        // point say nothing of the line they lie on
        if point.velocity < 0.0
            && !point
                .flags
                .any(F::SWITCH.with(F::PASSENGER_STOP).with(F::POINT_SPEED))
        {
            state.limit_goes_on = false;
        }
        if self.speeds.next >= 0.0 {
            if point.flags.has(F::ENABLED.with(F::EVENT))
                && !point.flags.any(F::POINT_SPEED)
                && self.table.sign.is_none()
            {
                self.table.sign = point.event();
            }
            // beyond a stop nothing matters
            return self.speeds.next == 0.0;
        }
        false
    }

    /// A place with a speed (`speed_target::take`).
    fn read_speed(
        &mut self,
        scene: &Scene<'_, '_>,
        state: &mut Reckoning,
        point: &SpeedPoint,
        length: f64,
    ) -> Then {
        use PointFlags as F;
        // the point lies beyond its sign, and stays ahead until the head passes it
        let is_point = point.flags.any(F::POINT_SPEED);
        state.distance = point.distance + point.beyond;
        if self.reckon_acceleration(scene, state, point, length) == Then::Leave {
            return Then::Leave;
        }
        self.take_for_target(state, point.flags.any(F::PASSENGER_STOP));
        // how far the limit in force goes
        let limit = &mut self.speeds.limit_end;
        if !is_point && state.velocity < limit.velocity && (state.distance < 0.0 || limit.distance > 0.0) {
            limit.distance = state.distance + self.train.length;
            if point.flags.any(F::TRACK) {
                limit.distance += length;
            }
        } else if !point
            .flags
            .any(F::SWITCH.with(F::PASSENGER_STOP).with(F::POINT_SPEED))
        {
            state.limit_goes_on = false;
        }
        Then::Go
    }

    /// The acceleration a place asks for (`tableUpdatePointAcceleration`).
    fn reckon_acceleration(
        &mut self,
        scene: &Scene<'_, '_>,
        state: &mut Reckoning,
        point: &SpeedPoint,
        length: f64,
    ) -> Then {
        use PointFlags as F;
        let Some(speed) = scene.body(self.vehicle).map(|body| body.speed()) else {
            return Then::Leave;
        };
        let is_point = point.flags.any(F::POINT_SPEED);
        if state.distance > 0.0 && (!point.flags.any(F::ELAPSED) || is_point) {
            if speed < 0.01
                && point.flags.has(F::ENABLED.with(F::EVENT).with(F::PASSENGER_STOP))
                && !self.service.at_stop
            {
                // it stands short of its stop: it may draw up
                let far = state.distance > super::stops::FARTHEST_STOP || self.flags.stop_closer;
                state.acceleration = if far { self.speeds.acceleration } else { 0.0 };
            } else {
                self.approach_place(scene, state, is_point, speed);
            }
        } else if point.flags.any(F::TRACK) {
            self.read_track_under(state, point, length);
            return Then::Leave;
        } else if state.velocity > 0.0 {
            state.acceleration = self.speeds.acceleration;
        } else {
            // a sign holds the train past it only at stop
            state.acceleration = if speed < 0.01 { 0.0 } else { -2.0 };
        }
        Then::Go
    }

    /// Towards a place ahead (`tableUpdateApproach`).
    fn approach_place(&mut self, scene: &Scene<'_, '_>, state: &mut Reckoning, is_point: bool, speed: f64) {
        state.acceleration = (state.velocity * state.velocity - speed * speed) / (25.92 * state.distance);
        if speed < state.velocity || state.velocity == 0.0 {
            state.acceleration =
                self.with_room_to_brake(scene, state.acceleration, state.velocity, state.distance);
        }
        let near = if is_point && state.velocity > 0.0 {
            self.point_limit_approach(scene)
        } else {
            self.margins.nearest
        };
        if state.distance < near && state.velocity < self.speeds.desired {
            self.speeds.desired = state.velocity;
        }
    }

    /// A track the head is on or past: it limits the train until all of it has left (`tableUpdateTrackBehind`).
    fn read_track_under(&mut self, state: &mut Reckoning, point: &SpeedPoint, length: f64) {
        let left = state.distance + length;
        if state.velocity >= 1.0 && left < -self.train.length {
            return;
        }
        self.speeds.desired = self.speeds.desired.min(state.velocity);
        let limit = &mut self.speeds.limit_end;
        if state.velocity < limit.velocity {
            limit.distance = left + self.train.length;
        } else if limit.distance > 0.0
            && !point
                .flags
                .any(PointFlags::SWITCH.with(PointFlags::PASSENGER_STOP))
        {
            // the limit can begin after this one, so only then it is broken
            state.limit_goes_on = false;
        }
    }

    /// The end of the rails as a place to stop at (`speed_target::take_track_end`).
    fn read_rails_end(&mut self, scene: &Scene<'_, '_>, state: &mut Reckoning, point: &SpeedPoint) {
        let speed = scene.body(self.vehicle).map_or(0.0, |body| body.speed());
        let distance = point.distance + point.beyond;
        let stop = track_end::stop_acceleration(speed, distance);
        if !track_end::is_target(stop, state.acceleration) {
            return;
        }
        state.acceleration = stop;
        state.velocity = 0.0;
        state.distance = distance;
        if distance < self.margins.nearest {
            self.speeds.desired = 0.0;
        }
        self.take_for_target(state, false);
        // a limit in force up to the end reaches there with all of the train
        let limit = &mut self.speeds.limit_end;
        if limit.velocity > 0.0 && (distance < 0.0 || limit.distance > 0.0) {
            limit.distance = distance + self.train.length;
        } else {
            state.limit_goes_on = false;
        }
    }

    /// Takes a place for the one to drive towards, if it asks for more than those before it (`take_target`).
    fn take_for_target(&mut self, state: &Reckoning, passenger_stop: bool) {
        let speeds = &mut self.speeds;
        // farther ones with the same limit don't count, they would only slow the train down. The first speed found is the first
        // target, and what lies farther takes its place if it asks for less
        let harder = state.acceleration <= speeds.acceleration;
        if harder && (state.velocity < speeds.next || speeds.next < 0.0) {
            speeds.acceleration = state.acceleration;
            speeds.next = state.velocity;
            speeds.distance = state.distance;
            speeds.next_is_stop = state.velocity == 0.0 && passenger_stop;
        }
    }

    /// Whether he drives a rail vehicle (`is_train`).
    pub fn is_train(&self, scene: &Scene<'_, '_>) -> bool {
        self.has_category(scene, self.vehicle, 1)
    }

    /// Whether he drives a road vehicle (`is_car`).
    pub fn is_car(&self, scene: &Scene<'_, '_>) -> bool {
        self.has_category(scene, self.vehicle, 2)
    }

    fn has_category(&self, scene: &Scene<'_, '_>, id: VehicleId, category: i32) -> bool {
        scene
            .body(id)
            .is_some_and(|body| body.definition.category_flag() & category != 0)
    }
}
