// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/snowcover.cpp, environment/snowcover.h
//! The snow lying on the ground and on the scenery, and the ice on the wires, as the weather lays it, the wind blows it about
//! and the warmth melts it.
//!
//! The drifts themselves (behind what stands in the wind, in the hollows and the cuttings) are worked out by the renderer
//! from the shape of the scenery, with the wind kept here. The numbers are of the usual empirical rules: the density of new
//! snow by the temperature (Hedstrom and Pomeroy), melting by the degree-day, the threshold of the wind carrying snow along
//! the ground (about 4 m/s for new dry snow, more for old or wet) and the carriage growing with the cube of the wind over it
//! (Pomeroy and Gray).

use rsz_core::glam::Vec2;
use rsz_core::math;
use serde::{Deserialize, Serialize};

use crate::num::{clamp, exp, max, min, unit};
use crate::surface::{HOUR, SurfaceWeather, approach, scaled, share, smoothstep, speed};

/// The water of the heaviest snowfall \[m an hour\].
const HEAVIEST_PRECIPITATION: f64 = 5.0e-3;
const WATER_DENSITY: f32 = 1000.0;
/// The densest the lying snow gets here: old, wet and settled \[kg/m3\].
const DENSEST_SNOW: f32 = 500.0;
/// The deepest snow kept \[m\].
const DEEPEST_SNOW: f32 = 3.0;
/// The thickest ice kept on a wire \[m\]: heavier sleeves break off.
const THICKEST_WIRE_ICE: f32 = 0.04;
/// The time over which the wind carrying the snow works it into drifts \[s\].
const DRIFT_TIME: f64 = 1.5 * HOUR;
/// How fast the wind fills a place cleared of the snow (a track the trains keep clear) at the most it carries \[m an hour\].
const CLEARED_FILL: f64 = 0.3;

/// What freezes on the wires of the catenary and of the lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IceKind {
    /// Freezing rain and drizzle: clear, smooth and hard, about 900 kg/m3.
    Glaze,
    /// The droplets of a freezing fog caught in a wind, -1 to -12 degrees: white and dense, 300 to 600 kg/m3.
    RimeHard,
    /// A fog or a saturated air in a calm or a hard frost, and the hoarfrost: feathery and light, 50 to 200 kg/m3; the wind
    /// shakes it off.
    RimeSoft,
    /// The sleeve of wet snow turned round the wire, 400 to 700 kg/m3, which falls off in a thaw.
    WetSnow,
}

impl IceKind {
    /// All of them.
    pub const ALL: [IceKind; 4] = [
        IceKind::Glaze,
        IceKind::RimeHard,
        IceKind::RimeSoft,
        IceKind::WetSnow,
    ];

    /// The density reckoned with \[kg/m3\].
    pub fn density(self) -> f32 {
        match self {
            IceKind::Glaze => 900.0,
            IceKind::RimeHard => 450.0,
            IceKind::RimeSoft => 120.0,
            IceKind::WetSnow => 550.0,
        }
    }
}

/// The snow and the ice. Winds are x to the west and z to the north of where they blow to \[m/s\].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SnowCover {
    /// The depth over open flat ground \[m\].
    pub depth: f32,
    /// The density of the snow lying \[kg/m3\].
    pub density: f32,
    /// The snow brought onto a place cleared of it since the start \[m\]: what fell, and what the wind carried along the
    /// ground into it. The snow on a track is what came since it was last cleared.
    pub brought: f64,
    /// The share of the snow loose enough for the wind to carry, 0..1: new dry snow 1; old, wet or crusted 0.
    pub fresh: f32,
    /// How wet it is, 0..1: dry and powdery 0, slush 1.
    pub wetness: f32,
    /// How far the wind has worked it into drifts, 0..1.
    pub drift: f32,
    /// The wind which made the drifts.
    pub drift_wind: Vec2,
    /// The wind at the ground now, with its gusts.
    pub wind: Vec2,
    /// How much snow the wind carries along the ground now, 0..1.
    pub blowing: f32,
    /// How heavily the snow falls now, 0..1.
    pub falling: f32,
    /// How much snow is stuck to the faces turned to the wind (poles, signals, the fronts of the vehicles), 0..1.
    pub plaster: f32,
    /// The wind which stuck it there.
    pub plaster_wind: Vec2,
    /// The radial thickness of each kind of ice on the wires \[m\], in the order of [`IceKind::ALL`].
    pub wire_ice: [f32; 4],
    /// The kinds the weather lays on the wires; a kind left out melts away.
    pub wire_ice_kinds: [bool; 4],
    /// The snow goes this many times faster than the time of the simulation (to see it pile up and drift).
    pub time_scale: f32,
}

