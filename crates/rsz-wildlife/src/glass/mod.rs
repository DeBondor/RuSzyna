// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/glassinsects.h, gl/ubo.h
//! Insects on the windscreens of the train: how many each end has met, what the wipers left of them, and the marks themselves.
//!
//! The glasses at an end meet insects only while the train goes that way. Each cab keeps the memory of its own blades: who goes to
//! the other cab and back finds the glass as its blades left it.

mod splats;
#[cfg(test)]
mod tests;

pub use splats::{MarkKind, Pane, Splat, splats};

use rsz_core::{ByEnd, End};
use serde::{Deserialize, Serialize};

use crate::input::{Falling, Season, Sky};

/// Wipers a mask of a glass has channels for.
pub const BLADES: usize = 4;
/// This near an end of its sweep a blade is at it.
const AT_THE_END: f64 = 0.025;

/// Whether insects fly into a windscreen: not in winter, and rain and snow wash them off.
pub fn meets_insects(sky: &Sky) -> bool {
    sky.season != Season::Winter && sky.falling == Falling::Nothing
}

/// The cab whose glasses are seen: the one the crew is in, else the one the train is driven from.
pub fn seen_cab(active: Option<End>, occupied: Option<End>) -> Option<End> {
    occupied.or(active)
}

/// A moment a blade left an end of its sweep.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Passed {
    /// The clock of the simulation, seconds.
    pub time: f64,
    /// The insects the glasses at the two ends had met by then, `None` once they were washed off.
    pub met: Option<ByEnd<f64>>,
}

/// What the glasses of a cab know of its blades, each in the channel of the wiper mask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Blades {
    /// 0 parked .. 1 at the far end, and 1 .. 2 on its way back.
    pub place: [f32; BLADES],
    /// When each left the park.
    pub out: [Option<Passed>; BLADES],
    /// When each left the far end.
    pub back: [Option<Passed>; BLADES],
    /// Where each was in the frame before.
    last: [Option<f64>; BLADES],
}

/// A wiper of the vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wiper {
    /// 0 parked .. 1 at the far end.
    pub place: f64,
    /// Whether it is on its way back.
    pub back: bool,
}

/// The insects on the glasses of a vehicle.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GlassInsects {
    met: ByEnd<f64>,
    cabs: ByEnd<Blades>,
}

impl GlassInsects {
    /// Clean glasses, and nothing known of the blades: for another vehicle.
    pub fn new() -> Self {
        Self::default()
    }

    /// `dt` seconds at `speed` m/s along the vehicle, forwards more than 0. None come below 20 km/h, above it the more the faster,
    /// counted in seconds of driving at 100 km/h. When `insects` is false (see [`meets_insects`]) the glasses are clean again.
    pub fn drive(&mut self, insects: bool, speed: f64, dt: f64) {
        if insects {
            let end = if speed < 0.0 { End::Rear } else { End::Front };
            let more = dt * (speed.abs() * 3.6 - 20.0).max(0.0) / 80.0;
            if more.is_finite() {
                self.met[end] += more.max(0.0);
            }
            return;
        }
        if self.met != ByEnd::default() {
            for end in End::BOTH {
                let blades = &mut self.cabs[end];
                for passed in blades.out.iter_mut().chain(&mut blades.back).flatten() {
                    // the moments stay, for the drops of the rain
                    passed.met = None;
                }
            }
        }
        self.met = ByEnd::default();
    }

    /// The wipers in a frame at the time `now`, seen from `cab` (`None` counts as the front one). `channels` tells which of them each
    /// channel of the masks follows. Returns what the glasses of that cab know now.
    pub fn wipe(
        &mut self,
        now: f64,
        cab: Option<End>,
        wipers: &[Wiper],
        channels: [Option<usize>; BLADES],
    ) -> &Blades {
        let met = self.met;
        let blades = &mut self.cabs[cab.unwrap_or(End::Front)];
        for (channel, wiper) in channels.into_iter().enumerate() {
            match wiper.and_then(|index| wipers.get(index)) {
                Some(wiper) => blades.step(
                    channel,
                    *wiper,
                    Passed {
                        time: now,
                        met: Some(met),
                    },
                ),
                None => blades.lose(channel),
            }
        }
        blades
    }

    /// The insects the glasses at each end have met.
    pub fn met(&self) -> ByEnd<f64> {
        self.met
    }

    /// What the glasses of a cab know of its blades.
    pub fn blades(&self, cab: End) -> &Blades {
        &self.cabs[cab]
    }
}

impl Blades {
    fn step(&mut self, channel: usize, wiper: Wiper, now: Passed) {
        // nothing of the glass is wiped by what is not a number
        let place = if wiper.place.is_finite() { wiper.place } else { 0.0 };
        let last = self.last[channel].replace(place);
        self.place[channel] = if place > 0.0 && wiper.back {
            place + 1.0
        } else {
            place
        } as f32;
        // a blade at rest keeps the moment it came to rest
        if last.is_some_and(|last| (place - last).abs() < 1e-6) {
            return;
        }
        // one which leaves an end in one step past it takes the moment of that step
        let from = last.unwrap_or(place);
        if place.min(from) < AT_THE_END {
            self.out[channel] = Some(now);
        }
        if place.max(from) > 1.0 - AT_THE_END {
            self.back[channel] = Some(now);
        }
    }

    fn lose(&mut self, channel: usize) {
        self.place[channel] = 0.0;
        self.out[channel] = None;
        self.back[channel] = None;
        self.last[channel] = None;
    }

    /// The moments as numbers for a shader: of the park and of the far end, -1000 where none is known.
    pub fn times(&self) -> [[f32; BLADES]; 2] {
        [self.out, self.back]
            .map(|side| side.map(|passed| passed.map_or(-1000.0, |passed| passed.time as f32)))
    }

    /// The insects the glasses at an end had met at those moments, -1 where that isn't known.
    pub fn met(&self, end: End) -> [[f32; BLADES]; 2] {
        let met = |passed: Option<Passed>| {
            passed
                .and_then(|passed| passed.met)
                .map_or(-1.0, |met| met[end] as f32)
        };
        [self.out, self.back].map(|side| side.map(met))
    }
}
