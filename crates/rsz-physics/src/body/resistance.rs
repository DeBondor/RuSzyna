// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/body.cpp (FrictionForce, SnowForce, WeatherDragForce, UpdateBrakeWeather)
//! What holds a rolling vehicle back, and what the weather does to it.

use rsz_dynamics::weather::{BrakeState, BrakeWeather, aerodynamic_force};

use crate::settings::Settings;
use crate::state::VehicleState;
use crate::types::sign;

/// The resistance of the bearings, the rails and the calm air \[N\], without a direction (`FrictionForce`).
pub fn friction_force(state: &VehicleState) -> f64 {
    let (velocity, mass) = (state.body.velocity, &state.body.mass);
    let square = mass.friction_square * velocity * velocity;
    if velocity.abs() > 0.01 {
        square + mass.friction_moving
    } else {
        square + mass.friction_standing
    }
}

/// The resistance of the snow on the track \[N\], without a direction (`SnowForce`).
pub fn snow_force(state: &VehicleState) -> f64 {
    // the heads of the rails stand over the snow lying beside the sleepers; the snow is pushed aside over the width of the
    // front of a vehicle, and the flanges cut through the snow between the rails \[m\]
    const RAIL_HEAD: f64 = 0.17;
    const WIDTH: f64 = 3.0;
    const FLANGES: f64 = 0.15;
    let track = &state.body.track;
    if track.snow <= 0.0 {
        return 0.0;
    }
    let over = (track.snow - RAIL_HEAD).max(0.0);
    let between = track.snow.min(RAIL_HEAD);
    // the snow set moving at the speed of the vehicle, and what it takes to break it up and press it when it hardly moves
    let moving = state.body.velocity * state.body.velocity + 10.0;
    track.snow_density * (WIDTH * over + FLANGES * between) * moving
}

/// What the wind and the density of the air add to the drag \[N\], along the axis of the vehicle (`WeatherDragForce`).
pub fn weather_drag_force(state: &VehicleState, settings: &Settings) -> f64 {
    let weather = &settings.weather;
    let (drag, velocity) = (state.body.mass.drag, state.body.velocity);
    if !weather.enabled || drag <= 0.0 {
        return 0.0;
    }
    let around = &state.body.weather;
    let (along, across) = if weather.wind {
        (around.wind_along, around.wind_across)
    } else {
        (0.0, 0.0)
    };
    let density = if weather.air_density {
        around.air_density
    } else {
        1.0
    };
    if along == 0.0 && across == 0.0 && density == 1.0 {
        return 0.0;
    }
    // the drag of the weather, less the one of the calm air friction_force() has already
    aerodynamic_force(
        drag,
        velocity,
        along,
        across,
        density,
        f64::from(weather.wind_yaw),
    ) + sign(velocity) * drag * velocity * velocity
}

/// The water, the snow and the ice on the shoes, and what is left of their friction (`UpdateBrakeWeather`).
pub fn update_brake_weather(state: &mut VehicleState, settings: &Settings, dt: f64) {
    let weather = &settings.weather;
    let brakes = &mut state.air.brakes;
    if !weather.enabled || !weather.brakes {
        state.body.brake_weather = BrakeState::default();
        brakes.distributor.base_mut().weather_factor = 1.0;
        return;
    }
    let body = &mut state.body;
    // the heat of the braking of the previous step dries and thaws the shoes
    let around = BrakeWeather {
        rain: body.weather.rain,
        snow: body.weather.snow,
        temperature: body.weather.temperature,
    };
    let power = (body.forces.braking * body.velocity).abs();
    body.brake_weather
        .update(&around, body.velocity, power, body.mass.total, dt);
    let material = super::braking::weather_material(brakes.distributor.base().friction.material());
    brakes.distributor.base_mut().weather_factor = body.brake_weather.friction_factor(weather, material);
}