impl Default for SnowCover {
    fn default() -> Self {
        Self {
            depth: 0.0,
            density: 100.0,
            brought: 0.0,
            fresh: 0.0,
            wetness: 0.0,
            drift: 0.0,
            drift_wind: Vec2::new(0.0, 6.0),
            wind: Vec2::ZERO,
            blowing: 0.0,
            falling: 0.0,
            plaster: 0.0,
            plaster_wind: Vec2::new(0.0, 6.0),
            wire_ice: [0.0; 4],
            wire_ice_kinds: [true; 4],
            time_scale: 1.0,
        }
    }
}

/// The density of new snow at a temperature \[kg/m3\] (Hedstrom and Pomeroy 1998): about 70 in a hard frost, over 100 at
/// zero.
fn new_snow_density(temperature: f32) -> f32 {
    clamp(67.9 + 51.3 * exp(min(temperature, 2.0) / 2.6), 50.0, 250.0)
}

/// The wind over which the snow starts to move along the ground \[m/s\].
fn carrying_threshold(fresh: f32, wetness: f32) -> f32 {
    4.0 + 3.0 * (1.0 - fresh) + 8.0 * wetness
}

impl SnowCover {
    /// Snow lying from the start, or set by hand: `depth` over open flat ground \[m\]; `drift`, how far the wind has worked
    /// it into drifts, 0..1, and the `wind` that did it; `fresh`, the share the wind can still carry, 0..1; `tracks`, the
    /// share of it lying on the tracks too, as before the first train cleared them (0: cleared; negative: the snow on the
    /// tracks is left as it is).
    pub fn set(&mut self, depth: f32, drift: f32, wind: Vec2, fresh: f32, tracks: f32) {
        self.depth = clamp(depth, 0.0, DEEPEST_SNOW);
        // the tracks hold what was brought since they were cleared, which none of them was yet at the start
        if tracks >= 0.0 {
            self.brought = f64::from(self.depth * unit(tracks));
        }
        self.drift = unit(drift);
        if speed(wind) > 1e-3 {
            self.drift_wind = wind;
        }
        self.fresh = unit(fresh);
        // snow which lies for a while has settled
        self.density = if self.fresh > 0.5 { 150.0 } else { 280.0 };
        self.wetness = 0.0;
    }

    /// The ice of a kind on the wires \[m\].
    pub fn wire_ice_of(&self, kind: IceKind) -> f32 {
        self.wire_ice[kind as usize]
    }

    /// All the ice on the wires \[m\].
    pub fn wire_ice_total(&self) -> f32 {
        let mut total = 0.0;
        for ice in self.wire_ice {
            total += ice;
        }
        total
    }

    /// The density of the ice on the wires \[kg/m3\].
    pub fn wire_ice_density(&self) -> f32 {
        let (mut mass, mut total) = (0.0, 0.0);
        for kind in IceKind::ALL {
            mass += self.wire_ice_of(kind) * kind.density();
            total += self.wire_ice_of(kind);
        }
        if total > 0.0 { mass / total } else { 900.0 }
    }

