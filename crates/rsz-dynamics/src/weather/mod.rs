// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/weatherphysics.cpp
//! The weather in the physics of the vehicles: what lies on the heads of the rails and how it takes the adhesion away, the
//! water and the ice on the brakes, the wind and the density of the air in the drag, the ice on the wires breaking the
//! contact of the pantographs.
//!
//! The functions only work things out: the state of the rails in the open is kept by the weather, and each track keeps when
//! the wheels went over it last. The numbers are of the usual measurements of the adhesion of the wheel and the rail (dry
//! about 0.3, wet 0.2, the first drizzle on a dirty rail and the frost 0.1, the crushed wet leaves 0.05 and less) and of the
//! brake blocks (the cast iron and the composites losing a part of the friction when wet, the blocks and the discs iced by
//! the snow in the running gear), as shares of the dry rail and the dry block.

mod settings;

pub use settings::{NUMBERS, Number, SWITCHES, Settings, Switch};

use crate::num::{clamp, max, min};
use rsz_core::math;
use serde::{Deserialize, Serialize};

/// The heat the brakes of a vehicle take to dry, J a kg of the vehicle.
const DRYING_HEAT: f64 = 40.0;
/// And to thaw.
const THAWING_HEAT: f64 = 120.0;

fn smoothstep(edge0: f64, edge1: f64, value: f64) -> f64 {
    let t = clamp((value - edge0) / (edge1 - edge0), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// A share moved towards the target over a time constant in a step of `dt`, both in seconds.
fn approach(value: f64, target: f64, dt: f64, time: f64) -> f64 {
    value + (target - value) * (1.0 - math::exp(-dt / max(time, 1e-3)))
}

/// What lies on the head of a rail in the open, 0..1 each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Railhead {
    pub water: f32,
    /// Of a dry spell: rust, oil, the dust of the brakes.
    pub dirt: f32,
    /// Glaze, frost.
    pub ice: f32,
    /// Crushed on it.
    pub leaves: f32,
}

/// The adhesion of a rail, a share of the dry clean one: `rail` what lies on it in the open (nothing in a tunnel), `snow` the
/// snow on the head \[m\], `since` the seconds since the wheels last went over the place (they take a part of the dirt, the
/// ice and the leaves off), `None` when none did. 1 for a dry clean rail.
pub fn adhesion_factor(settings: &Settings, rail: &Railhead, snow: f64, since: Option<f64>) -> f64 {
    // the wheels take the leaves, the ice and the dirt off; the weather lays them back
    let cleaned = match since {
        Some(since) if since >= 0.0 => math::exp(-since / max(f64::from(settings.pass_recovery), 1.0)),
        _ => 0.0,
    };
    let share = |value: f32| clamp(f64::from(value), 0.0, 1.0);
    let leaves = share(rail.leaves) * (1.0 - 0.8 * cleaned);
    let ice = share(rail.ice) * (1.0 - 0.7 * cleaned);
    let dirt = share(rail.dirt) * (1.0 - 0.5 * cleaned);
    let water = share(rail.water);
    // a little water is enough to make the dirt a paste, more washes it off
    let watered = smoothstep(0.02, 0.15, water);

    let mut factor = mix(1.0, f64::from(settings.wet), smoothstep(0.0, 0.3, water));
    factor *= mix(1.0, f64::from(settings.emulsion), dirt * watered);
    let on_leaves = mix(
        f64::from(settings.leaves_dry),
        f64::from(settings.leaves_wet),
        watered,
    );
    factor *= mix(1.0, on_leaves, leaves);
    factor *= mix(1.0, f64::from(settings.ice), ice);
    factor *= mix(1.0, f64::from(settings.snow), smoothstep(0.0, 0.02, snow));
    if factor >= 1.0 {
        return 1.0;
    }
    max(factor, f64::from(settings.minimum))
}

/// What the sand gives: a share of the friction of the rail as it is the sanded wheels get, `dry` the friction of the dry
/// clean one, `sand_factor` how much the sand adds on a dry rail. The sand is more than a share of the friction it falls on:
/// on a slippery rail it gives back at least [`Settings::sand`] of the dry one.
pub fn sanded(settings: &Settings, friction: f64, dry: f64, sand_factor: f64) -> f64 {
    if friction <= 0.0 {
        return sand_factor;
    }
    max(sand_factor, dry * f64::from(settings.sand) / friction)
}

/// The material of the brake blocks or pads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrakeMaterial {
    CastIron,
    Composite,
    Disc,
}

