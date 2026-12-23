// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_weatherphysics.cpp
use rsz_dynamics::weather::{Settings, adhesion_factor};

use super::*;
use crate::num::testing::approx_eps;

/// Hours of the weather given, in steps of a minute, in the day.
fn run(rails: &mut RailSurface, weather: &SurfaceWeather, hours: f64, leaves: f32) {
    for _ in 0..(hours * 60.0) as u32 {
        rails.step(60.0, weather, 1.0, leaves);
    }
}

fn dry(temperature: f32) -> SurfaceWeather {
    SurfaceWeather {
        temperature,
        humidity: 0.6,
        ..SurfaceWeather::default()
    }
}

fn rain(rainfall: f32, temperature: f32) -> SurfaceWeather {
    SurfaceWeather {
        rainfall,
        humidity: 0.95,
        ..dry(temperature)
    }
}

fn adhesion(rails: &RailSurface) -> f64 {
    adhesion_factor(&Settings::default(), &rails.state, 0.0, None)
}

#[test]
fn the_first_drizzle_on_the_dirt_is_worse_than_the_rail_washed_by_a_downpour() {
    let mut rails = RailSurface::default();
    run(&mut rails, &dry(15.0), 48.0, 0.0);
    assert!(rails.state.dirt > 0.8 && rails.state.water < 0.01);
    // ten minutes of a drizzle wet the dirt without washing it off
    run(&mut rails, &rain(0.15, 10.0), 10.0 / 60.0, 0.0);
    let drizzle = adhesion(&rails);
    // an hour of a heavy rain washes it off
    run(&mut rails, &rain(1.0, 10.0), 1.0, 0.0);
    let washed = adhesion(&rails);
    assert!(rails.state.dirt < 0.1);
    assert!(drizzle < washed && drizzle < 0.55, "{drizzle} {washed}");
    approx_eps(washed, Settings::default().wet.into(), 0.05);
}

#[test]
fn a_wet_rail_dries_after_the_rain_and_freezes_in_a_frost() {
    let mut rails = RailSurface::default();
    run(&mut rails, &rain(1.0, 10.0), 1.0, 0.0);
    assert!(rails.state.water > 0.9);
    run(&mut rails, &dry(15.0), 2.0, 0.0);
    assert!(rails.state.water < 0.05);

    let mut frozen = RailSurface::default();
    run(&mut frozen, &rain(1.0, 2.0), 1.0, 0.0);
    run(&mut frozen, &dry(-6.0), 2.0, 0.0);
    assert!(frozen.state.water < 0.05 && frozen.state.ice > 0.8);
    assert!(adhesion(&frozen) < 0.35);
}

#[test]
fn a_freezing_rain_glazes_the_rail_and_the_thaw_takes_the_ice_away() {
    let mut rails = RailSurface::default();
    run(&mut rails, &rain(0.5, -2.0), 0.5, 0.0);
    assert!(rails.state.ice > 0.9);
    run(&mut rails, &rain(0.5, 6.0), 1.0, 0.0);
    assert!(rails.state.ice < 0.05);
}

#[test]
fn the_leaves_fall_in_the_autumn_only() {
    assert_eq!(leaf_season(200), 0.0);
    assert_eq!(leaf_season(300), 1.0);
    assert_eq!(leaf_season(360), 0.0);
    let mut rails = RailSurface::default();
    run(&mut rails, &dry(15.0), 24.0, leaf_season(300));
    assert!(rails.state.leaves > 0.9);
}

#[test]
fn settling_brings_the_rails_to_what_a_day_of_the_weather_makes() {
    let mut settled = RailSurface::default();
    settled.settle(&rain(0.6, 8.0), 1.0, 0.0);
    let mut lived = RailSurface::default();
    run(&mut lived, &rain(0.6, 8.0), 24.0, 0.0);
    approx_eps(settled.state.water.into(), lived.state.water.into(), 1e-3);
    approx_eps(settled.state.dirt.into(), lived.state.dirt.into(), 1e-3);
}

#[test]
fn the_sun_dries_what_the_night_wets() {
    assert_eq!(daylight(-6.0), 0.0);
    assert_eq!(daylight(10.0), 1.0);
    // a calm saturated night above zero lays the dew
    let night = SurfaceWeather {
        temperature: 8.0,
        humidity: 1.0,
        ..SurfaceWeather::default()
    };
    let mut rails = RailSurface::default();
    rails.settle(&night, 0.0, 0.0);
    assert!(rails.state.water > 0.2);
}
