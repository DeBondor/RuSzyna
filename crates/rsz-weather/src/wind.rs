// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationenvironment.cpp, world/windgust.h
//! The wind at the ground from moment to moment: the described one with its gusts and lulls, or a light changing one where the
//! weather describes none; and the field of gusts it carries over the land.

use std::f32::consts::{PI, TAU};

use rsz_core::Rng;
use rsz_core::glam::{DVec2, Vec2};
use serde::{Deserialize, Serialize};

use crate::conditions::GroundWind;
use crate::num::{clamp, cos, max, sin};
use crate::surface::smoothstep;

/// The field of gusts repeats after so many metres.
pub const GUST_PERIOD: f64 = 256.0;
/// The strongest wind the simulation blows with \[m/s\], whatever a description says.
pub const STRONGEST: f32 = 100.0;
/// The share of the wind blowing in a lull of the field of gusts, and what a full gust adds to it. The mean over the land is
/// about the wind itself.
const LULL: f32 = 0.8;
const GUST: f32 = 0.7;

/// The wind at the ground.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wind {
    /// Where it blows to \[degrees from the north, clockwise\].
    azimuth: f32,
    /// \[degrees/s\]
    azimuth_change: f32,
    /// \[m/s\]; below zero it is a calm which lasts a while.
    velocity: f32,
    /// \[m/s2\]
    velocity_change: f32,
    /// To the next change \[s\].
    change_time: f32,
    vector: Vec2,
    /// How far the wind has carried the gusts \[m\], within [`GUST_PERIOD`].
    carried: DVec2,
}

/// The unit vector of an azimuth, x to the west and z to the north.
fn heading(azimuth: f32) -> Vec2 {
    let angle = azimuth * (PI / 180.0);
    Vec2::new(-sin(angle), cos(angle))
}

/// A speed the simulation can blow with.
fn bounded(speed: f32) -> f32 {
    if speed.is_finite() {
        clamp(speed, 0.0, STRONGEST)
    } else {
        0.0
    }
}

/// The vector of a wind given by where it blows from \[degrees\] and its speed \[m/s\], up to [`STRONGEST`].
pub fn from_direction(direction: f32, speed: f32) -> Vec2 {
    let direction = if direction.is_finite() { direction } else { 0.0 };
    heading(direction + 180.0) * bounded(speed)
}

fn circular(degrees: f32) -> f32 {
    let degrees = degrees % 360.0;
    if degrees < 0.0 { degrees + 360.0 } else { degrees }
}

impl Wind {
    /// A calm which turns into a wind over the first seconds.
    pub fn new(draws: &mut Rng) -> Self {
        let mut draw = |low, high| draws.range(low, high) as f32;
        Self {
            azimuth: draw(0.0, 360.0),
            azimuth_change: draw(-5.0, 5.0),
            velocity: draw(-2.0, 4.0),
            velocity_change: draw(-1.0, 1.0),
            change_time: draw(5.0, 20.0),
            vector: Vec2::ZERO,
            carried: DVec2::ZERO,
        }
    }

    /// `dt` seconds later under a weather which describes the wind or doesn't.
    pub fn step(&mut self, dt: f32, described: &GroundWind, draws: &mut Rng) {
        if described.described {
            self.step_described(dt, described, draws);
        } else {
            self.step_light(dt, draws);
        }
        self.vector = heading(self.azimuth) * max(0.0, self.velocity);
        self.carried = carried(self.carried, self.vector, dt.into());
    }

    /// Up to 4 m/s from anywhere, with quiet spells.
    fn step_light(&mut self, dt: f32, draws: &mut Rng) {
        self.change_time -= dt;
        if self.change_time < 0.0 {
            self.change_time = draws.range(5.0, 15.0) as f32;
            self.velocity_change = draws.range(-0.2, 0.2) as f32;
            // the direction changes less often than the speed, and not for long
            let turning = draws.unit() < 0.05;
            self.azimuth_change = if turning {
                draws.range(-5.0, 5.0) as f32
            } else {
                0.0
            };
        }
        self.azimuth = circular(self.azimuth + self.azimuth_change * dt);
        self.velocity = clamp(self.velocity + self.velocity_change * dt, -2.0, 4.0);
    }

