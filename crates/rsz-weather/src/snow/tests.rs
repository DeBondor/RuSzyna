// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_snowcover.cpp, tests/unit/test_weatherphysics.cpp
use super::*;
use crate::num::testing::{approx, approx_eps};
use crate::psychrometry::wet_bulb;

/// Hours of the weather given, in steps of a minute.
fn run(snow: &mut SnowCover, weather: &SurfaceWeather, hours: f64) {
    for _ in 0..(hours * 60.0) as u32 {
        snow.step(60.0, weather);
    }
}

fn after(weather: &SurfaceWeather, hours: f64) -> SnowCover {
    let mut snow = SnowCover::default();
    run(&mut snow, weather, hours);
    snow
}

fn air(temperature: f32) -> SurfaceWeather {
    let humidity = SurfaceWeather::default().humidity;
    SurfaceWeather {
        temperature,
        wet_bulb: wet_bulb(temperature, humidity),
        ..SurfaceWeather::default()
    }
}

fn frost(snowfall: f32, x: f32, z: f32) -> SurfaceWeather {
    SurfaceWeather {
        snowfall,
        wind: Vec2::new(x, z),
        ..air(-5.0)
    }
}

fn lying(depth: f32, drift: f32, x: f32, z: f32, fresh: f32) -> SnowCover {
    let mut snow = SnowCover::default();
    snow.set(depth, drift, Vec2::new(x, z), fresh, -1.0);
    snow
}

#[test]
fn an_hour_of_the_heaviest_snowfall_of_a_frost_lays_some_7_cm() {
    let snow = after(&frost(1.0, 0.0, 0.0), 1.0);
    assert!((0.05..0.08).contains(&snow.depth), "{}", snow.depth);
    assert!(snow.fresh > 0.9 && snow.falling > 0.9);
    // in a calm nothing is worked into drifts, nothing is stuck to the faces turned to the wind
    assert!(snow.drift < 0.01 && snow.plaster < 0.01);
}

#[test]
fn a_strong_wind_works_the_loose_snow_into_drifts_and_a_light_one_does_not() {
    let mut light = lying(0.3, 0.0, 0.0, 3.0, 1.0);
    run(&mut light, &frost(0.0, 3.0, 0.0), 3.0);
    assert!(light.drift < 0.01 && light.blowing < 0.05);

    let mut strong = lying(0.3, 0.0, 0.0, 3.0, 1.0);
    run(&mut strong, &frost(0.0, 12.0, 0.0), 3.0);
    assert!(strong.drift > 0.3 && strong.blowing > 0.2, "{strong:?}");
    assert!(strong.drift_wind.normalize().x > 0.9);
    // the snow carried packs, less of it is loose
    assert!(strong.fresh < 1.0);
}

#[test]
fn new_snow_falling_in_a_calm_evens_the_drifts_out() {
    let mut snow = lying(0.1, 0.8, 10.0, 0.0, 0.2);
    run(&mut snow, &frost(1.0, 0.0, 0.0), 2.0);
    assert!(snow.drift < 0.4);
}

#[test]
fn a_thaw_melts_the_snow_and_wets_it_and_a_frost_lets_it_be() {
    let mut thaw = lying(0.2, 0.0, 0.0, 1.0, 0.0);
    run(&mut thaw, &air(5.0), 24.0);
    assert!(
        (0.05..0.2).contains(&thaw.depth) && thaw.wetness > 0.9,
        "{thaw:?}"
    );

    let mut cold = lying(0.2, 0.0, 0.0, 1.0, 0.0);
    run(&mut cold, &frost(0.0, 0.0, 0.0), 24.0);
    approx_eps(cold.depth.into(), 0.2, 0.01);
    assert!(cold.wetness < 0.01);
}

#[test]
fn wet_snow_in_a_wind_sticks_to_the_faces_turned_to_it() {
    let weather = SurfaceWeather {
        temperature: 0.3,
        humidity: 0.98,
        wet_bulb: wet_bulb(0.3, 0.98),
        snowfall: 0.8,
        wind: Vec2::new(0.0, 10.0),
        ..SurfaceWeather::default()
    };
    let snow = after(&weather, 2.0);
    assert!(snow.plaster > 0.5 && snow.plaster_wind.normalize().y > 0.9);
}

