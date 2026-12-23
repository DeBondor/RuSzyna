// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/animals.h, world/animals.cpp, world/deer.cpp
//! What the animals have to know of the world around them, as plain values and a few questions the caller answers.

use rsz_core::glam::DVec3;
use serde::{Deserialize, Serialize};

/// The sun this far below the horizon is the night, degrees.
const NIGHT: f64 = -4.0;
/// A rain heavier than this (the overcast past 1) keeps the birds in.
const HEAVY_RAIN: f64 = 1.5;

/// The season of the year.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Season {
    Spring,
    #[default]
    Summer,
    Autumn,
    Winter,
}

/// What falls from the sky.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Falling {
    #[default]
    Nothing,
    Rain,
    Snow,
}

/// The season, the hour and the weather, as far as an animal cares.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sky {
    pub season: Season,
    pub falling: Falling,
    /// How high the sun is over the horizon, degrees; below 0 it has set.
    pub sun: f64,
    /// How light it is outside, 0 the darkest night .. 1 a bright day.
    pub light: f64,
    /// The cover of clouds: 0 none .. 1 all of the sky, up to 2 as the rain gets heavier.
    pub overcast: f64,
    /// Of the air, degrees Celsius.
    pub temperature: f64,
}

impl Default for Sky {
    /// Noon on a fine summer day.
    fn default() -> Self {
        Self {
            season: Season::Summer,
            falling: Falling::Nothing,
            sun: 50.0,
            light: 1.0,
            overcast: 0.0,
            temperature: 22.0,
        }
    }
}

impl Sky {
    /// Whether the birds fly: in the daytime, not in a heavy rain.
    pub fn birds_fly(&self) -> bool {
        !self.is_night() && (self.falling != Falling::Rain || self.overcast <= HEAVY_RAIN)
    }

    /// Whether the sun is well below the horizon.
    pub fn is_night(&self) -> bool {
        self.sun < NIGHT
    }
}

/// The ground under a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    /// Metres, in the world.
    pub height: f64,
    /// Whether it is the surface of water.
    pub water: bool,
}

/// The ground around the line. Every closure `Fn(DVec3, f64) -> Option<Ground>` is one.
pub trait Land {
    /// The highest ground under or over the point (only its `x` and `z` count) that isn't higher than `ceiling`, `None` where
    /// there is none. The bed of the track isn't ground.
    fn ground(&self, point: DVec3, ceiling: f64) -> Option<Ground>;

    /// Whether a platform is near the point, so that no animal is put there; see [`platform_is_near`].
    fn platform(&self, _point: DVec3) -> bool {
        false
    }
}

impl<F: Fn(DVec3, f64) -> Option<Ground>> Land for F {
    fn ground(&self, point: DVec3, ceiling: f64) -> Option<Ground> {
        self(point, ceiling)
    }
}

/// Whether the name of the file of a model (with its folder) is that of a platform or of what stands on one.
pub fn is_platform_model(name: &str) -> bool {
    contains(name, "peron")
}

/// Whether a platform model at `platform`, `reach` metres in radius, keeps the animals away from `point`.
pub fn platform_is_near(point: DVec3, platform: DVec3, reach: f64) -> bool {
    /// Metres, to which the reach of the model is added.
    const RANGE: f64 = 100.0;
    platform.distance(point) < RANGE + reach
}

/// Whether the name of a material is that of water.
pub fn is_water_material(name: &str) -> bool {
    ["water", "woda", "wody"].iter().any(|part| contains(name, part))
}

/// Whether `part` (in small letters) is in the name, in letters of any size.
fn contains(name: &str, part: &str) -> bool {
    name.as_bytes()
        .windows(part.len())
        .any(|window| window.eq_ignore_ascii_case(part.as_bytes()))
}

/// A place on a track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// The middle of the track, on the sleepers: lower than the head of the rails by their height.
    pub position: DVec3,
    /// The way along the track, level, of length 1.
    pub forward: DVec3,
}