    /// The ice on the wires as the physics of the pantographs takes it.
    pub fn wire_ice_for_contact(&self) -> rsz_dynamics::weather::WireIce {
        let [glaze, rime_hard, rime_soft, wet_snow] = self.wire_ice.map(f64::from);
        rsz_dynamics::weather::WireIce {
            glaze,
            rime_hard,
            rime_soft,
            wet_snow,
        }
    }

    /// A step of `dt` seconds of the simulation in the weather given.
    pub fn step(&mut self, dt: f64, weather: &SurfaceWeather) {
        if dt <= 0.0 {
            return;
        }
        self.wind = weather.wind;
        let Some(dt) = scaled(dt, self.time_scale) else {
            return;
        };
        self.fall(dt, weather);
        self.melt(dt, weather);
        self.carry(dt, weather);
        self.stick(dt, weather);
        self.ice(dt, weather);
    }

    fn fall(&mut self, dt: f64, weather: &SurfaceWeather) {
        self.falling = approach(self.falling, unit(weather.snowfall), dt, 60.0);
        if weather.snowfall <= 0.0 {
            return;
        }
        // the water of the snow fallen in the step, m, and the depth it makes
        let water = (HEAVIEST_PRECIPITATION / HOUR * dt) as f32 * weather.snowfall;
        // the flakes are as dense as the air they fell through made them: by its wet-bulb temperature
        let density = new_snow_density(weather.wet_bulb);
        let added = water * WATER_DENSITY / density;
        let before = self.depth;
        let depth = min(before + added, DEEPEST_SNOW);
        if depth <= 0.0 {
            return;
        }
        let mass = before * self.density + added * density;
        self.density = clamp(mass / (before + added), 50.0, DENSEST_SNOW);
        self.fresh = (self.fresh * before + added) / (before + added);
        self.depth = depth;
        self.brought += f64::from(added);
        // new snow falling in a calm evens out the drifts below it; in a wind it is carried into them at once
        let calm = 1.0 - smoothstep(4.0, 10.0, speed(self.wind));
        let evened = added / (before + added + 0.01);
        self.drift *= 1.0 - unit(evened * calm);
    }

    fn melt(&mut self, dt: f64, weather: &SurfaceWeather) {
        let temperature = weather.temperature;
        self.wet(dt, weather);
        if self.depth <= 0.0 {
            self.depth = 0.0;
            self.fresh = 0.0;
            self.drift = 0.0;
            return;
        }
        // the loose snow settles, faster in the warmth; the mass stays, the density grows
        let warm = f64::from(smoothstep(-4.0, 1.0, temperature));
        let settling = (0.02 + 0.08 * warm) / HOUR * f64::from(self.fresh);
        let kept = math::exp(-settling * dt) as f32;
        self.depth *= kept;
        self.density = min(self.density / kept, DENSEST_SNOW);
        // and it stops being loose: in a day in a hard frost, in a few hours near zero, at once when wet
        let looseness = (3.0 + 21.0 * f64::from(unit(-temperature / 15.0))) * HOUR;
        self.fresh = approach(self.fresh, 0.0, dt, looseness);
        self.fresh = approach(
            self.fresh,
            0.0,
            dt,
            0.5 * HOUR / f64::from(max(self.wetness, 1e-3)),
        );
        // dry air and wind take a little of it straight off (a few tenths of a millimetre of water a day)
        let airing = 0.3 + f64::from(min(speed(self.wind), 10.0)) / 10.0;
        let sublimated = 0.4e-3 * (1.0 - f64::from(weather.humidity)) * airing / 86400.0 * dt;
        self.depth = max(0.0, self.depth - sublimated as f32 * WATER_DENSITY / self.density);
        // melting by the degree-day: 3 mm of water a degree and a day, and the rain falling on it
        if temperature <= 0.0 {
            return;
        }
        let warmth = f64::from(temperature);
        let water = (3.0e-3 * warmth / 86400.0 + 0.5e-3 * f64::from(weather.rainfall) * warmth / HOUR) * dt;
        self.density = approach(self.density, DENSEST_SNOW, dt, 6.0 * HOUR);
        self.depth = max(0.0, self.depth - water as f32 * WATER_DENSITY / self.density);
    }

