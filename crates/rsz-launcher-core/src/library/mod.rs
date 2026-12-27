// SPDX-License-Identifier: MPL-2.0
//! What there is to drive: the sceneries with their trains, and the vehicles with their skins, of the game and of the
//! add-ons together.
//!
//! Everything is read on all processors, and what was read of a file is kept until the file changes, so that a launcher has
//! its lists at once from the second start on.

mod cache;
mod local;
mod photos;
mod pictures;
mod scenery;
mod search;
mod shelves;
pub(crate) mod stored;
mod vehicles;

use std::collections::BTreeMap;

use rsz_text::Diagnostics;
use rsz_vehicle_def::load::{DEFAULT_LOAD_WEIGHT, LOAD_WEIGHTS_FILE, read_load_weights};
use rsz_vfs::{UserDir, Vfs};
use serde::{Deserialize, Serialize};

pub use local::LocalText;
pub use photos::{Photo, Subject, photo_for, photos};
pub use pictures::picture;
pub use rsz_vehicle_def::textures::{Part, SkinInfo, VehicleKind};
pub(crate) use scenery::addon_of;
pub use scenery::{Document, Scenery, Train};
pub use search::Search;
pub use shelves::{UnitPart, VehicleHit, VehiclePage, VehicleQuery, VehicleSeries};
pub use vehicles::{EndFacts, Facts, SkinEntry, Traction, VehicleType, vehicle_id};

/// Changed with every change of what is kept, together with the version of the crate.
const MAGIC: &str = concat!("RSZLIB 3 ", env!("CARGO_PKG_VERSION"), "\n");

/// What is kept for the next start.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Cache {
    sceneries: scenery::SceneryCache,
    vehicles: vehicles::VehicleCache,
}

/// How a library was made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryWork {
    /// How many files it is made from.
    pub files: usize,
    /// How many of them had to be read, the rest being the same as the last time.
    pub read: usize,
}

/// Everything there is to drive.
#[derive(Debug, Default)]
pub struct Library {
    /// By their files.
    pub sceneries: Vec<Scenery>,
    vehicles: vehicles::Vehicles,
    weights: BTreeMap<String, f32>,
    /// How it was made.
    pub work: LibraryWork,
}

impl Library {
    /// Reads the game and the add-ons on it. What is kept in `cache` saves nearly all of the work.
    pub fn load(vfs: &Vfs, cache: &UserDir) -> Self {
        let kept: Cache = cache::load(cache, "library.bin", MAGIC).unwrap_or_default();
        let ((sceneries, scenery_cache, mut work), (vehicles, vehicle_cache, more)) = rayon::join(
            || scenery::list(vfs, kept.sceneries),
            || vehicles::list(vfs, kept.vehicles),
        );
        work.add(more);
        if work.changed() {
            let kept = Cache {
                sceneries: scenery_cache,
                vehicles: vehicle_cache,
            };
            cache::store(cache, "library.bin", MAGIC, &kept);
        }
        Self {
            sceneries,
            vehicles,
            weights: read_load_weights(vfs, LOAD_WEIGHTS_FILE, &Diagnostics::default()).unwrap_or_default(),
            work: LibraryWork {
                files: work.files,
                read: work.read,
            },
        }
    }

    /// The scenery of a file, with or without its ending.
    pub fn scenery(&self, file: &str) -> Option<&Scenery> {
        let wanted = file.trim().to_lowercase();
        let wanted = wanted.strip_prefix("scenery/").unwrap_or(&wanted);
        self.sceneries.iter().find(|scenery| {
            let file = scenery.file.to_lowercase();
            file == wanted || file.strip_suffix(".scn") == Some(wanted)
        })
    }

    /// All types of vehicles a `textures.txt` names, by their ids.
    pub fn vehicles(&self) -> &BTreeMap<String, VehicleType> {
        &self.vehicles.types
    }

    /// The figures of a vehicle, also of one no `textures.txt` names.
    pub fn facts(&self, folder: &str, model: &str) -> Option<&Facts> {
        self.vehicles.facts.get(&vehicle_id(folder, model))
    }

    /// The series a vehicle belongs to, as `EP07`: the class its skin is listed under, else the name of its definition.
    /// Qualifications are counted by it.
    pub fn series(&self, folder: &str, model: &str, skin: Option<&str>) -> String {
        let skins = self
            .vehicles
            .types
            .get(&vehicle_id(folder, model))
            .map(|vehicle| vehicle.skins.as_slice());
        let skins = skins.unwrap_or_default();
        let own = skin.and_then(|skin| skins.iter().find(|known| known.name.eq_ignore_ascii_case(skin)));
        let class = own
            .or(skins.first())
            .map(|skin| skin.group.trim())
            .filter(|class| !class.is_empty());
        class.unwrap_or(model).to_uppercase()
    }

    /// Finds skins.
    pub fn find_vehicles(&self, query: &VehicleQuery) -> VehiclePage {
        shelves::find(&self.vehicles.types, query)
    }

    /// The series the vehicles which fit are of, by kind and name.
    pub fn vehicle_series(&self, query: &VehicleQuery) -> Vec<VehicleSeries> {
        shelves::series(&self.vehicles.types, query)
    }

    /// The classes of vehicles, and how many skins each has.
    pub fn groups(&self) -> BTreeMap<String, usize> {
        let mut groups = BTreeMap::new();
        for skin in self.vehicles.types.values().flat_map(|vehicle| &vehicle.skins) {
            *groups.entry(skin.group.clone()).or_default() += 1;
        }
        groups
    }

    /// What a unit of a load weighs, kg. The table of the game has only those which aren't counted in tonnes.
    pub fn load_weight(&self, kind: &str) -> f32 {
        self.weights
            .get(&kind.to_lowercase())
            .copied()
            .unwrap_or(DEFAULT_LOAD_WEIGHT)
    }

    /// For tests: a library of the figures given.
    #[cfg(test)]
    pub(crate) fn made_up(facts: Vec<(&str, Facts)>, weights: &[(&str, f32)]) -> Self {
        let facts = facts
            .into_iter()
            .map(|(id, facts)| (id.to_owned(), facts))
            .collect();
        Self {
            vehicles: vehicles::Vehicles {
                facts,
                ..Default::default()
            },
            weights: weights
                .iter()
                .map(|(name, weight)| ((*name).to_owned(), *weight))
                .collect(),
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests;