/// How to take the switches when looking ahead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switches {
    /// Not at all: the way may go elsewhere by the time the train gets there. A switch the train stands on counts too.
    Stop,
    /// Through them, the way they are set now.
    AsSet,
}

/// The cross section of the bed of a track.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bed {
    /// How far from the middle of the track its top is flat, metres.
    pub flat: f32,
    /// How wide its slope is on each side, metres.
    pub slope: f32,
    /// How deep its slope goes down, metres.
    pub height: f32,
}

impl Default for Bed {
    fn default() -> Self {
        Self {
            flat: 1.9,
            slope: 0.9,
            height: 0.3,
        }
    }
}

impl Bed {
    /// The height of the bed `distance` metres from the middle of the track whose top is at `top`: flat as far as the rails and
    /// what is beside them, then down the slope; `None` farther out.
    pub(crate) fn height_at(&self, distance: f64, top: f64) -> Option<f64> {
        let (flat, slope, height) = (
            f64::from(self.flat),
            f64::from(self.slope),
            f64::from(self.height),
        );
        if distance <= flat {
            return Some(top);
        }
        if height <= 0.0 || slope <= 0.0 || distance > flat + slope {
            return None;
        }
        Some(top - height * (distance - flat) / slope)
    }
}

/// The line ahead of a train, the way it goes. With the feature `track`, `TrackWay` is one made of a network of `rsz-track`.
pub trait Way {
    /// The place `distance` metres ahead of the front of the train, `None` past the end of the tracks, a crossing of roads and,
    /// with [`Switches::Stop`], a switch.
    fn place(&self, distance: f64, switches: Switches) -> Option<Place>;

    /// The bed of the track there.
    fn bed(&self, _distance: f64) -> Bed {
        Bed::default()
    }
}

/// No line ahead: nothing is put before such a train, but what is there already flees from it.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoWay;

impl Way for NoWay {
    fn place(&self, _distance: f64, _switches: Switches) -> Option<Place> {
        None
    }
}

/// The line ahead as points at equal steps, the first one at the front of the train.
#[derive(Clone, Copy, Debug)]
pub struct Points<'a> {
    /// The middle of the track on the sleepers.
    pub points: &'a [DVec3],
    /// Metres from one to the next.
    pub step: f64,
    /// The first metre which isn't plain track any more: a switch.
    pub plain: f64,
}

impl Way for Points<'_> {
    fn place(&self, distance: f64, switches: Switches) -> Option<Place> {
        if !(distance >= 0.0 && self.step > 0.0) || (switches == Switches::Stop && distance >= self.plain) {
            return None;
        }
        let at = distance / self.step;
        let index = (at as usize).min(self.points.len().checked_sub(2)?);
        if at > (self.points.len() - 1) as f64 {
            return None;
        }
        let (from, to) = (self.points[index], self.points[index + 1]);
        let forward = DVec3::new(to.x - from.x, 0.0, to.z - from.z).try_normalize()?;
        Some(Place {
            position: from.lerp(to, at - index as f64),
            forward,
        })
    }
}

/// A train, as an animal meets it.
#[derive(Clone, Copy)]
pub struct Train<'a> {
    /// Its number, the same from step to step.
    pub id: u32,
    /// The middle of the vehicle it is driven from.
    pub position: DVec3,
    /// The places of all its couplers; the nearest one is the front the boars run from. Empty: `position` is taken.
    pub couplers: &'a [DVec3],
    /// The way it goes (or the occupied cab looks), of length 1.
    pub forward: DVec3,
    /// Metres a second, without a sign.
    pub speed: f64,
    /// Whether the horn sounds.
    pub horn: bool,
    /// How far ahead its lights dazzle an animal in the dark, metres: 0 when off, about 150 for dimmed and 300 for full lights.
    pub lights: f64,
    /// Whether somebody drives it for whom animals are put on the line ahead.
    pub leads: bool,
    /// The line ahead of its front.
    pub way: &'a dyn Way,
}

impl std::fmt::Debug for Train<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Train")
            .field("id", &self.id)
            .field("position", &self.position)
            .field("speed", &self.speed)
            .field("horn", &self.horn)
            .field("lights", &self.lights)
            .finish_non_exhaustive()
    }
}

