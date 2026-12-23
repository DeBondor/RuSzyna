// SPDX-License-Identifier: MPL-2.0
//! The state of the weather as it goes to a file or to another machine.

use std::sync::OnceLock;

use rsz_core::Rng;
use rsz_core::glam::DVec2;
use serde::{Deserialize, Serialize};

use super::{STEP, World};
use crate::clock::{Clock, Date};
use crate::conditions::{Conditions, Place};
use crate::rails::RailSurface;
use crate::sky::Observer;
use crate::snow::SnowCover;
use crate::wind::{STRONGEST, Wind};

/// A change of the weather on its way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Change {
    pub from: Conditions,
    /// How long it takes \[s\].
    pub seconds: f32,
    /// And how much of that has passed.
    pub done: f64,
}

/// What the light was last worked out of.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct SkyMoment {
    pub clock: Clock,
    pub temperature: f32,
    pub overcast: f32,
    pub described: bool,
}

impl Default for SkyMoment {
    fn default() -> Self {
        let clock = Clock::new(
            Date {
                year: 2023,
                month: 6,
                day: 21,
            },
            0.0,
        );
        Self {
            clock,
            temperature: 15.0,
            overcast: 0.0,
            described: false,
        }
    }
}

/// All of the weather that isn't worked out of the rest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct State {
    pub clock: Clock,
    /// The steps done, for what goes every so many of them.
    pub ticks: u32,
    /// The time given but not stepped yet \[s\].
    pub pending: f64,
    /// Since the start \[s\].
    pub time: f64,
    pub full: bool,
    pub leaves: f32,
    pub place: Option<Place>,
    pub observer: Observer,
    pub ground: f32,
    pub target: Conditions,
    pub current: Conditions,
    pub change: Option<Change>,
    pub overcast: f32,
    pub fog_range: f32,
    /// The clouds and what falls are described, not made of the old overcast.
    pub described_clouds: bool,
    /// The haze is described, not made of the old range of the fog.
    pub described_fog: bool,
    pub temperature: f32,
    pub cloud_offset: DVec2,
    pub wind: Wind,
    pub snow: SnowCover,
    pub rails: RailSurface,
    pub sky: SkyMoment,
    pub draws: Rng,
    pub wind_draws: Rng,
}

/// The whole state of a [`World`], for a saved drive and for whoever joins a session. With `postcard` it has at most 800
/// bytes. In between the [`super::Command`]s are enough: the state follows from them.
///
/// It has to come back to the bit. A text format has to be asked for that: `serde_json` reads some numbers a bit off unless
/// its feature `float_roundtrip` is on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot(pub(super) State);

/// A snapshot with numbers no weather has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the state of the weather has numbers no weather has")]
pub struct UnsoundSnapshot;

fn within(values: &[f32], least: f32, most: f32) -> bool {
    values.iter().all(|value| (least..=most).contains(value))
}

impl State {
    pub(super) fn is_sound(&self) -> bool {
        let snow = &self.snow;
        let rails = &self.rails.state;
        let shares = [
            snow.fresh,
            snow.wetness,
            snow.drift,
            snow.blowing,
            snow.falling,
            snow.plaster,
            rails.water,
            rails.dirt,
            rails.ice,
            rails.leaves,
        ];
        let winds = [snow.wind, snow.drift_wind, snow.plaster_wind];
        self.clock.is_sound()
            && self.sky.clock.is_sound()
            && (-1e-3..=STEP).contains(&self.pending)
            && (0.0..=1e12).contains(&self.time)
            && within(&[self.leaves, self.overcast, self.sky.overcast], 0.0, 2.0)
            && self
                .place
                .is_none_or(|place| place.latitude.is_finite() && place.longitude.is_finite())
            && (-90.0..=90.0).contains(&self.observer.latitude)
            && (-360.0..=360.0).contains(&self.observer.longitude)
            && self.ground.is_finite()
            && self.target.is_sound()
            && self.current.is_sound()
            && self.change.as_ref().is_none_or(|change| {
                change.from.is_sound()
                    && change.seconds > 0.0
                    && change.seconds.is_finite()
                    && change.done >= 0.0
            })
            && within(&[self.fog_range], 10.0, 50000.0)
            && self.temperature.is_finite()
            && within(&[self.sky.temperature], -90.0, 60.0)
            && self.cloud_offset.is_finite()
            && self.wind.is_sound()
            && within(&shares, 0.0, 1.0)
            && within(&[snow.depth], 0.0, 3.0)
            && within(&[snow.density], 50.0, 500.0)
            && (0.0..=1e6).contains(&snow.brought)
            && winds.iter().all(|wind| wind.length() <= 2.0 * STRONGEST)
            && within(&snow.wire_ice, 0.0, 0.05)
            && within(&[snow.time_scale, self.rails.time_scale], 0.0, 600.0)
    }
}

impl World {
    /// The state as it is now.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot(self.state.clone())
    }

    /// Takes over the state of another machine or of a saved drive. The table of climates stays the one this world has.
    pub fn restore(&mut self, snapshot: Snapshot) -> Result<(), UnsoundSnapshot> {
        if !snapshot.0.is_sound() {
            return Err(UnsoundSnapshot);
        }
        self.state = snapshot.0;
        self.sky = OnceLock::new();
        Ok(())
    }
}
