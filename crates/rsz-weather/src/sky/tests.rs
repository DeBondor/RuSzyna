// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::clock::{Clock, Date};

const AIR: f32 = 10.0;

fn at(year: i32, month: u8, day: u8, hours: f64) -> Clock {
    Clock::new(Date::new(year, month, day).unwrap(), hours * 3600.0)
}

/// The highest the sun gets in a day, and the local time it does \[h\].
fn noon(month: u8, day: u8, observer: Observer) -> (f32, f64) {
    (0..24 * 60)
        .map(|minute| {
            let hours = f64::from(minute) / 60.0;
            (Sun::at(&at(2023, month, day, hours), observer, AIR).height, hours)
        })
        .fold((-90.0, 0.0), |best, one| if one.0 > best.0 { one } else { best })
}

#[test]
fn the_sun_stands_as_high_at_noon_as_the_calendar_says() {
    let here = Observer::default();
    // 90 less the latitude and the tilt of the axis; the refraction lifts it a little in the winter
    for (month, day, height) in [(6, 21, 61.44), (12, 22, 14.62), (3, 21, 38.2), (9, 23, 38.0)] {
        let (highest, _) = noon(month, day, here);
        assert!((highest - height).abs() < 0.3, "{day}.{month}.: {highest}");
    }
    // 19 degrees to the east are 16 minutes of the summer time before 13, with 2 minutes of the equation of time
    let (_, hours) = noon(6, 21, here);
    assert!((hours - 12.77).abs() < 0.05, "{hours}");
    // the sun is in the south then, and earlier further to the east
    let sun = Sun::at(&at(2023, 6, 21, hours), here, AIR);
    assert!(
        sun.direction.x.abs() < 0.02 && sun.direction.z < 0.0,
        "{}",
        sun.direction
    );
    assert!((sun.direction.length() - 1.0).abs() < 1e-5);
    assert!(
        noon(
            6,
            21,
            Observer {
                longitude: 23.0,
                ..here
            }
        )
        .1 < hours - 0.2
    );
}

#[test]
fn it_rises_in_the_east_and_sets_in_the_west() {
    let here = Observer::default();
    let morning = Sun::at(&at(2023, 3, 21, 7.0), here, AIR);
    let evening = Sun::at(&at(2023, 3, 21, 16.5), here, AIR);
    // x goes to the west
    assert!(morning.height > 0.0 && morning.direction.x < -0.9, "{morning:?}");
    assert!(evening.height > 0.0 && evening.direction.x > 0.9, "{evening:?}");
    let night = Sun::at(&at(2023, 3, 21, 0.0), here, AIR);
    assert!(night.height < -30.0 && night.intensity == 0.0, "{night:?}");
}

#[test]
fn the_moon_is_full_and_new_when_it_was() {
    let here = Observer::default();
    // the full moons and the new moons of 2023, in the local time
    for (month, day, hours) in [(1, 7, 0.1), (8, 31, 3.6), (12, 27, 1.5)] {
        let moon = Moon::at(&at(2023, month, day, hours), here, AIR);
        assert!(
            moon.illumination > 0.99 && moon.phase_angle < 12.0,
            "{day}.{month}.: {moon:?}"
        );
        assert!((moon.age - 14.77).abs() < 1.0, "{day}.{month}.: {moon:?}");
    }
    for (month, day, hours) in [(1, 21, 21.9), (6, 18, 6.6), (12, 13, 0.5)] {
        let moon = Moon::at(&at(2023, month, day, hours), here, AIR);
        assert!(
            moon.illumination < 0.01 && moon.phase_angle > 168.0,
            "{day}.{month}.: {moon:?}"
        );
        assert!(moon.age.min(29.53 - moon.age) < 1.0, "{day}.{month}.: {moon:?}");
    }
    // about half a degree wide
    let moon = Moon::at(&at(2023, 1, 7, 0.0), here, AIR);
    assert!((0.0042..0.0050).contains(&moon.angular_radius), "{moon:?}");
}

fn light(clock: &Clock, overcast: f32) -> (Light, Dome) {
    let (sun, moon) = (
        Sun::at(clock, Observer::default(), AIR),
        Moon::at(clock, Observer::default(), AIR),
    );
    let dome = Dome::new(sun.direction, sun.height, overcast);
    (Light::new(&sun, &moon, &dome, overcast, false), dome)
}

#[test]
fn a_day_is_light_and_a_night_is_dark() {
    let (day, sky) = light(&at(2023, 6, 21, 13.0), 0.0);
    assert!(
        !day.moonlit && day.level > 0.9 && day.key.min_element() > 0.5,
        "{day:?}"
    );
    // a clear sky is blue
    assert!(sky.mean.z > sky.mean.x, "{sky:?}");
    // a night with a new moon
    let (dark, _) = light(&at(2023, 1, 21, 23.0), 0.0);
    assert!(dark.level < 0.1, "{dark:?}");
    // clouds take the light away
    let (grey, _) = light(&at(2023, 6, 21, 13.0), 1.0);
    assert!(grey.key.length() < day.key.length(), "{grey:?}");
}

#[test]
fn a_full_moon_gives_the_light_of_a_night() {
    let clock = at(2023, 1, 7, 0.0);
    let (night, _) = light(&clock, 0.0);
    assert!(night.moonlit, "{night:?}");
    assert_eq!(
        night.direction,
        Moon::at(&clock, Observer::default(), AIR).direction
    );
    let (dark, _) = light(&at(2023, 1, 21, 23.0), 0.0);
    assert!(night.key.length() > dark.key.length(), "{night:?} {dark:?}");
}

#[test]
fn everything_is_a_number_everywhere() {
    for latitude in [-90.0, -52.0, 0.0, 52.0, 90.0] {
        for longitude in [-180.0, 19.0, 180.0] {
            for hours in 0..24 {
                let clock = at(2024, 2, 29, f64::from(hours));
                let observer = Observer { latitude, longitude };
                let (sun, moon) = (Sun::at(&clock, observer, AIR), Moon::at(&clock, observer, AIR));
                assert!((sun.direction.length() - 1.0).abs() < 1e-4, "{sun:?}");
                assert!((moon.direction.length() - 1.0).abs() < 1e-4, "{moon:?}");
                let dome = Dome::new(sun.direction, sun.height, 0.5);
                let light = Light::new(&sun, &moon, &dome, 0.5, true);
                assert!(dome.mean.is_finite() && dome.horizon.is_finite(), "{dome:?}");
                assert!(light.key.is_finite() && light.ambient.is_finite() && light.fog.is_finite());
                assert!((0.0..=1.3).contains(&light.level), "{light:?}");
            }
        }
    }
}
