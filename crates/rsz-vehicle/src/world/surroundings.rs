// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/weather.cpp, vehicle/dynamic/vehicletable.cpp (update_traction)
//! What is around the vehicles, lent to them for a step.

use rsz_core::MemCellId;
use rsz_core::glam::{DVec2, DVec3};
use rsz_dynamics::weather::{Railhead, WireIce};
use rsz_physics::offtrack::ground::Triangle;
use rsz_track::catenary::Supply;
use rsz_track::wayside::{NoSigns, Signs, TrackPoints};
use rsz_track::{Network, Snowfall, Wire, Wires};

/// The weather, as far as the vehicles feel it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeatherAround {
    /// Of the air \[degrees C\].
    pub temperature: f64,
    /// The pressure of the air \[hPa\], where the weather tells it: a steam locomotive works against it.
    pub air_pressure: Option<f64>,
    /// How hard it rains or snows, 0 to 1.
    pub falling: f64,
    /// What falls is snow.
    pub snowing: bool,
    /// How much snow the wind blows along the ground, 0 to 1.
    pub blowing: f64,
    /// The wind \[m/s\].
    pub wind: DVec3,
    /// The snow which lies and which has fallen.
    pub snowfall: Snowfall,
    /// The mass of that snow \[kg/m3\].
    pub snow_density: f64,
    /// How loose it is, 0 to 1.
    pub loose: f32,
    /// How wet it is, 0 to 1.
    pub wetness: f32,
    /// What lies on the heads of the rails.
    pub rails: Railhead,
    /// The ice on the wires.
    pub wire_ice: WireIce,
    /// How much snow sticks to the strips of the pantographs.
    pub plaster: f64,
    /// The share of the friction left by the name the scenery gives the weather, where the physics of the weather is off.
    pub friction: f32,
}

impl Default for WeatherAround {
    fn default() -> Self {
        Self {
            temperature: 15.0,
            air_pressure: None,
            falling: 0.0,
            snowing: false,
            blowing: 0.0,
            wind: DVec3::ZERO,
            snowfall: Snowfall::default(),
            snow_density: 0.0,
            loose: 0.0,
            wetness: 0.0,
            rails: Railhead::default(),
            wire_ice: WireIce::default(),
            plaster: 0.0,
            friction: 1.0,
        }
    }
}

/// The ground of the scenery, for vehicles which slide over it.
pub trait Terrain {
    /// Adds the triangles of the ground which reach into a rectangle, `x` and `z` from `low` to `high`. Models aren't ground.
    fn triangles(&self, low: DVec2, high: DVec2, into: &mut Vec<Triangle>);
}

/// No ground at all: a vehicle slides on a level one at the height of the ballast.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoTerrain;

impl Terrain for NoTerrain {
    fn triangles(&self, _low: DVec2, _high: DVec2, _into: &mut Vec<Triangle>) {}
}

/// All that is around the vehicles.
pub struct Surroundings<'a> {
    /// The tracks.
    pub network: &'a mut Network,
    /// The wires over them. [`Wires::update`] is to be called before the step.
    pub wires: &'a mut Wires,
    /// The current of the lines made by types, if the scenery has any: it is asked before the older wires. [`Supply::update`] is to be
    /// called before the step.
    pub supply: Option<&'a mut Supply>,
    /// The weather.
    pub weather: WeatherAround,
    /// The ground.
    pub terrain: &'a dyn Terrain,
    /// How far a wire is moved by the wind at a place along it.
    pub sway: &'a dyn Fn(&Wire, f64) -> DVec3,
    /// The two values of a memory cell, for the tracks whose friction one sets.
    pub cells: &'a dyn Fn(MemCellId) -> Option<[f64; 2]>,
    /// The points of the train protection beside the line. None: the vehicles read nothing.
    pub points: Option<&'a TrackPoints>,
    /// The signs and the signals of the scenery, as the track side of the ETCS reads them.
    pub signs: &'a dyn Signs,
    /// Where somebody watches or plays: what is near isn't simplified.
    pub observers: &'a [DVec3],
}

impl<'a> Surroundings<'a> {
    /// Tracks and wires in fine weather, with no ground and nobody watching.
    pub fn of(network: &'a mut Network, wires: &'a mut Wires) -> Self {
        Self {
            network,
            wires,
            supply: None,
            weather: WeatherAround::default(),
            terrain: &NoTerrain,
            sway: &rsz_track::still,
            cells: &|_| None,
            points: None,
            signs: &NoSigns,
            observers: &[],
        }
    }
}
