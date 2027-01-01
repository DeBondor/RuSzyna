// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/powerlesssection.h, vehicle/powerlesssection.cpp
//! Sections of the line run without power: how a train runs already before it comes to one.

use rsz_core::End;
use rsz_vehicle_def::fiz::Couplings;
use serde::{Deserialize, Serialize};

use crate::driver::Driver;
use crate::scene::Scene;
use crate::table::SpeedPoint;

/// What it takes to wind the controller back \[s\].
const SHUT_OFF_TIME: f64 = 5.0;
/// What it takes to bring the pantographs down \[s\].
const LOWERING_TIME: f64 = 12.0;
/// A slower train shuts off once its pantograph is on the section: it needs its speed to run through it, and one standing before it,
/// or with no more than its head on it, has to start \[km/h\].
const LEAST_SPEED: f64 = 20.0;

/// How the train runs, in the order of what is asked for, the least first (`Running`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Running {
    /// As always.
    #[default]
    Usual,
    /// No current is taken.
    Coasting,
    /// Nor are the pantographs up.
    Lowered,
}

/// What the `overhead` of a track asks for: below zero nothing, zero no current, above it the pantographs down too (`AskedBy`).
pub fn asked_by(overhead: f32) -> Running {
    if overhead < 0.0 {
        Running::Usual
    } else if overhead > 0.0 {
        Running::Lowered
    } else {
        Running::Coasting
    }
}

/// How the train runs already, its head so many metres before a section which asks for something, or on it (0), at a speed
/// \[km/h\] (`Before`).
pub fn before(section: Running, distance: f64, speed: f64) -> Running {
    if section == Running::Usual || speed < LEAST_SPEED {
        return Running::Usual;
    }
    let time_left = distance / (speed / 3.6);
    if section == Running::Lowered && time_left < LOWERING_TIME {
        Running::Lowered
    } else if time_left < SHUT_OFF_TIME {
        Running::Coasting
    } else {
        Running::Usual
    }
}

impl Driver {
    /// The train is to take no current: told by an event, by the track under a vehicle with pantographs, or by the section ahead
    /// (`runsWithoutCurrent`).
    pub(crate) fn runs_without_current(&self) -> bool {
        let overhead = &self.power.overhead;
        overhead.mode >= 0.0 || overhead.track_without_current || self.power.powerless_ahead != Running::Usual
    }

    /// The same for its pantographs (`runsWithPantographsDown`).
    pub(crate) fn runs_with_pantographs_down(&self) -> bool {
        let overhead = &self.power.overhead;
        overhead.mode > 0.0
            || overhead.track_without_pantographs
            || self.power.powerless_ahead == Running::Lowered
    }

    /// Vehicles other than those with series motors take no power on such a section either, unless they go too slowly to run through
    /// it (`holdsPowerOff`). In REF they do; this is from the newer MaSzyna.
    pub(crate) fn holds_power_off(&self, scene: &Scene<'_, '_>) -> bool {
        let speed = scene.body(self.vehicle).map_or(0.0, |own| own.speed());
        scene.around.settings.powerless_ahead
            && self.takes_from_wire(scene)
            && self.runs_without_current()
            && !self.runs_on_genset(scene)
            && before(Running::Coasting, 0.0, speed) != Running::Usual
    }

    /// The main circuit takes its power from a wire.
    pub(crate) fn takes_from_wire(&self, scene: &Scene<'_, '_>) -> bool {
        scene
            .body(self.pantographs)
            .is_some_and(|roof| roof.definition.has_collectors())
    }

    /// What the tracks under the train ask for, from its head to the last vehicle with pantographs driven from here
    /// (`powerlessUnderTrain`). The signs We8 and We2 hold from the head of the train on, wherever its pantographs are: driven from a
    /// control car, the head can be long past the section when the pantographs get to it.
    fn powerless_under_train(&self, scene: &Scene<'_, '_>) -> Running {
        let network = scene.around.network;
        let (mut passed, mut asked) = (Running::Usual, Running::Usual);
        for id in scene.from_head(self.train.ends[End::Front]) {
            let track = scene.vehicle(id).and_then(|vehicle| vehicle.track());
            if let Some(track) = track.and_then(|track| network.track(track)) {
                passed = passed.max(asked_by(track.overhead));
            }
            // an engine hauled dead takes no power, and one which banks the train has a driver of its own
            let has_pantographs = scene
                .body(id)
                .is_some_and(|body| body.definition.has_collectors());
            let driven = || {
                id == self.vehicle
                    || (scene.around.vehicles).are_connected(id, self.vehicle, Couplings::CONTROL)
            };
            if has_pantographs && driven() {
                asked = passed;
            }
        }
        asked
    }

    /// What a track of the table asks for: one ahead, or one the head has got to and its first axle not yet (`powerlessAt`).
    pub(crate) fn powerless_at(&self, scene: &Scene<'_, '_>, point: &SpeedPoint) -> Running {
        let head = scene
            .body(self.train.ends[End::Front])
            .map_or(0.0, |head| head.definition.length());
        if !scene.around.settings.powerless_ahead || point.distance <= -head || point.is_rails_end() {
            return Running::Usual;
        }
        point
            .track()
            .and_then(|track| scene.around.network.track(track))
            .map_or(Running::Usual, |track| asked_by(track.overhead))
    }

    /// Looks for a section run without power in the table (`scanPowerlessSection`).
    pub(crate) fn scan_powerless_section(&mut self, scene: &Scene<'_, '_>) {
        self.power.powerless_ahead = Running::Usual;
        if !scene.around.settings.powerless_ahead || !self.takes_from_wire(scene) {
            return;
        }
        let speed = scene.body(self.vehicle).map_or(0.0, |own| own.speed());
        let under = before(self.powerless_under_train(scene), 0.0, speed);
        // a stretch with the pantographs down can follow one without current only, and they need more time to come down
        self.power.powerless_ahead = (self.table.points.iter())
            .map(|point| before(self.powerless_at(scene, point), point.distance, speed))
            .fold(under, Running::max);
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `test_powerless_section.cpp`.

    use super::Running::{Coasting, Lowered, Usual};
    use super::*;

    #[test]
    fn a_track_asks_by_its_number() {
        assert_eq!([-1.0, 0.0, 1.0].map(asked_by), [Usual, Coasting, Lowered]);
    }

    #[test]
    fn the_current_is_shut_off_a_few_seconds_before_and_the_pantographs_go_down_earlier() {
        // 72 km/h: 20 m/s
        for (section, distance, running) in [
            (Coasting, 500.0, Usual),
            (Coasting, 110.0, Usual),
            (Coasting, 90.0, Coasting),
            (Lowered, 260.0, Usual),
            (Lowered, 200.0, Lowered),
            (Usual, 10.0, Usual),
            // the head on it
            (Coasting, 0.0, Coasting),
            (Lowered, 0.0, Lowered),
        ] {
            assert_eq!(before(section, distance, 72.0), running, "{section:?} {distance}");
        }
    }

    #[test]
    fn a_train_which_stands_or_crawls_keeps_its_power_to_get_through() {
        assert_eq!(before(Coasting, 5.0, 0.0), Usual);
        assert_eq!(before(Coasting, 0.0, 0.0), Usual);
        assert_eq!(before(Lowered, 5.0, 15.0), Usual);
    }
}
