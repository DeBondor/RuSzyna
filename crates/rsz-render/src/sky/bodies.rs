// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/sun.cpp, environment/moon.cpp
//! Where the sun and the moon stand, by the time and the place, and how much light they give.
//!
//! Directions are in the frame of the world: `x` to the west, `y` up, `z` to the north.

use glam::{Mat3, Vec3};

/// A moment, in universal time. The hours may be under 0 or over 24, for a day which is another one in Greenwich.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    /// Year.
    pub year: i32,
    /// Month, 1 to 12.
    pub month: i32,
    /// Day of the month, from 1.
    pub day: i32,
    /// Hours since midnight in universal time (Poland: the clock less 1 h in the winter, less 2 h in the summer).
    pub hours: f64,
}

impl Moment {
    /// Days since the epoch of the orbital elements (Schlyter's day number).
    fn day_number(self) -> f64 {
        let (year, month, day) = (i64::from(self.year), i64::from(self.month), i64::from(self.day));
        let whole = 367 * year - 7 * (year + (month + 9) / 12) / 4 + 275 * month / 9 + day - 730_530;
        whole as f64 + self.hours / 24.0
    }

    /// The day of the year, from 1.
    pub fn year_day(self) -> f64 {
        let leap = (self.year % 4 == 0 && self.year % 100 != 0) || self.year % 400 == 0;
        let before = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
        let index = (self.month.clamp(1, 12) - 1) as usize;
        let extra = i32::from(leap && self.month > 2);
        f64::from(before.get(index).copied().unwrap_or(0) + extra + self.day)
    }

    /// Greenwich mean sidereal time, degrees.
    fn sidereal(self) -> f64 {
        (6.599_160_4 + 0.065_709_824_2 * self.day_number() + self.hours).rem_euclid(24.0) * 15.0
    }
}

/// A place on the earth, in degrees, east and north positive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Degrees east.
    pub longitude: f64,
    /// Degrees north.
    pub latitude: f64,
}

impl Default for Place {
    /// About the middle of Poland, as in MaSzyna.
    fn default() -> Self {
        Self {
            longitude: 19.0,
            latitude: 52.0,
        }
    }
}

/// The sun as seen from a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sun {
    /// Towards the sun, where it is seen: lifted by the refraction.
    pub direction: Vec3,
    /// Degrees over the horizon, with the refraction.
    pub elevation: f32,
    /// Strength of its light on level ground, about 1 with the sun overhead.
    pub intensity: f32,
}

/// The moon as seen from a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moon {
    /// Towards the moon.
    pub direction: Vec3,
    /// Degrees over the horizon, with the refraction.
    pub elevation: f32,
    /// Its brightness against the full moon. A quarter moon gives about a tenth.
    pub brightness: f32,
    /// Lit part of the disc, 0 at the new moon, 1 at the full.
    pub illumination: f32,
    /// Radius of the disc, radians.
    pub angular_radius: f32,
    /// Strength of its light on level ground, against [`Sun::intensity`].
    pub intensity: f32,
}

/// The sky of a place at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bodies {
    /// The sun.
    pub sun: Sun,
    /// The moon.
    pub moon: Moon,
    /// Turns directions of the equatorial frame (x to the vernal equinox, z to the pole) to the frame of the world.
    pub equatorial: Mat3,
}

impl Bodies {
    /// The bodies over `place` at `moment`, with the air of `temperature` degrees Celsius bending the light.
    pub fn at(moment: Moment, place: Place, temperature: f64) -> Self {
        let sidereal = moment.sidereal() + place.longitude;
        let (sin_t, cos_t) = sidereal.to_radians().sin_cos();
        let (sin_l, cos_l) = place.latitude.to_radians().sin_cos();
        let axis = |x: f64, y: f64, z: f64| Vec3::new(x as f32, y as f32, z as f32);
        Self {
            sun: sun(moment, place, sidereal, temperature),
            moon: moon(moment, place, sidereal, temperature),
            equatorial: Mat3::from_cols(
                axis(sin_t, cos_l * cos_t, -sin_l * cos_t),
                axis(-cos_t, cos_l * sin_t, -sin_l * sin_t),
                axis(0.0, sin_l, cos_l),
            ),
        }
    }

    /// The same over a world whose `z` isn't the north: that lies so many radians from it towards `x`.
    pub(crate) fn turned(mut self, north: f32) -> Self {
        let turn = Mat3::from_rotation_y(north);
        self.sun.direction = turn * self.sun.direction;
        self.moon.direction = turn * self.moon.direction;
        self.equatorial = turn * self.equatorial;
        self
    }
}

