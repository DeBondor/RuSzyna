// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/sun.cpp, environment/moon.cpp
//! Where the sun and the moon stand and how bright they are.

use rsz_core::glam::Vec3;
use rsz_core::math::{acos, asin, atan2, cos, hypot, pow, sin, tan};
use serde::{Deserialize, Serialize};

use crate::clock::Clock;
use crate::num;

/// The pressure of the air the refraction is reckoned with \[hPa\].
const PRESSURE: f64 = 1013.0;
/// What the original takes for the full light of the sun \[W/m2\].
const FULL: f64 = 1399.0;

/// Where the sky is looked at from.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Observer {
    /// Degrees to the north.
    pub latitude: f64,
    /// Degrees to the east.
    pub longitude: f64,
}

impl Default for Observer {
    /// The middle of Poland, where the original puts every scenery.
    fn default() -> Self {
        Self {
            latitude: 52.0,
            longitude: 19.0,
        }
    }
}

/// The sun.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sun {
    /// Its height over the horizon with the refraction \[degrees\].
    pub height: f32,
    /// A unit vector to it: x to the west, y up, z to the north.
    pub direction: Vec3,
    /// Its light on level ground above the air, 0 to about 1; 0 below the horizon.
    pub intensity: f32,
    /// The local mean sidereal time \[degrees\]: with the latitude it turns the stars.
    pub sidereal: f64,
}

/// The moon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moon {
    /// Its height over the horizon with the refraction \[degrees\].
    pub height: f32,
    /// A unit vector to it: x to the west, y up, z to the north.
    pub direction: Vec3,
    /// Its light on level ground on the scale of [`Sun::intensity`], up to about 0.15 (as the original makes it, far more than
    /// a real moon gives).
    pub intensity: f32,
    /// Its brightness as a share of the full moon, 0..1.
    pub brightness: f32,
    /// The lit share of its disc, 0..1.
    pub illumination: f32,
    /// The angle between the sun and the earth seen from it \[degrees\]: 0 at the full moon, 180 at the new one.
    pub phase_angle: f32,
    /// Its age \[days since the new moon\], 0 to 29.53.
    pub age: f32,
    /// The angular radius of its disc \[radians\].
    pub angular_radius: f32,
}

fn circle(value: f64, range: f64) -> f64 {
    let value = value % range;
    if value < 0.0 { value + range } else { value }
}

fn turn(degrees: f64) -> f64 {
    circle(degrees, 360.0)
}

fn sin_deg(degrees: f64) -> f64 {
    sin(degrees.to_radians())
}

fn cos_deg(degrees: f64) -> f64 {
    cos(degrees.to_radians())
}

fn atan2_deg(y: f64, x: f64) -> f64 {
    atan2(y, x).to_degrees()
}

impl Observer {
    /// The local mean sidereal time \[degrees\]. The one at Greenwich is the mean longitude of the sun and 180 degrees, for the
    /// day number counted from 31 December 1999, 0 h (Schlyter).
    fn sidereal(self, clock: &Clock) -> f64 {
        let greenwich = circle(
            6.599_160_4 + 0.065_709_824_2 * clock.orbital_days() + clock.universal_hours(),
            24.0,
        );
        turn(greenwich * 15.0 + self.longitude)
    }

    /// The height over the horizon without the air \[degrees\] of what stands at an hour angle and a declination.
    fn height(self, hour_angle: f64, declination: f64) -> f64 {
        let cosine = sin_deg(declination) * sin_deg(self.latitude)
            + cos_deg(declination) * cos_deg(self.latitude) * cos_deg(hour_angle);
        90.0 - acos(cosine.clamp(-1.0, 1.0)).to_degrees()
    }

    /// The unit vector to a body from its hour angle and declination, at the given height with the refraction.
    fn direction(self, hour_angle: f64, declination: f64, height: f64) -> Vec3 {
        let west = cos_deg(declination) * sin_deg(hour_angle);
        let north = cos_deg(self.latitude) * sin_deg(declination)
            - sin_deg(self.latitude) * cos_deg(declination) * cos_deg(hour_angle);
        let horizontal = hypot(west, north);
        if horizontal < 1e-9 {
            return if height >= 0.0 { Vec3::Y } else { Vec3::NEG_Y };
        }
        let scale = cos_deg(height) / horizontal;
        Vec3::new(
            (west * scale) as f32,
            sin_deg(height) as f32,
            (north * scale) as f32,
        )
        .normalize()
    }
}

/// The hour angle of a right ascension, -180..180 degrees.
fn hour_angle(sidereal: f64, right_ascension: f64) -> f64 {
    match sidereal - right_ascension {
        angle if angle < -180.0 => angle + 360.0,
        angle if angle > 180.0 => angle - 360.0,
        angle => angle,
    }
}