/// The weather the running gear of a vehicle is in.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrakeWeather {
    /// The rain on it, 0..1.
    pub rain: f64,
    /// The snow around it (falling, blown along the ground, thrown up from the track), 0..1.
    pub snow: f64,
    /// Of the air, degrees C.
    pub temperature: f64,
}

impl Default for BrakeWeather {
    fn default() -> Self {
        Self {
            rain: 0.0,
            snow: 0.0,
            temperature: 15.0,
        }
    }
}

/// The water and the ice on the brakes of a vehicle, 0..1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BrakeState {
    pub water: f64,
    pub ice: f64,
}

impl BrakeState {
    /// A step of `dt` \[s\] of the water and the ice on the brakes: the speed of the vehicle \[m/s\], the power the brakes turn
    /// into heat \[W\], the mass of the vehicle \[kg\] (the heat dries and thaws the blocks: a few seconds of braking dry them,
    /// a few more thaw them).
    pub fn update(&mut self, weather: &BrakeWeather, speed: f64, power: f64, mass: f64, dt: f64) {
        if dt <= 0.0 {
            return;
        }
        let speed = speed.abs();
        let rain = clamp(weather.rain, 0.0, 1.0);
        let snow = clamp(weather.snow, 0.0, 1.0);
        let temperature = weather.temperature;

        // the rain and the spray of the wheels wet the blocks in a few minutes, the air dries them in half an hour, slower in
        // the cold
        self.water = if rain > 0.0 {
            approach(
                self.water,
                1.0,
                dt,
                300.0 / (rain * (0.3 + min(speed / 20.0, 1.0))),
            )
        } else {
            approach(
                self.water,
                0.0,
                dt,
                1800.0 * (1.0 + max(0.0, -temperature) / 10.0),
            )
        };

        // in a frost the water freezes on them, and the snow the running gear goes through packs into them
        if temperature < 0.0 {
            let frozen = self.water * (1.0 - math::exp(-dt / (900.0 / (1.0 + -temperature / 3.0))));
            self.water -= frozen;
            self.ice += frozen;
        }
        if temperature < 0.5 && snow > 0.0 && speed > 3.0 {
            self.ice = approach(self.ice, 1.0, dt, 1200.0 / (snow * min(speed / 25.0, 1.5)));
        } else if temperature > 1.0 {
            self.ice = approach(self.ice, 0.0, dt, 1200.0 / temperature);
        }

        // the heat of the braking dries them first, then thaws them
        if power > 0.0 && mass > 0.0 {
            let mut heat = power * dt / mass;
            let drying = min(self.water, heat / DRYING_HEAT);
            self.water -= drying;
            heat -= drying * DRYING_HEAT;
            self.ice -= min(self.ice, heat / THAWING_HEAT);
        }
        self.water = clamp(self.water, 0.0, 1.0);
        self.ice = clamp(self.ice, 0.0, 1.0);
    }

    /// The friction of the brakes, a share of the dry one.
    pub fn friction_factor(&self, settings: &Settings, material: BrakeMaterial) -> f64 {
        let (wet, iced) = match material {
            BrakeMaterial::CastIron => (settings.brake_wet_cast_iron, settings.brake_ice_cast_iron),
            BrakeMaterial::Composite => (settings.brake_wet_composite, settings.brake_ice_composite),
            BrakeMaterial::Disc => (settings.brake_wet_disc, settings.brake_ice_disc),
        };
        mix(1.0, f64::from(wet), clamp(self.water, 0.0, 1.0))
            * mix(1.0, f64::from(iced), clamp(self.ice, 0.0, 1.0))
    }
}

/// The density of the air at a temperature \[degrees C\], a share of the one at 15 degrees.
pub fn air_density(temperature: f64) -> f64 {
    // at the same pressure the density goes with the inverse of the absolute temperature
    clamp(288.15 / (273.15 + temperature), 0.8, 1.25)
}

/// The drag along the track \[N\], towards the front of the vehicle: `drag` its coefficient of V^2 in calm air (Cx times the
/// area), the velocity of the vehicle towards its front \[m/s\], `along` the wind towards its front and `across` it \[m/s\],
/// `density` a share of the air at 15 degrees, `yaw` [`Settings::wind_yaw`]. Without a wind and at 15 degrees it is
/// `-drag |v| v`, the drag of the calm air.
pub fn aerodynamic_force(drag: f64, velocity: f64, along: f64, across: f64, density: f64, yaw: f64) -> f64 {
    // the air against the vehicle
    let along = velocity - along;
    let speed2 = along * along + across * across;
    if speed2 < 1e-12 {
        return 0.0;
    }
    let yawed = 1.0 + yaw * across * across / speed2;
    -drag * density * speed2.sqrt() * along * yawed
}

