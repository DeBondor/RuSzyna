// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Sweep.h, world/Sweep.cpp
//! Models laid along curves (`node … sweep … endsweep`): platforms, fences, walls and bridges bent to follow the track.
//!
//! [`Sweeps::read`] takes them from the entries of a scenery, fills the gaps of their curves with the tracks which join them and
//! widens the structure gauge along them. [`Sweep::shapes`] makes the copies of one as plain triangles, and [`SweepShape::chunks`]
//! cuts these into pieces to be drawn. A scenery without sweeps costs a look at each of its entries and nothing more.

mod chunks;
mod copies;
mod curve;
mod definition;
mod gauge;
mod neighbours;
mod template;
#[cfg(test)]
mod tests;

pub use chunks::SweepChunk;
pub(crate) use copies::submodel_shape;
pub use copies::{SweepLook, SweepShape, SweepVertex};
pub use curve::{Sweep, SweepFrame};
pub use definition::{HeightAnchor, SideAnchor, SweepDefinition};
pub use gauge::Gauge;
pub use neighbours::Neighbours;
pub use template::FindModel;

use std::collections::HashSet;

use rsz_scenery::{Entry, Item};
use rsz_text::{Diagnostics, Files, Location};

use crate::words::{Described, describe};

/// The models a scenery lays along curves.
#[derive(Clone, Debug, Default)]
pub struct Sweeps {
    /// Each with its name and its place in the text, in the order of the scenery.
    pub all: Vec<Described<Sweep>>,
}

impl Sweeps {
    /// Reads them. `raise_cant` is that of the settings of the network: tracks are raised on a cant.
    pub fn read(entries: &[Entry], raise_cant: bool, diagnostics: &Diagnostics) -> Self {
        let is_sweep = |entry: &&Entry| matches!(&entry.item, Item::Other { kind, .. } if &**kind == "sweep");
        let mut names = HashSet::new();
        let read: Vec<Described<SweepDefinition>> = (entries.iter().filter(is_sweep))
            .filter_map(|entry| {
                describe(entry, diagnostics, |_, words, offset| {
                    Some(SweepDefinition::read(words, offset))
                })
            })
            .inspect(|own| {
                if own.name.is_some() && !names.insert(own.name.clone()) {
                    own.report("sweep", "there is another one of this name", diagnostics);
                }
            })
            .collect();
        if read.is_empty() {
            return Self::default();
        }
        let neighbours = Neighbours::new(entries);
        let all = read
            .into_iter()
            .map(|mut own| {
                neighbours.bridge(&mut own.what);
                Described {
                    name: own.name,
                    at: own.at,
                    what: Sweep::new(own.what, &neighbours, raise_cant),
                }
            })
            .collect();
        Self { all }
    }

    /// There are none.
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }
}

impl Described<Sweep> {
    /// [`Sweep::shapes`] of this one.
    pub fn shapes(
        &self,
        find: &FindModel<'_>,
        files: &dyn Files,
        diagnostics: &Diagnostics,
    ) -> Vec<SweepShape> {
        let nowhere = Location::new("", 0);
        let at = self.at.as_ref().unwrap_or(&nowhere);
        self.what.shapes(find, files, (self.name(), at), diagnostics)
    }
}
