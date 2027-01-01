// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/logicregions.cpp, world/worldlogiccache.cpp (statement_region)
//! Which region each thing of a scenery is of.

use std::collections::{BTreeSet, HashMap};

use rsz_core::glam::DVec3;
use rsz_track::{Network, Wires};

use super::Settings;
use crate::load::Models;

/// The side of a region \[m\].
pub(crate) const SIDE: f64 = 8192.0;
/// What lies farther out than this is of no region: it is no place.
const FAR: f64 = 1e9;

/// A square: its number to the east and to the south.
type Square = (i32, i32);

fn square_of(place: DVec3) -> Option<Square> {
    // false for what isn't a number
    let is_place = place.x.abs() < FAR && place.z.abs() < FAR;
    is_place.then(|| ((place.x / SIDE).floor() as i32, (place.z / SIDE).floor() as i32))
}

/// The regions of a scenery.
#[derive(Debug)]
pub(crate) struct Layout {
    settings: Settings,
    squares: HashMap<Square, usize>,
}

impl Layout {
    /// The first region which may be let go of. The one before it has what stands nowhere, and always stays.
    pub(crate) const RELEASABLE: usize = 1;

    /// Divides the tracks by the middle of each, the wires by that of theirs, and the models by where they stand.
    pub(crate) fn divide(
        settings: Settings,
        network: &mut Network,
        wires: &mut Wires,
        models: &mut Models,
    ) -> Self {
        let tracks = network
            .tracks()
            .iter()
            .filter_map(|track| square_of(track.middle));
        let spans = wires
            .wires()
            .iter()
            .filter_map(|wire| square_of(middle(wire.ends)));
        let stand = models.iter().filter_map(|model| square_of(model.position()));
        // in the order of the squares, so that a scenery always has the same numbers
        let all: BTreeSet<Square> = tracks.chain(spans).chain(stand).collect();
        let squares: HashMap<Square, usize> = all.into_iter().zip(Self::RELEASABLE..).collect();
        let layout = Self { settings, squares };
        network.divide(layout.count(), |track| layout.region_of(track.middle));
        wires.divide(layout.count(), |wire| layout.region_of(middle(wire.ends)));
        models.divide(layout.count(), |_, model| layout.region_of(model.position()));
        layout
    }

    /// Lets go of every region. Each is packed here once, for all who copy the tables.
    pub(crate) fn pack(&self, network: &mut Network, wires: &mut Wires, models: &mut Models) {
        for region in Self::RELEASABLE..self.count() {
            network.release_part(region);
            wires.release_part(region);
            models.release(region);
        }
    }

    pub(crate) fn settings(&self) -> Settings {
        self.settings
    }

    /// How many regions there are, with that of what stands nowhere.
    pub(crate) fn count(&self) -> usize {
        self.squares.len() + Self::RELEASABLE
    }

    /// The region of a place.
    pub(crate) fn region_of(&self, place: DVec3) -> usize {
        square_of(place)
            .and_then(|square| self.squares.get(&square))
            .map_or(0, |region| *region)
    }

    /// The regions these places are in, and those around each of them.
    pub(crate) fn near(&self, places: &[DVec3]) -> BTreeSet<usize> {
        let squares: BTreeSet<Square> = places.iter().filter_map(|place| square_of(*place)).collect();
        let around = squares.iter().flat_map(|(x, z)| {
            (-1..=1).flat_map(move |east| (-1..=1).map(move |south| (x + east, z + south)))
        });
        around
            .filter_map(|square| self.squares.get(&square).copied())
            .collect()
    }
}

fn middle(ends: [DVec3; 2]) -> DVec3 {
    0.5 * (ends[0] + ends[1])
}