    /// The wetness follows the warmth, the rain and the wet snow falling, and freezes into a crust in a frost.
    fn wet(&mut self, dt: f64, weather: &SurfaceWeather) {
        let temperature = weather.temperature;
        let warmth = unit((temperature + 0.5) / 2.0);
        let rain = if temperature > -1.0 { weather.rainfall } else { 0.0 };
        let wet_fall = if weather.snowfall > 0.0 {
            unit(weather.wet_bulb)
        } else {
            0.0
        };
        let wet = max(max(warmth, rain), wet_fall);
        let hours = match wet > self.wetness {
            true => 0.5,
            false if temperature < -2.0 => 2.0,
            false => 6.0,
        };
        self.wetness = approach(self.wetness, wet, dt, hours * HOUR);
    }

    fn carry(&mut self, dt: f64, weather: &SurfaceWeather) {
        let speed = speed(self.wind);
        let threshold = carrying_threshold(self.fresh, self.wetness);
        let lying = smoothstep(0.002, 0.02, self.depth);
        // the snow carried along the ground grows with the cube of the wind over the threshold
        let over = max(0.0, speed - threshold);
        let carriage = over * over * over / (over * over * over + 125.0) * self.fresh * lying;
        // what is seen moving: the loose snow lifted from the ground, and the falling snow driven along it in a strong wind
        let blowing = max(
            self.fresh * lying * smoothstep(threshold - 1.0, threshold + 5.0, speed),
            self.falling * smoothstep(6.0, 15.0, speed) * 0.6,
        );
        self.blowing = approach(self.blowing, blowing, dt, 5.0);
        if carriage <= 0.0 {
            return;
        }
        // what it carries fills the places cleared of the snow too
        let carried = f64::from(carriage);
        self.brought += carried * CLEARED_FILL / HOUR * dt;
        let share = share(carried * dt / DRIFT_TIME);
        self.drift += (1.0 - self.drift) * share;
        // the drifts turn to the wind which works them now, the faster the less they are made yet
        let turn = unit(share / (self.drift + 0.1) * 2.0);
        self.drift_wind += (weather.wind - self.drift_wind) * turn;
        // the snow carried packs into wind slabs
        self.fresh = approach(self.fresh, 0.0, dt, 4.0 * HOUR / f64::from(max(carriage, 1e-3)));
    }

    fn stick(&mut self, dt: f64, weather: &SurfaceWeather) {
        let speed = speed(self.wind);
        // wet snow, at a wet-bulb temperature about zero, sticks best; the dry snow of a frost sticks a little
        let stickiness = clamp(1.0 - (weather.wet_bulb - 0.3).abs() / 2.5, 0.15, 1.0);
        let rate = self.falling * smoothstep(2.0, 10.0, speed) * stickiness;
        if rate > 0.0 {
            let share = share(f64::from(rate) * dt / HOUR);
            self.plaster += (1.0 - self.plaster) * share;
            self.plaster_wind += (weather.wind - self.plaster_wind) * unit(share * 3.0);
        }
        // it falls off in the warmth and the rain, and slowly goes in dry air and wind
        let mut loss = (0.5 + 3.0 * (1.0 - f64::from(weather.humidity)))
            * (0.5 + f64::from(min(speed, 10.0)) / 10.0)
            / (24.0 * HOUR);
        if weather.temperature > 0.5 {
            loss += f64::from(weather.temperature) / HOUR;
        }
        loss += f64::from(weather.rainfall) * 2.0 / HOUR;
        self.plaster *= math::exp(-loss * dt) as f32;
    }

    fn ice(&mut self, dt: f64, weather: &SurfaceWeather) {
        let speed = speed(self.wind);
        self.grow_ice(dt as f32, speed, weather);
        // a kind left out melts away at once
        for (ice, allowed) in self.wire_ice.iter_mut().zip(self.wire_ice_kinds) {
            if !allowed {
                *ice = 0.0;
            }
        }
        self.lose_ice(dt, speed, weather);
        // heavier sleeves break off
        let total = self.wire_ice_total();
        if total > THICKEST_WIRE_ICE {
            for ice in &mut self.wire_ice {
                *ice *= THICKEST_WIRE_ICE / total;
            }
        }
    }