/// The height with the refraction \[degrees\] of a height without it, in air of a temperature \[degrees C\].
fn refracted(height: f64, temperature: f64) -> f64 {
    // near the zenith the formula breaks down, and the refraction is nearly none
    if height > 85.0 {
        return height;
    }
    let tangent = tan(height.to_radians());
    let seconds = if height >= 5.0 {
        58.1 / tangent - 0.07 / pow(tangent, 3.0) + 0.000_086 / pow(tangent, 5.0)
    } else if height >= -0.575 {
        1735.0 + height * (-518.2 + height * (103.4 + height * (-12.79 + height * 0.711)))
    } else {
        -20.774 / tangent
    };
    height + seconds * (PRESSURE * 283.0 / (1013.0 * (273.0 + temperature))) / 3600.0
}

/// The sunlight over the air on level ground \[W/m2\] with the sun at a height, on a day of the year.
fn irradiance(year_day: u16, height: f64) -> f64 {
    let day = f64::from(year_day.saturating_sub(1)) * 360.0 / 365.0;
    let distance = 1.000_110
        + 0.034_221 * cos_deg(day)
        + 0.001_280 * sin_deg(day)
        + (0.000_719 * cos_deg(2.0 * day) + 0.000_077 * sin_deg(2.0 * day));
    let share = cos_deg(90.0 - height);
    if share > 0.0 {
        1367.0 * distance * share
    } else {
        0.0
    }
}

impl Sun {
    /// The sun at a moment, seen from a place, in air of a temperature \[degrees C\].
    pub fn at(clock: &Clock, observer: Observer, temperature: f32) -> Self {
        let days = clock.orbital_days();
        let perihelion = 282.9404 + 4.709_35e-5 * days;
        let eccentricity = 0.016_709 - 1.151e-9 * days;
        let mean = turn(356.0470 + 0.985_600_258_5 * days);
        let obliquity = 23.4393 - 3.563e-7 * days;
        let eccentric =
            mean + (eccentricity * sin_deg(mean) * (1.0 + eccentricity * cos_deg(mean))).to_degrees();
        let x = cos_deg(eccentric) - eccentricity;
        let y = sin_deg(eccentric) * (1.0 - eccentricity * eccentricity).sqrt();
        let longitude = turn(atan2_deg(y, x) + perihelion);
        let declination = asin(sin_deg(obliquity) * sin_deg(longitude)).to_degrees();
        let right_ascension = turn(atan2_deg(
            cos_deg(obliquity) * sin_deg(longitude),
            cos_deg(longitude),
        ));

        let sidereal = observer.sidereal(clock);
        let hour_angle = hour_angle(sidereal, right_ascension);
        let height = refracted(observer.height(hour_angle, declination), temperature.into());
        Self {
            height: height as f32,
            direction: observer.direction(hour_angle, declination, height),
            intensity: (irradiance(clock.year_day(), height) / FULL) as f32,
            sidereal,
        }
    }
}

/// The place of the moon among the stars.
struct Orbit {
    /// Degrees.
    declination: f64,
    /// Degrees.
    right_ascension: f64,
    /// Of the centre of the earth \[its radii\].
    distance: f64,
    /// The ecliptic longitude less that of the sun \[degrees, 0..360\].
    elongation: f64,
    /// The ecliptic latitude \[degrees\].
    latitude: f64,
}

/// The eccentric anomaly of the moon \[degrees\] of its mean one.
fn moon_anomaly(mean: f64, eccentricity: f64) -> f64 {
    let better = |e: f64| {
        e - (e - (eccentricity * sin_deg(e)).to_degrees() - mean) / (1.0 - eccentricity * cos_deg(e))
    };
    let mut before =
        mean + (eccentricity * sin_deg(mean) * (1.0 + eccentricity * cos_deg(mean))).to_degrees();
    let mut anomaly = better(before);
    // two or three rounds do; the limit is for numbers which are none
    for _ in 0..20 {
        if (before - anomaly).abs() <= 0.005 {
            break;
        }
        (before, anomaly) = (anomaly, better(anomaly));
    }
    anomaly
}

impl Orbit {
    fn at(days: f64) -> Self {
        const ECCENTRICITY: f64 = 0.054_900;
        const INCLINATION: f64 = 5.1454;
        const MEAN_DISTANCE: f64 = 60.2666;
        let obliquity = turn(23.4393 - 3.563e-7 * days);
        let node = turn(125.1228 - 0.052_953_808_3 * days);
        let perigee = turn(318.0634 + 0.164_357_322_3 * days);
        let mean = turn(115.3654 + 13.064_992_950_9 * days);
        let anomaly = moon_anomaly(mean, ECCENTRICITY);
        // in the plane of the orbit
        let x = MEAN_DISTANCE * (cos_deg(anomaly) - ECCENTRICITY);
        let y = MEAN_DISTANCE * sin_deg(anomaly) * (1.0 - ECCENTRICITY * ECCENTRICITY).sqrt();
        let distance = (x * x + y * y).sqrt();
        // turned into the plane of the ecliptic
        let along = turn(atan2_deg(y, x)) + perigee;
        let x = distance
            * (cos_deg(node) * cos_deg(along) - sin_deg(node) * sin_deg(along) * cos_deg(INCLINATION));
        let y = distance
            * (sin_deg(node) * cos_deg(along) + cos_deg(node) * sin_deg(along) * cos_deg(INCLINATION));
        let z = distance * sin_deg(along) * sin_deg(INCLINATION);
        let longitude = turn(atan2_deg(y, x));

        // what the sun pulls the moon aside
        let sun_mean = turn(356.0470 + 0.985_600_258_5 * days);
        let sun_longitude = turn(turn(282.9404 + 4.709_35e-5 * days) + sun_mean);
        let mean_longitude = turn(node + perigee + mean);
        let pull = Pull {
            mean,
            sun_mean,
            elongation: turn(mean_longitude - sun_longitude),
            latitude: turn(mean_longitude - node),
        };
        let longitude = turn(longitude + pull.longitude());
        let latitude = atan2_deg(z, (x * x + y * y).sqrt()) + pull.latitude();

        // the same from the equator
        let x = cos_deg(longitude) * cos_deg(latitude);
        let (across, up) = (sin_deg(longitude) * cos_deg(latitude), sin_deg(latitude));
        let y = across * cos_deg(obliquity) - up * sin_deg(obliquity);
        let z = across * sin_deg(obliquity) + up * cos_deg(obliquity);
        let sun_true = sun_longitude + 1.915 * sin_deg(sun_mean) + 0.020 * sin_deg(2.0 * sun_mean);
        Self {
            declination: atan2_deg(z, (x * x + y * y).sqrt()),
            right_ascension: turn(atan2_deg(y, x)),
            distance: distance + pull.distance(),
            elongation: turn(longitude - sun_true),
            latitude,
        }
    }
}