    /// It wanders about the mean speed and direction, every few seconds towards a lull, a breeze or, now and then, a gust
    /// (half as strong again as the mean where the description gives none).
    fn step_described(&mut self, dt: f32, described: &GroundWind, draws: &mut Rng) {
        let mean = bounded(described.speed);
        let gust = max(bounded(described.gust), mean * 1.5);
        // a change going the shorter way round passes north and gives a little over 360
        let direction = match described.direction {
            near if near.abs() < 1000.0 => near,
            far if far.is_finite() => far % 360.0,
            _ => 0.0,
        };
        self.change_time -= dt;
        if self.change_time < 0.0 {
            self.change_time = draws.range(3.0, 9.0) as f32;
            let slow = f64::from(mean);
            let target = if draws.unit() < 0.25 {
                draws.range(slow, gust.into())
            } else {
                draws.range(0.65 * slow, 1.1 * slow)
            };
            self.velocity_change = (target as f32 - self.velocity) / draws.range(1.5, 4.0) as f32;
            let mut turn = direction + 180.0 + draws.range(-12.0, 12.0) as f32 - self.azimuth;
            turn -= 360.0 * (turn / 360.0).round();
            self.azimuth_change = turn / self.change_time;
        }
        self.azimuth = circular(self.azimuth + self.azimuth_change * dt);
        self.velocity = clamp(
            self.velocity + self.velocity_change * dt,
            0.0,
            max(gust, 0.5) * 1.1,
        );
    }

    /// The wind now \[m/s\]: the one the vehicles, the snow and the rails feel.
    pub fn vector(&self) -> Vec2 {
        self.vector
    }

    /// How far the field of gusts has been carried \[m\], each part 0 to [`GUST_PERIOD`]: a shader takes the place of a
    /// point, takes this off, and has the argument of [`gust`].
    pub fn carried(&self) -> DVec2 {
        self.carried
    }

    /// The same `seconds` after the last step.
    pub(crate) fn carried_after(&self, seconds: f64) -> DVec2 {
        carried(self.carried, self.vector, seconds)
    }

    /// How much of a gust blows at a place of the world (its x and z \[m\]), 0 a lull to 1 a gust.
    pub fn gust(&self, place: DVec2) -> f32 {
        gust_at(self.carried, place)
    }

    /// The wind at a place of the world (its x and z \[m\]) with the gusts which run over the land \[m/s\]: 0.8 to 1.5 times
    /// [`Wind::vector`]. For what stands in it (trees, smoke, flags); the vehicles feel the wind without the field, as the
    /// original has it.
    pub fn at(&self, place: DVec2) -> Vec2 {
        over_land(self.vector, self.carried, place)
    }

    pub(crate) fn is_sound(&self) -> bool {
        (0.0..=360.0).contains(&self.azimuth)
            && self.azimuth_change.abs() <= 360.0
            && (-2.0..=2.0 * STRONGEST).contains(&self.velocity)
            && self.velocity_change.abs() <= 2.0 * STRONGEST
            && (-1.0..=20.0).contains(&self.change_time)
            && self.vector.length() <= 2.0 * STRONGEST
            && (0.0..=GUST_PERIOD).contains(&self.carried.x)
            && (0.0..=GUST_PERIOD).contains(&self.carried.y)
    }
}

/// [`Wind::at`] for who has only what [`crate::View`] tells of the wind: its vector and how far it has carried the gusts.
pub fn over_land(vector: Vec2, carried: DVec2, place: DVec2) -> Vec2 {
    vector * (LULL + GUST * gust_at(carried, place))
}

fn gust_at(carried: DVec2, place: DVec2) -> f32 {
    // taken into the period first: a scenery may lie hundreds of kilometres from the origin
    gust(
        (place - carried)
            .rem_euclid(DVec2::splat(GUST_PERIOD))
            .as_vec2(),
    )
}

/// How far the wind has carried the gusts after some more seconds.
fn carried(before: DVec2, wind: Vec2, seconds: f64) -> DVec2 {
    let moved = before + wind.as_dvec2() * seconds;
    moved - (moved / GUST_PERIOD).floor() * GUST_PERIOD
}