impl<'a> Train<'a> {
    /// A driven train at `position` going `speed` m/s the way `forward`, silent and dark.
    pub fn new(id: u32, position: DVec3, forward: DVec3, speed: f64, way: &'a dyn Way) -> Self {
        Self {
            id,
            position,
            couplers: &[],
            forward,
            speed,
            horn: false,
            lights: 0.0,
            leads: true,
            way,
        }
    }

    /// Whether its numbers can be reckoned with.
    pub(crate) fn is_sound(&self) -> bool {
        self.position.is_finite() && self.forward.is_finite() && self.speed.is_finite() && self.speed >= 0.0
    }

    /// The end of the train nearest to the point.
    pub(crate) fn front(&self, point: DVec3) -> DVec3 {
        let mut best = self.position;
        let mut least = best.distance_squared(point);
        for coupler in self.couplers {
            let distance = coupler.distance_squared(point);
            if distance < least {
                (best, least) = (*coupler, distance);
            }
        }
        best
    }
}

/// A span of the contact wire.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wire {
    pub start: DVec3,
    pub end: DVec3,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn birds_stay_in_at_night_and_in_heavy_rain() {
        let day = Sky::default();
        assert!(day.birds_fly());
        assert!(Sky { sun: -3.9, ..day }.birds_fly());
        assert!(!Sky { sun: -4.1, ..day }.birds_fly());
        let rain = |overcast| Sky {
            falling: Falling::Rain,
            overcast,
            ..day
        };
        assert!(rain(1.5).birds_fly());
        assert!(!rain(1.6).birds_fly());
        assert!(Sky { overcast: 1.6, ..day }.birds_fly());
    }

    #[test]
    fn names_of_platforms_and_water() {
        assert!(is_platform_model("models/Peronowe/lawka.e3d"));
        assert!(!is_platform_model("models/budynki/dom.e3d"));
        assert!(is_water_material("textures/WODA_staw") && is_water_material("bluewater"));
        assert!(!is_water_material("trawa"));
        assert!(platform_is_near(DVec3::ZERO, DVec3::X * 250.0, 200.0));
        assert!(!platform_is_near(DVec3::ZERO, DVec3::X * 310.0, 200.0));
    }

    #[test]
    fn a_bed_is_flat_then_slopes_then_ends() {
        let bed = Bed {
            flat: 2.0,
            slope: 1.0,
            height: 0.5,
        };
        assert_eq!(bed.height_at(1.9, 10.0), Some(10.0));
        assert_eq!(bed.height_at(2.5, 10.0), Some(9.75));
        assert_eq!(bed.height_at(3.1, 10.0), None);
        assert_eq!(Bed { height: 0.0, ..bed }.height_at(2.5, 10.0), None);
    }

    #[test]
    fn points_end_and_stop_at_switches() {
        let points = [DVec3::ZERO, DVec3::Z * 10.0, DVec3::Z * 20.0];
        let way = Points {
            points: &points,
            step: 10.0,
            plain: 15.0,
        };
        assert_eq!(way.place(12.0, Switches::Stop).unwrap().position, DVec3::Z * 12.0);
        assert!(way.place(16.0, Switches::Stop).is_none());
        assert_eq!(way.place(20.0, Switches::AsSet).unwrap().forward, DVec3::Z);
        assert!(way.place(20.1, Switches::AsSet).is_none());
        let none = Points { points: &[], ..way };
        assert!(none.place(0.0, Switches::AsSet).is_none());
    }

    #[test]
    fn the_nearest_coupler_is_the_front() {
        let couplers = [DVec3::Z * 50.0, DVec3::Z * -50.0];
        let train = Train {
            couplers: &couplers,
            ..Train::new(1, DVec3::ZERO, DVec3::Z, 10.0, &NoWay)
        };
        assert_eq!(train.front(DVec3::Z * 100.0), DVec3::Z * 50.0);
        assert_eq!(train.front(DVec3::Z * -100.0), DVec3::Z * -50.0);
    }
}