/// How far the wind blows the middle of a span of the catenary aside \[m\], towards where it blows: a wire of a span of the
/// length \[m, horizontally\] pulled taut by [`Settings::wire_tension`], in a wind across the span \[m/s, signed\], thickened
/// by the ice \[radial, m\], in air of the density (a share of the one at 15 degrees).
///
/// A span of 65 m goes some 20 cm aside in 20 m/s and 45 cm in 30 m/s; with the stagger of the wire and half the width of the
/// strip of a pantograph (0.5..0.6 m) a gale takes the wire off the strip.
pub fn wire_sway(settings: &Settings, length: f64, across: f64, wire_ice: f64, density: f64) -> f64 {
    // the drag of the wind on a metre of the wire (a cylinder, a drag coefficient of 1.2, air of 1.225 kg/m3 at 15 degrees),
    // and the sideways deflection of the middle of a taut string under it: q L^2 / 8 T
    const DRAG_COEFFICIENT: f64 = 1.2;
    const AIR: f64 = 1.225;
    let diameter = max(f64::from(settings.wire_diameter), 0.0) + 2.0 * max(wire_ice, 0.0);
    let load = 0.5 * AIR * density * DRAG_COEFFICIENT * diameter * across * across.abs();
    let deflection = load * length * length / (8.0 * max(f64::from(settings.wire_tension), 1000.0));
    clamp(deflection, -1.5, 1.5)
}

/// The share of that a point of the span gets, the parameter 0..1 along it: none at the supports, all of it in the middle.
pub fn sway_profile(parameter: f64) -> f64 {
    let u = clamp(parameter, 0.0, 1.0);
    4.0 * u * (1.0 - u)
}

/// The radial thickness of each kind of ice on a wire, m.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WireIce {
    pub glaze: f64,
    pub rime_hard: f64,
    pub rime_soft: f64,
    pub wet_snow: f64,
}

/// The ice on a wire as the contact of a pantograph meets it \[m\]: the thickness of each kind weighed by how much it breaks
/// the contact.
pub fn contact_ice(settings: &Settings, ice: &WireIce) -> f64 {
    max(0.0, ice.glaze) * f64::from(settings.break_glaze)
        + max(0.0, ice.rime_hard) * f64::from(settings.break_rime_hard)
        + max(0.0, ice.rime_soft) * f64::from(settings.break_rime_soft)
        + max(0.0, ice.wet_snow) * f64::from(settings.break_wet_snow)
}

/// How strong the arc struck by a break of the contact is, 0..1, by the current the pantograph carried \[A\]: none on a coast,
/// a full one from some 600 A.
pub fn arc_strength(current: f64) -> f64 {
    smoothstep(20.0, 600.0, current.abs())
}

/// How many times a second the ice on the wire breaks the contact of a pantograph: `wire_ice` the radial thickness of the ice
/// \[m\], `plaster` the snow stuck to the vehicle, 0..1 (on the pantograph, it presses it less), the speed \[m/s\], `leading`
/// for the first pantograph on the wire.
pub fn break_rate(settings: &Settings, wire_ice: f64, plaster: f64, speed: f64, leading: bool) -> f64 {
    // mm
    let ice = wire_ice * 1000.0;
    if ice < 0.5 || settings.wire_ice_breaks <= 0.0 {
        return 0.0;
    }
    let speed = min(speed.abs(), 60.0);
    // at 2 mm of ice and 90 km/h about once a second; more as the ice gets thicker, and much more with the speed
    let mut rate = f64::from(settings.wire_ice_breaks) * (ice / 2.0) * math::pow(speed / 25.0, 1.5);
    rate *= 1.0 + clamp(plaster, 0.0, 1.0);
    if !leading {
        rate *= f64::from(settings.trailing_share);
    }
    rate
}

/// How long a break lasts \[s\], `random` 0..1.
pub fn break_length(settings: &Settings, wire_ice: f64, random: f64) -> f64 {
    let ice = max(wire_ice * 1000.0, 0.0);
    min(
        f64::from(settings.break_time) * ice.sqrt() * (0.5 + clamp(random, 0.0, 1.0)),
        0.6,
    )
}

/// The adhesion of a track without the weather in the physics, as it always was: the friction of the track, the multiplier of
/// the settings and the share the weather takes off (0.85 in the rain, 0.75 in the snow).
///
/// Multiplied in single precision on purpose, in this order: finished in double the product differs in its last bits, which is
/// enough for a run to part from the one of the original.
pub fn plain_friction(track: f32, setting: f32, weather: f32) -> f64 {
    f64::from(track * setting * weather)
}

#[cfg(test)]
mod tests;