/// The field of gusts, 0 a lull to 1 a gust. `place` is the x and z of the world less the way the gusts were carried \[m\];
/// whole periods of it make no difference. Each of its waves goes a whole number of times over the period.
pub fn gust(place: Vec2) -> f32 {
    const TURN: f32 = TAU / GUST_PERIOD as f32;
    let wave = |x: f32, z: f32, phase: f32| sin(place.dot(Vec2::new(x, z) * TURN) + phase);
    let waves = 0.5 * wave(3.0, 1.0, 0.0) + 0.3 * wave(-2.0, 5.0, 1.3) + 0.2 * wave(7.0, -4.0, 4.1);
    smoothstep(-0.3, 0.7, waves)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::testing::approx_eps;

    const WEST: GroundWind = GroundWind {
        described: true,
        direction: 270.0,
        speed: 10.0,
        gust: 18.0,
    };

    fn blow(described: &GroundWind, seconds: u32) -> (Wind, Vec<Vec2>) {
        let mut draws = Rng::named(3, "wind");
        let mut wind = Wind::new(&mut draws);
        let mut felt = Vec::new();
        for _ in 0..seconds * 10 {
            wind.step(0.1, described, &mut draws);
            assert!(wind.is_sound(), "{wind:?}");
            felt.push(wind.vector());
        }
        (wind, felt)
    }

    #[test]
    fn a_described_wind_wanders_about_its_mean() {
        let (_, felt) = blow(&WEST, 3600);
        let felt = &felt[300..];
        let mean = felt.iter().sum::<Vec2>() / felt.len() as f32;
        // from the west it blows to the east, which is -x
        assert!((-12.0..-8.0).contains(&mean.x), "{mean}");
        assert!(mean.y.abs() < 1.0, "{mean}");
        let strongest = felt.iter().map(|wind| wind.length()).fold(0.0, f32::max);
        assert!((14.0..19.81).contains(&strongest), "{strongest}");
    }

    #[test]
    fn a_wind_nobody_described_is_light_and_has_quiet_spells() {
        let (_, felt) = blow(
            &GroundWind {
                described: false,
                ..WEST
            },
            3600,
        );
        assert!(felt.iter().all(|wind| wind.length() <= 4.001));
        assert!(felt.contains(&Vec2::ZERO));
        assert!(felt.iter().any(|wind| wind.length() > 2.0));
    }

    #[test]
    fn a_wind_of_a_storm_beyond_measure_is_held_back() {
        let mad = GroundWind {
            described: true,
            direction: f32::MAX,
            speed: f32::INFINITY,
            gust: f32::MAX,
        };
        let (_, felt) = blow(&mad, 60);
        assert!(felt.iter().all(|wind| wind.length() <= 1.2 * STRONGEST));
    }

    #[test]
    fn the_gusts_go_with_the_wind_and_repeat() {
        let (wind, _) = blow(&WEST, 60);
        let place = DVec2::new(-271_828.0, 141_421.0);
        approx_eps(
            wind.gust(place).into(),
            wind.gust(place + DVec2::new(256.0, -512.0)).into(),
            1e-4,
        );
        // what is here now is a little further along the wind in a while
        let mut later = wind;
        later.carried = wind.carried_after(3.0);
        let along = place + wind.vector().as_dvec2() * 3.0;
        approx_eps(later.gust(along).into(), wind.gust(place).into(), 1e-4);
    }

    #[test]
    fn the_wind_over_the_land_is_about_the_wind() {
        let (wind, _) = blow(&WEST, 60);
        let (mut sum, mut least, mut most) = (0.0, f32::MAX, 0.0_f32);
        for x in 0..64 {
            for z in 0..64 {
                let share =
                    wind.at(DVec2::new(f64::from(x), f64::from(z)) * 4.0).length() / wind.vector().length();
                sum += share / 4096.0;
                (least, most) = (least.min(share), most.max(share));
            }
        }
        assert!((0.97..1.10).contains(&sum), "{sum}");
        assert!(
            (0.799..0.81).contains(&least) && (1.45..1.501).contains(&most),
            "{least} {most}"
        );
    }
}