/// The angles the perturbations of the moon go by \[degrees\].
struct Pull {
    /// The mean anomaly of the moon.
    mean: f64,
    /// The mean anomaly of the sun.
    sun_mean: f64,
    /// The mean elongation.
    elongation: f64,
    /// The argument of latitude.
    latitude: f64,
}

impl Pull {
    fn longitude(&self) -> f64 {
        let Self {
            mean,
            sun_mean: sun,
            elongation: d,
            latitude: f,
        } = *self;
        let evection = -1.274 * sin_deg(mean - 2.0 * d);
        let variation = 0.658 * sin_deg(2.0 * d);
        let yearly = -0.186 * sin_deg(sun);
        let small = -0.059 * sin_deg(2.0 * mean - 2.0 * d) - 0.057 * sin_deg(mean - 2.0 * d + sun)
            + 0.053 * sin_deg(mean + 2.0 * d)
            + 0.046 * sin_deg(2.0 * d - sun)
            + 0.041 * sin_deg(mean - sun)
            - 0.035 * sin_deg(d)
            - 0.031 * sin_deg(mean + sun)
            - 0.015 * sin_deg(2.0 * f - 2.0 * d)
            + 0.011 * sin_deg(mean - 4.0 * d);
        evection + variation + yearly + small
    }

    fn latitude(&self) -> f64 {
        let Self {
            mean,
            elongation: d,
            latitude: f,
            ..
        } = *self;
        -0.173 * sin_deg(f - 2.0 * d)
            - 0.055 * sin_deg(mean - f - 2.0 * d)
            - 0.046 * sin_deg(mean + f - 2.0 * d)
            + 0.033 * sin_deg(f + 2.0 * d)
            + 0.017 * sin_deg(2.0 * mean + f)
    }

    /// Radii of the earth.
    fn distance(&self) -> f64 {
        -0.58 * cos_deg(self.mean - 2.0 * self.elongation) - 0.46 * cos_deg(2.0 * self.elongation)
    }
}

impl Moon {
    /// The moon at a moment, seen from a place, in air of a temperature \[degrees C\].
    pub fn at(clock: &Clock, observer: Observer, temperature: f32) -> Self {
        let orbit = Orbit::at(clock.orbital_days());
        let hour_angle = hour_angle(observer.sidereal(clock), orbit.right_ascension);
        let mut height = observer.height(hour_angle, orbit.declination);
        // it is close enough to be seen about a degree lower than from the centre of the earth
        height -= asin(1.0 / orbit.distance).to_degrees() * cos_deg(height);
        let height = refracted(height, temperature.into());

        let apart = cos_deg(orbit.latitude) * cos_deg(orbit.elongation);
        let phase_angle = (180.0 - acos(apart.clamp(-1.0, 1.0)).to_degrees()) as f32;
        // the phase law of the lunar magnitude (Allen 1976): the light falls much faster than the lit part of the disc shrinks
        let fourth = 4.0e-9 * phase_angle * phase_angle * phase_angle * phase_angle;
        let brightness = num::pow(10.0, -0.4 * (0.026 * phase_angle + fourth));
        // there is no model of its light: 15% of the sun's in its place, which is roughly how much of it the eye takes it for
        let light = irradiance(clock.year_day(), height) / FULL * f64::from(brightness) * 0.15;
        Self {
            height: height as f32,
            direction: observer.direction(hour_angle, orbit.declination, height),
            intensity: light as f32,
            brightness,
            illumination: 0.5 * (1.0 + num::cos(phase_angle.to_radians())),
            phase_angle,
            age: (orbit.elongation / 360.0) as f32 % 1.0 * 29.53,
            angular_radius: asin(0.2725 / orbit.distance.max(50.0)) as f32,
        }
    }
}
