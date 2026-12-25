// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Track.cpp (snow_at)
//! What is left of the snow on a track by the trains, for the physics and for whoever draws it.

use std::collections::BTreeMap;

use rsz_core::TrackId;

use crate::network::Network;
use crate::num::clamp;
use crate::state::Snowfall;

/// The snow gets so much higher on a track sunk in the snow around it.
const DRIFT: f64 = 1.5;

/// How far a track was cleared of its snow.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cleared {
    /// What had been brought ([`Snowfall::brought`]) when the whole track was last cleared, metres.
    pub whole: f64,
    /// The stretch of a passage which did not go all along it: from, to, and what had been brought then, metres.
    pub stretch: Option<[f64; 3]>,
}

impl Cleared {
    /// The depth of the snow at a distance, metres. `slack`: how far off the end of a cleared stretch is still cleared.
    pub fn depth(&self, distance: f64, slack: f64, snow: &Snowfall) -> f64 {
        let cleared = self
            .stretch
            .filter(|[from, to, _]| distance >= from - slack && distance <= to + slack)
            .map_or(self.whole, |[_, _, brought]| brought);
        clamp(
            snow.brought - cleared,
            0.0,
            snow.depth * (1.0 + DRIFT * snow.drift),
        )
    }
}

impl Network {
    /// The tracks trains have cleared of snow; no vehicle went over the others since the start.
    pub fn swept(&self) -> BTreeMap<TrackId, Cleared> {
        let of = |index: &u32| {
            let live = self.live.get(*index as usize)?;
            Some((TrackId::from(*index as usize), live.passages.cleared()))
        };
        self.swept.iter().filter_map(of).collect()
    }

    /// Another number whenever a track was cleared.
    pub fn sweeps(&self) -> u64 {
        self.sweeps
    }

    /// Finds the cleared tracks among the states, after these were put back.
    pub(crate) fn find_swept(&mut self) {
        let is_swept = |(index, live): (usize, &crate::TrackState)| {
            (live.passages.cleared() != Cleared::default()).then_some(index as u32)
        };
        self.swept = self.live.iter().enumerate().filter_map(is_swept).collect();
        self.sweeps += 1;
    }
}