    /// The growth of the radial thickness of each kind over `dt` seconds.
    fn grow_ice(&mut self, dt: f32, speed: f32, weather: &SurfaceWeather) {
        let temperature = weather.temperature;
        let [glaze, hard, soft, sleeve] = &mut self.wire_ice;
        let [glaze_on, hard_on, soft_on, sleeve_on] = self.wire_ice_kinds;
        // rain or drizzle freezing on the wires, about a third of the precipitation for a cylinder
        if glaze_on && temperature <= 0.0 && temperature > -8.0 {
            *glaze += weather.rainfall * 1.3e-3 / 3600.0 * dt;
        }
        // the droplets of a freezing fog caught by the wire: in a wind and a moderate frost they freeze on as they hit, into
        // a dense hard rime; in a calm or a hard frost they make the feathery soft rime, and the saturated air without a fog
        // the hoarfrost
        if temperature < -1.0 {
            let fog = unit(weather.fog);
            let saturated = unit((weather.humidity - 0.95) / 0.05);
            // the share of the hard rime: 1 in a wind of 4 m/s and more and a frost down to -10, none in a calm or past -14
            let hard_share = smoothstep(2.0, 4.0, speed) * smoothstep(-14.0, -10.0, temperature);
            if hard_on {
                *hard += fog * hard_share * min(speed, 10.0) / 10.0 * 0.3e-3 / 3600.0 * dt;
            }
            if soft_on {
                *soft += (fog * (1.0 - hard_share) * 0.25e-3 + saturated * 0.4 * 0.1e-3) / 3600.0 * dt;
            }
        }
        // a sleeve of wet snow turning round the wire
        if sleeve_on && weather.wet_bulb > -1.0 && weather.wet_bulb < 1.2 && weather.snowfall > 0.0 {
            *sleeve += self.falling * 2.0e-3 / 3600.0 * dt;
        }
    }

    /// What melts, sublimates and is blown off.
    fn lose_ice(&mut self, dt: f64, speed: f32, weather: &SurfaceWeather) {
        let temperature = weather.temperature;
        let step = dt as f32;
        let [glaze, hard, soft, sleeve] = &mut self.wire_ice;
        let dry = 0.15e-3 * (1.0 - weather.humidity) / 3600.0;
        let thaw = if temperature > 0.0 {
            1.0e-3 * temperature / 3600.0
        } else {
            0.0
        };
        let worn = |over: f32, time: f64| math::exp(-dt * f64::from(speed - over) / time) as f32;
        // the glaze melts in the warmth and sublimates slowly in dry air
        *glaze = max(0.0, *glaze - (dry + 0.02e-3 / 3600.0 + thaw) * step);
        // the hard rime the same, and a gale breaks it off
        *hard = max(0.0, *hard - (dry + 0.02e-3 / 3600.0 + thaw) * step);
        if speed > 15.0 {
            *hard *= worn(15.0, 3600.0);
        }
        // the soft rime sublimates three times as fast, melts at once and a wind of 8 m/s shakes it off
        *soft = max(0.0, *soft - (3.0 * dry + 0.05e-3 / 3600.0 + 3.0 * thaw) * step);
        if speed > 8.0 {
            *soft *= worn(8.0, 600.0);
        }
        // the wet snow slides off in a thaw and in the rain, and the wind tears it off
        *sleeve = max(0.0, *sleeve - (dry + thaw) * step);
        if temperature > 0.5 || weather.rainfall > 0.0 {
            *sleeve *= math::exp(-dt / 1800.0) as f32;
        }
        if speed > 12.0 {
            *sleeve *= worn(12.0, 1800.0);
        }
    }
}

#[cfg(test)]
mod tests;