#[test]
fn freezing_rain_glazes_the_wires_and_a_thaw_takes_the_ice_off() {
    let mut snow = after(
        &SurfaceWeather {
            rainfall: 1.0,
            ..air(-2.0)
        },
        3.0,
    );
    // about 1.3 mm an hour, less what sublimates
    assert!(
        (0.003..0.005).contains(&snow.wire_ice_total()),
        "{}",
        snow.wire_ice_total()
    );
    approx(snow.wire_ice_density(), 900.0);
    assert!(snow.wire_ice_for_contact().glaze > 0.003);
    run(&mut snow, &air(4.0), 2.0);
    assert_eq!(snow.wire_ice_total(), 0.0);
}

#[test]
fn the_time_of_the_snow_can_go_faster_than_the_simulation() {
    let slow = after(&frost(1.0, 0.0, 0.0), 1.0);
    let mut fast = SnowCover {
        time_scale: 60.0,
        ..SnowCover::default()
    };
    fast.step(60.0, &frost(1.0, 0.0, 0.0));
    approx_eps(fast.depth.into(), slow.depth.into(), 0.02);
    fast.set(0.5, 0.7, Vec2::new(5.0, 0.0), 0.4, -1.0);
    approx(fast.depth, 0.5);
    approx(fast.drift, 0.7);
}

#[test]
fn dry_air_takes_the_snow_off_the_windward_faces_sooner_than_moist_air() {
    let sticking = SurfaceWeather {
        temperature: -0.5,
        wet_bulb: -0.5,
        snowfall: 0.8,
        wind: Vec2::new(0.0, 10.0),
        ..SurfaceWeather::default()
    };
    let left = |humidity| {
        let mut snow = after(&sticking, 2.0);
        run(
            &mut snow,
            &SurfaceWeather {
                humidity,
                ..frost(0.0, 0.0, 6.0)
            },
            12.0,
        );
        snow.plaster
    };
    assert!(left(0.4) < left(0.98) * 0.8);
}

#[test]
fn a_cleared_place_gets_what_falls_and_what_the_wind_carries() {
    let calm = after(&frost(1.0, 0.0, 0.0), 1.0);
    // in a calm the snow brought is what fell: as deep as on the open ground
    approx_eps(calm.brought, calm.depth.into(), 0.02);

    let mut windy = lying(0.2, 0.0, 0.0, 0.0, 1.0);
    run(&mut windy, &frost(0.0, 0.0, 14.0), 1.0);
    // no snowfall, a strong wind: the loose snow around is carried into the place, some 10 to 30 cm an hour
    assert!((0.1..0.31).contains(&windy.brought), "{}", windy.brought);
}

fn fog(temperature: f32, wind: f32, hours: f64) -> SnowCover {
    let weather = SurfaceWeather {
        temperature,
        humidity: 1.0,
        wet_bulb: temperature,
        fog: 1.0,
        wind: Vec2::new(wind, 0.0),
        ..SurfaceWeather::default()
    };
    after(&weather, hours)
}

#[test]
fn a_freezing_fog_lays_hard_rime_in_a_wind_and_the_soft_one_in_a_calm() {
    let windy = fog(-5.0, 6.0, 8.0);
    let calm = fog(-5.0, 0.5, 6.0);
    assert!(windy.wire_ice_of(IceKind::RimeHard) > 0.001);
    assert!(windy.wire_ice_of(IceKind::RimeHard) > windy.wire_ice_of(IceKind::RimeSoft) * 3.0);
    assert!(calm.wire_ice_of(IceKind::RimeSoft) > 0.0005);
    assert_eq!(calm.wire_ice_of(IceKind::RimeHard), 0.0);
    assert_eq!(calm.wire_ice_of(IceKind::Glaze), 0.0);
    // the soft rime is light, the hard rime denser
    assert!(calm.wire_ice_density() < 200.0 && windy.wire_ice_density() > 300.0);
}

#[test]
fn a_kind_of_ice_left_out_does_not_grow() {
    let mut snow = SnowCover {
        wire_ice_kinds: [false, true, true, true],
        ..SnowCover::default()
    };
    run(
        &mut snow,
        &SurfaceWeather {
            rainfall: 1.0,
            ..air(-2.0)
        },
        3.0,
    );
    assert_eq!(snow.wire_ice_total(), 0.0);
}