/// Mean anomaly and mean longitude of the sun, degrees.
fn sun_means(day: f64) -> (f64, f64, f64) {
    let perihelion = 282.9404 + 4.709_35e-5 * day;
    let anomaly = (356.0470 + 0.985_600_258_5 * day).rem_euclid(360.0);
    (anomaly, perihelion, (perihelion + anomaly).rem_euclid(360.0))
}

fn sun(moment: Moment, place: Place, sidereal: f64, temperature: f64) -> Sun {
    let day = moment.day_number();
    let (anomaly, perihelion, _) = sun_means(day);
    let e = 0.016_709 - 1.151e-9 * day;
    let m = anomaly.to_radians();
    let eccentric = m + e * m.sin() * (1.0 + e * m.cos());
    let x = eccentric.cos() - e;
    let y = eccentric.sin() * (1.0 - e * e).sqrt();
    let longitude = (y.atan2(x).to_degrees() + perihelion).to_radians();
    let tilt = (23.4393 - 3.563e-7 * day).to_radians();
    let declination = (tilt.sin() * longitude.sin()).asin();
    let ascension = (tilt.cos() * longitude.sin()).atan2(longitude.cos());
    let hour_angle = sidereal.to_radians() - ascension;
    let elevation = refracted(
        true_elevation(hour_angle, declination, place.latitude),
        temperature,
    );
    Sun {
        direction: horizontal(hour_angle, declination, place.latitude, elevation),
        elevation: elevation as f32,
        intensity: irradiance(moment, elevation) as f32,
    }
}

fn moon(moment: Moment, place: Place, sidereal: f64, temperature: f64) -> Moon {
    let day = moment.day_number();
    let tilt = (23.4393 - 3.563e-7 * day).to_radians();
    let node = (125.1228 - 0.052_953_808_3 * day).rem_euclid(360.0);
    let inclination = 5.1454_f64.to_radians();
    let perigee = (318.0634 + 0.164_357_322_3 * day).rem_euclid(360.0);
    let anomaly = (115.3654 + 13.064_992_950_9 * day).rem_euclid(360.0);
    let e = 0.0549;
    // Kepler's equation by Newton's method: a few steps are enough for so round an orbit
    let m = anomaly.to_radians();
    let mut eccentric = m + e * m.sin() * (1.0 + e * m.cos());
    for _ in 0..4 {
        eccentric -= (eccentric - e * eccentric.sin() - m) / (1.0 - e * eccentric.cos());
    }
    let x = 60.2666 * (eccentric.cos() - e);
    let y = 60.2666 * eccentric.sin() * (1.0 - e * e).sqrt();
    let radius = x.hypot(y);
    let along = y.atan2(x) + perigee.to_radians();
    let (sin_n, cos_n) = node.to_radians().sin_cos();
    let ecliptic_x = radius * (cos_n * along.cos() - sin_n * along.sin() * inclination.cos());
    let ecliptic_y = radius * (sin_n * along.cos() + cos_n * along.sin() * inclination.cos());
    let ecliptic_z = radius * along.sin() * inclination.sin();

    // what the sun does to the orbit of the moon, up to about two degrees together
    let (sun_anomaly, _, sun_longitude) = sun_means(day);
    let mean_longitude = node + perigee + anomaly;
    let elongation = mean_longitude - sun_longitude;
    let latitude_argument = mean_longitude - node;
    let sin = |degrees: f64| degrees.to_radians().sin();
    let cos = |degrees: f64| degrees.to_radians().cos();
    let longitude = ecliptic_y.atan2(ecliptic_x).to_degrees() - 1.274 * sin(anomaly - 2.0 * elongation)
        + 0.658 * sin(2.0 * elongation)
        - 0.186 * sin(sun_anomaly)
        - 0.059 * sin(2.0 * anomaly - 2.0 * elongation)
        - 0.057 * sin(anomaly - 2.0 * elongation + sun_anomaly)
        + 0.053 * sin(anomaly + 2.0 * elongation)
        + 0.046 * sin(2.0 * elongation - sun_anomaly)
        + 0.041 * sin(anomaly - sun_anomaly)
        - 0.035 * sin(elongation)
        - 0.031 * sin(anomaly + sun_anomaly)
        - 0.015 * sin(2.0 * latitude_argument - 2.0 * elongation)
        + 0.011 * sin(anomaly - 4.0 * elongation);
    let latitude = ecliptic_z.atan2(ecliptic_x.hypot(ecliptic_y)).to_degrees()
        - 0.173 * sin(latitude_argument - 2.0 * elongation)
        - 0.055 * sin(anomaly - latitude_argument - 2.0 * elongation)
        - 0.046 * sin(anomaly + latitude_argument - 2.0 * elongation)
        + 0.033 * sin(latitude_argument + 2.0 * elongation)
        + 0.017 * sin(2.0 * anomaly + latitude_argument);
    let distance = radius - 0.58 * cos(anomaly - 2.0 * elongation) - 0.46 * cos(2.0 * elongation);

    let equatorial_x = cos(longitude) * cos(latitude);
    let flat_y = sin(longitude) * cos(latitude);
    let equatorial_y = flat_y * tilt.cos() - sin(latitude) * tilt.sin();
    let equatorial_z = flat_y * tilt.sin() + sin(latitude) * tilt.cos();
    let declination = equatorial_z.atan2(equatorial_x.hypot(equatorial_y));
    let ascension = equatorial_y.atan2(equatorial_x);

    // the phase, from the angle between the moon and the sun
    let sun_true = sun_longitude + 1.915 * sin(sun_anomaly) + 0.020 * sin(2.0 * sun_anomaly);
    let apart = (cos(latitude) * cos(longitude - sun_true)).clamp(-1.0, 1.0);
    let phase_angle = 180.0 - apart.acos().to_degrees();
    let brightness = 10_f64.powf(-0.4 * (0.026 * phase_angle + 4.0e-9 * phase_angle.powi(4)));

    let hour_angle = sidereal.to_radians() - ascension;
    let geocentric = true_elevation(hour_angle, declination, place.latitude);
    // the moon is near enough to be seen about a degree lower than from the centre of the earth
    let parallax = (1.0 / distance.max(50.0)).asin().to_degrees() * geocentric.to_radians().cos();
    let elevation = refracted(geocentric - parallax, temperature);
    Moon {
        direction: horizontal(hour_angle, declination, place.latitude, elevation),
        elevation: elevation as f32,
        brightness: brightness as f32,
        illumination: (0.5 * (1.0 + phase_angle.to_radians().cos())) as f32,
        angular_radius: (0.2725 / distance.max(50.0)).asin() as f32,
        // the light of the sun at that height, of which a full moon gives this share, more than a real one does
        intensity: (irradiance(moment, elevation) * brightness * 0.15) as f32,
    }
}

