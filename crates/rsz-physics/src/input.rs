// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicletypes.h (TTrackShape, TTrackParam, TTractionParam, TWeatherParam)
//! What the world gives a vehicle before a step: the track under it, the wire over it, the weather around it.

use glam::DVec3;
use rsz_core::{ByEnd, TrackId, VehicleId};
use rsz_dynamics::derailment::TrackDamage;
use serde::{Deserialize, Serialize};

use crate::types::STEEL_FRICTION;

/// The geometry of the track under the vehicle (`TTrackShape`), along the vehicle: its front ahead.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackShape {
    /// The radius of the curve \[m\], positive or negative by its side, 0 on a straight track (`R`).
    pub radius: f64,
    /// The length of the track \[m\] (`Len`).
    pub length: f64,
    /// The slope \[m of height in a m\], positive downhill towards the front (`dHtrack`).
    pub slope: f64,
    /// How much higher one rail lies than the other \[m\], signed as the radius (`dHrail`).
    pub superelevation: f64,
    /// The curvature the worst waves of the track add \[1/m\] (`uneven_curvature`).
    pub uneven_curvature: f64,
    /// How much the waves tilt the track \[mm\] (`uneven_cross`).
    pub uneven_cross: f64,
    /// The curvature of a track buckled by the heat \[1/m\] (`buckle_curvature`).
    pub buckle_curvature: f64,
}

impl Default for TrackShape {
    fn default() -> Self {
        Self {
            radius: 0.0,
            length: 1.0,
            slope: 0.0,
            superelevation: 0.0,
            uneven_curvature: 0.0,
            uneven_cross: 0.0,
            buckle_curvature: 0.0,
        }
    }
}

/// The track under the vehicle (`TTrackParam`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackSurface {
    /// Which track it is, for the messages; the vehicle remembers it to report a thing once on a track (`Name`).
    pub id: Option<TrackId>,
    /// The gauge, or the width of a road \[m\] (`Width`).
    pub width: f64,
    /// The friction of the wheels on it, as it is now (`friction`).
    pub friction: f64,
    /// The friction it has dry, 0 when not known (`friction_dry`).
    pub friction_dry: f64,
    /// The kinds of the vehicles which may run on it, the bits of [`rsz_vehicle_def::fiz::Category`] (`CategoryFlag`).
    pub category: u8,
    /// How good it is, 20 for the usual track (`QualityFlag`).
    pub quality: i32,
    /// What is wrong with it (`DamageFlag`).
    pub damage: TrackDamage,
    /// The most speed on it \[km/h\] (`Velmax`).
    pub max_speed: f64,
    /// The depth of the snow on it \[m\] (`snow`).
    pub snow: f64,
    /// The density of that snow \[kg/m3\] (`snow_density`).
    pub snow_density: f64,
}

impl Default for TrackSurface {
    /// The track a new vehicle has under it.
    fn default() -> Self {
        Self {
            id: None,
            width: 1.435,
            friction: STEEL_FRICTION,
            friction_dry: 0.0,
            category: 1,
            quality: 20,
            damage: TrackDamage(0),
            max_speed: 100.0,
            snow: 0.0,
            snow_density: 0.0,
        }
    }
}

/// The overhead line of the vehicle (`TTractionParam`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Catenary {
    /// Its voltage \[V\] (`TractionVoltage`).
    pub voltage: f64,
    /// Its frequency \[Hz\], 0 for direct current (`TractionFreq`).
    pub frequency: f64,
    /// The most current it gives \[A\] (`TractionMaxCurrent`).
    pub max_current: f64,
    /// Its resistance \[ohm\] (`TractionResistivity`).
    pub resistance: f64,
}

impl Default for Catenary {
    fn default() -> Self {
        Self {
            voltage: 0.0,
            frequency: 0.0,
            max_current: 0.0,
            resistance: 1.0,
        }
    }
}

/// The weather around the vehicle (`TWeatherParam`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Weather {
    /// Rain, 0 to 1.
    pub rain: f64,
    /// Falling snow, 0 to 1.
    pub snow: f64,
    /// The temperature of the air \[degrees C\].
    pub temperature: f64,
    /// The wind towards the front of the vehicle \[m/s\].
    pub wind_along: f64,
    /// The wind across the vehicle, from either side \[m/s\].
    pub wind_across: f64,
    /// The density of the air against that at 15 degrees.
    pub air_density: f64,
}

impl Default for Weather {
    fn default() -> Self {
        Self {
            rain: 0.0,
            snow: 0.0,
            temperature: 15.0,
            wind_along: 0.0,
            wind_across: 0.0,
            air_density: 1.0,
        }
    }
}

/// Everything the world gives one vehicle for a frame. It stays the same in all the steps of the frame, as in the
/// original, which moves the vehicles along the track once a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VehicleInput {
    /// The middle of the vehicle in the world \[m\], y up. From it come the gaps between vehicles which are not in line.
    pub position: DVec3,
    /// The geometry of the track.
    pub shape: TrackShape,
    /// The track itself.
    pub track: TrackSurface,
    /// The voltage of the wire at the pantograph of each end \[V\], 0 with none touching
    /// (`PantographCircuit::SetFrontVoltage`).
    pub pantograph_voltage: ByEnd<f64>,
    /// The wind, the rain, the cold.
    pub weather: Weather,
    /// The pressure of the air \[hPa\], where the weather tells one: a steam locomotive works against it. It isn't written down, for
    /// it is given again before the next frame.
    #[serde(skip)]
    pub air_pressure: Option<f64>,
}

/// The vehicle nearest to an end, with nothing in between, whether coupled or not (`neighbour_data`).
///
/// The caller looks along the tracks for it once a frame. In the original every vehicle of a train sees the next one
/// here, and the forces of the couplers act only between vehicles which see each other.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Neighbour {
    /// Who it is.
    pub vehicle: VehicleId,
    /// The end of it which looks at this vehicle.
    pub end: rsz_core::End,
    /// How far apart the ends are at the start of the frame \[m\], under 0 for buffers pressed together. In single
    /// precision, as the original keeps it.
    pub distance: f32,
    /// One of the two is off the track: the gap goes by the shares below, not along the track.
    pub off_track: bool,
    /// The share of the movement of this vehicle which opens the gap (`own_share`).
    pub own_share: f64,
    /// The share of the movement of the other one (`other_share`).
    pub other_share: f64,
}

impl Neighbour {
    /// A neighbour along the track.
    pub fn along(vehicle: VehicleId, end: rsz_core::End, distance: f32) -> Self {
        Self {
            vehicle,
            end,
            distance,
            off_track: false,
            own_share: 0.0,
            other_share: 0.0,
        }
    }
}
