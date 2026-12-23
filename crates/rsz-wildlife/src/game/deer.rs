// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/deer.cpp
//! A deer: what it does at any moment follows from its [`DeerState`] alone.

use rsz_core::glam::DVec3;

use super::state::{DeerState, GROUND, Moment, height_along};
use super::{Shown, lean};
use crate::motion::{ramp_integral, slope, smoothstep};
use crate::stance::Clip;

/// The startle begins at one of these moments of the grazing, seconds apart.
pub(crate) const WINDOW: f64 = 0.75;
pub(crate) const STARTLE_TIME: f64 = 0.4;
pub(crate) const FLIGHT_TIME: f64 = 5.5;
/// The flight ends in this moment of the grazing.
const GRAZE_AFTER: f64 = 5.6;
/// The speed rises from 0 to this one between the first two moments of the flight and falls back between the last two, metres a
/// second, as the animation moves the hooves.
const SPEED: f64 = 7.0;
const RAMPS: [f64; 4] = [0.80, 1.20, 3.95, 4.85];
/// The body leans by the ground this far before and behind its middle, metres.
const HALF_BODY: f64 = 0.52;

/// Metres covered `time` seconds after the start of the flight.
pub(crate) fn flight_way(time: f64) -> f64 {
    SPEED * (ramp_integral(time, RAMPS[0], RAMPS[1]) - ramp_integral(time, RAMPS[2], RAMPS[3]))
}

/// Metres of a bound of the figure of a deer at its full speed.
const BOUND: f64 = 2.8;

/// Which part of a stride the figure of a deer is in so far into its flight, and how much of a gallop that is, 0 .. 1.
pub(crate) fn gait(time: f64) -> (f64, f64) {
    let speed = smoothstep(RAMPS[0], RAMPS[1], time) - smoothstep(RAMPS[2], RAMPS[3], time);
    (flight_way(time) / BOUND, speed)
}

/// Metres of the whole flight.
pub(crate) fn flight_length() -> f64 {
    flight_way(FLIGHT_TIME)
}

/// Metres between two samples of the ground on its way.
pub(crate) fn spacing() -> f64 {
    flight_length() / GROUND as f64
}

impl DeerState {
    /// How far into its grazing it is at the moment, seconds, as long as nothing frightens it.
    pub(crate) fn grazing(&self, now: f64) -> f64 {
        let seconds = f64::from(self.grazed) / 1000.0 + (now - self.born.seconds());
        seconds.rem_euclid(Clip::DeerGrazing.length())
    }

    /// When its flight begins.
    fn flees(&self) -> Option<f64> {
        Some(self.alarm?.time.seconds() + STARTLE_TIME)
    }

    /// Where it is `elapsed` seconds into its flight.
    fn on_the_way(&self, elapsed: f64) -> DVec3 {
        let way = flight_way(elapsed);
        self.start.point() + self.heading.vector() * way + DVec3::Y * self.ground_at(way)
    }

    fn ground_at(&self, way: f64) -> f64 {
        height_along(&self.ground, way / flight_length())
    }

    /// Where it is.
    pub(crate) fn position(&self, now: f64) -> DVec3 {
        self.flees()
            .map_or(self.start.point(), |start| self.on_the_way(now - start))
    }

    pub(crate) fn shown(&self, now: f64) -> Shown {
        let clip = |clip, variant, seconds, pitch| Shown {
            position: self.position(now),
            heading: self.heading.vector(),
            pitch,
            clip,
            variant,
            seconds,
        };
        let Some(alarm) = self.alarm.filter(|alarm| Moment::at(now) >= alarm.time) else {
            return clip(Clip::DeerGrazing, 0, self.grazing(now), 0.0);
        };
        let startled = now - alarm.time.seconds();
        if startled < STARTLE_TIME {
            return clip(Clip::DeerStartled, alarm.startle, startled.max(0.0), 0.0);
        }
        // leaning with the ground under its hooves, up the slope ahead
        let elapsed = startled - STARTLE_TIME;
        let pitch = lean(elapsed.min(FLIGHT_TIME), |time| {
            let way = flight_way(time);
            let rise = self.ground_at(way + HALF_BODY) - self.ground_at(way - HALF_BODY);
            slope(rise, 2.0 * HALF_BODY, super::MOST_LEAN)
        });
        if elapsed < FLIGHT_TIME {
            return clip(Clip::DeerFlight, alarm.look, elapsed, pitch);
        }
        // grazing again, where it stopped
        let grazed = GRAZE_AFTER + (elapsed - FLIGHT_TIME);
        clip(
            Clip::DeerGrazing,
            0,
            grazed.rem_euclid(Clip::DeerGrazing.length()),
            pitch,
        )
    }
}