/// Degrees over the horizon without the air. `hour_angle` and `declination` in radians, `latitude` in degrees.
fn true_elevation(hour_angle: f64, declination: f64, latitude: f64) -> f64 {
    let latitude = latitude.to_radians();
    let sine = declination.sin() * latitude.sin() + declination.cos() * latitude.cos() * hour_angle.cos();
    sine.clamp(-1.0, 1.0).asin().to_degrees()
}

/// Towards a body of the given hour angle and declination, at the given refracted elevation.
fn horizontal(hour_angle: f64, declination: f64, latitude: f64, elevation: f64) -> Vec3 {
    let latitude = latitude.to_radians();
    let west = declination.cos() * hour_angle.sin();
    let north = latitude.cos() * declination.sin() - latitude.sin() * declination.cos() * hour_angle.cos();
    let flat = west.hypot(north);
    if flat < 1e-9 {
        return if elevation >= 0.0 { Vec3::Y } else { Vec3::NEG_Y };
    }
    let (sine, cosine) = elevation.to_radians().sin_cos();
    Vec3::new(
        (west * cosine / flat) as f32,
        sine as f32,
        (north * cosine / flat) as f32,
    )
    .normalize()
}

/// The elevation as seen through the air, degrees.
fn refracted(elevation: f64, temperature: f64) -> f64 {
    let seconds = if elevation > 85.0 {
        0.0
    } else {
        let tangent = elevation.to_radians().tan();
        if elevation >= 5.0 {
            58.1 / tangent - 0.07 / tangent.powi(3) + 0.000_086 / tangent.powi(5)
        } else if elevation >= -0.575 {
            1735.0 + elevation * (-518.2 + elevation * (103.4 + elevation * (-12.79 + elevation * 0.711)))
        } else {
            -20.774 / tangent
        }
    };
    elevation + seconds * 283.0 / (273.0 + temperature.max(-100.0)) / 3600.0
}

/// Light of the sun on level ground outside of the air, against 1399 W/m2.
fn irradiance(moment: Moment, elevation: f64) -> f64 {
    let day = ((moment.year_day() - 1.0) * 360.0 / 365.0).to_radians();
    let distance = 1.000_110
        + 0.034_221 * day.cos()
        + 0.001_280 * day.sin()
        + 0.000_719 * (2.0 * day).cos()
        + 0.000_077 * (2.0 * day).sin();
    (1367.0 * distance * elevation.to_radians().sin() / 1399.0).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WARSAW: Place = Place {
        longitude: 21.0,
        latitude: 52.23,
    };

    fn at(year: i32, month: i32, day: i32, hours: f64) -> Bodies {
        Bodies::at(
            Moment {
                year,
                month,
                day,
                hours,
            },
            WARSAW,
            15.0,
        )
    }

    #[test]
    fn the_sun_of_midsummer_noon_stands_in_the_south_at_61_degrees() {
        // culmination over 21 E is at about 10:38 UT
        let sun = at(2024, 6, 21, 10.63).sun;
        assert!((sun.elevation - 61.2).abs() < 0.3, "{}", sun.elevation);
        assert!(
            sun.direction.z < 0.0 && sun.direction.x.abs() < 0.02,
            "{}",
            sun.direction
        );
        assert!((sun.direction.length() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn the_sun_rises_in_the_east_and_sets_in_the_west() {
        // equinox: sunrise at 4:39 UT, sunset at 16:48 UT
        let morning = at(2024, 3, 20, 4.68).sun;
        let evening = at(2024, 3, 20, 16.77).sun;
        assert!(morning.elevation.abs() < 0.8, "{}", morning.elevation);
        assert!(evening.elevation.abs() < 0.8, "{}", evening.elevation);
        assert!(
            morning.direction.x < -0.99,
            "x points to the west: {}",
            morning.direction
        );
        assert!(evening.direction.x > 0.99, "{}", evening.direction);
    }

    #[test]
    fn full_and_new_moons_of_2024_have_their_phases() {
        // full moon 25 January 2024 17:54 UT, new moon 8 April 2024 18:21 UT (a total solar eclipse)
        let full = at(2024, 1, 25, 17.9);
        assert!(full.moon.illumination > 0.995, "{}", full.moon.illumination);
        assert!(full.moon.brightness > 0.85, "{}", full.moon.brightness);
        let new = at(2024, 4, 8, 18.35);
        assert!(new.moon.illumination < 0.002, "{}", new.moon.illumination);
        let apart = new
            .moon
            .direction
            .dot(new.sun.direction)
            .clamp(-1.0, 1.0)
            .acos()
            .to_degrees();
        assert!(apart < 2.0, "the moon is by the sun in an eclipse: {apart}");
    }

    #[test]
    fn the_pole_of_the_stars_stands_as_high_as_the_latitude() {
        let bodies = at(2024, 9, 1, 21.0);
        let pole = bodies.equatorial * Vec3::Z;
        assert!((pole.y.asin().to_degrees() - 52.23).abs() < 0.01);
        assert!(pole.z > 0.0 && pole.x.abs() < 1e-6, "the pole is in the north");
        assert!(
            (bodies.equatorial.determinant() + 1.0).abs() < 1e-5
                || (bodies.equatorial.determinant() - 1.0).abs() < 1e-5
        );
    }

    #[test]
    fn the_sun_among_the_stars_is_where_the_sun_stands() {
        // on 21 March the sun is at the vernal equinox, the x axis of the equatorial frame
        let bodies = at(2024, 3, 20, 10.0);
        let equinox = bodies.equatorial * Vec3::X;
        assert!(
            equinox.dot(bodies.sun.direction) > 0.9998,
            "{equinox} {}",
            bodies.sun.direction
        );
    }

    #[test]
    fn day_of_the_year() {
        let day = |year, month, day| {
            Moment {
                year,
                month,
                day,
                hours: 0.0,
            }
            .year_day()
        };
        assert_eq!(day(2024, 1, 1), 1.0);
        assert_eq!(day(2024, 12, 31), 366.0);
        assert_eq!(day(2023, 12, 31), 365.0);
    }

    /// Where the `z` of the world points a bit to the west of the north, all of the sky is turned the other way.
    #[test]
    fn the_sky_turns_to_the_north_of_the_globe() {
        let moment = Moment {
            year: 2024,
            month: 6,
            day: 21,
            hours: 10.7,
        };
        let plain = Bodies::at(moment, Place::default(), 15.0);
        // the north lies towards -x now
        let turned = plain.turned(-0.1);
        let azimuth = |way: Vec3| way.x.atan2(way.z);
        for (before, after) in [
            (plain.sun.direction, turned.sun.direction),
            (plain.moon.direction, turned.moon.direction),
            (plain.equatorial.z_axis, turned.equatorial.z_axis),
        ] {
            assert!((before.y - after.y).abs() < 1e-6, "as high as before");
            let way = (azimuth(after) - azimuth(before)).rem_euclid(std::f32::consts::TAU);
            assert!((way - (std::f32::consts::TAU - 0.1)).abs() < 1e-4, "{way}");
        }
        assert_eq!(plain.sun.intensity, turned.sun.intensity);
    }
}
