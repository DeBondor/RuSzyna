// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/mmd.cpp in which models a vehicle has
//! The kinds of vehicles of a scenery: their definitions, and what the simulation has to know of their models.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use rsz_cab::{CabKit, CabParts};
use rsz_core::Rng;
use rsz_core::glam::DVec3;
use rsz_model::eu07m::Rigged;
use rsz_model::{LoadOptions, Model};
use rsz_text::Diagnostics;
use rsz_vehicle::world::{Identity, Stock, StockModels};
use rsz_vehicle_def::cab::{CabDef, CabModel, CabPlace};
use rsz_vehicle_def::mmd::Side as DoorSide;
use rsz_vehicle_def::{VehicleSource, read_vehicle};
use rsz_vfs::Vfs;
use rsz_walk::vehicle::Side;
use rsz_walk::{
    CabHint, DriverHint, PartRole, RawPart, VehicleHints, VehicleWalk, WalkConfig, build_vehicle,
};

/// What tells two kinds apart: the folder with its `/` at the end, the name of the files, and the skin, all in small letters.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KindKey {
    /// `dynamic/.../`.
    pub folder: String,
    /// The name of its files.
    pub type_name: String,
    /// The skin, `none` for that of the model.
    pub skin: String,
}

impl KindKey {
    /// Of a folder as a scenery has it, below `dynamic/`.
    pub fn new(folder: &str, type_name: &str, skin: Option<&str>) -> Self {
        let folder = folder.replace('\\', "/").to_lowercase();
        let folder = folder.trim_matches('/');
        let folder = folder.strip_prefix("dynamic/").unwrap_or(folder);
        Self {
            folder: if folder.is_empty() {
                "dynamic/".to_owned()
            } else {
                format!("dynamic/{folder}/")
            },
            type_name: type_name.to_lowercase(),
            skin: skin.unwrap_or("none").to_lowercase(),
        }
    }

    /// Of a vehicle of a scenery.
    pub fn of(vehicle: &rsz_scenery::Vehicle) -> Self {
        Self::new(&vehicle.folder, &vehicle.definition, vehicle.skin.as_deref())
    }

    /// Of a vehicle in a saved state.
    pub fn of_identity(identity: &Identity) -> Self {
        Self::new(&identity.folder, &identity.type_name, identity.skin.as_deref())
    }
}

/// A kind of vehicles.
pub struct Kind {
    /// Its key.
    pub key: KindKey,
    /// Its definition, and the parts of its models which move.
    pub stock: Arc<Stock>,
    files: Vfs,
    cabs: OnceLock<Arc<CabKit>>,
    walk: OnceLock<Arc<VehicleWalk>>,
}

impl std::fmt::Debug for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Kind")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

/// Why a kind can't be had.
#[derive(Debug, thiserror::Error)]
pub enum KindError {
    /// Its definition can't be read.
    #[error("{0}")]
    Files(#[from] std::io::Error),
    /// No vehicle comes of its definition.
    #[error("{0}")]
    Definition(String),
}

fn model_path(files: &Vfs, folder: &str, name: &str) -> Option<String> {
    let name = name.replace('\\', "/").to_lowercase();
    let name = name.trim_start_matches('/').trim_end_matches('#');
    let stem = name
        .strip_suffix(".t3d")
        .or_else(|| name.strip_suffix(".e3d"))
        .or_else(|| name.strip_suffix(".ng3d"))
        .unwrap_or(name);
    if stem.is_empty() || stem == "none" {
        return None;
    }
    let path = format!("{folder}{stem}");
    let is_there = |ending: &str| files.find(&format!("{path}.{ending}")).is_some();
    (is_there("ng3d") || is_there("e3d") || is_there("t3d")).then_some(path)
}

/// The file of a model, for whoever looks for a name in it.
fn bytes_of(files: &Vfs, folder: &str, name: &str) -> Option<Vec<u8>> {
    let path = model_path(files, folder, name)?;
    let endings = ["ng3d", "e3d", "t3d"];
    let file = endings
        .iter()
        .find_map(|ending| files.find(&format!("{path}.{ending}")))?;
    file.read().ok()
}

fn load_model(files: &Vfs, path: &str) -> Option<Model> {
    Some(load_rigged(files, path)?.model)
}

fn load_rigged(files: &Vfs, path: &str) -> Option<Rigged> {
    // every submodel may move: which do is found out afterwards
    let options = LoadOptions::vehicle(&|_| true);
    Rigged::load(files, path, &options, &Diagnostics::default())
        .inspect_err(|error| tracing::warn!("{error}"))
        .ok()
}

impl Kind {
    /// Reads the definition of a kind, and its models to find what moves of them. Without `with_models`, as on a server which nobody
    /// looks at, every part the definition names is taken to be there.
    pub fn read(
        files: &Vfs,
        key: &KindKey,
        with_models: bool,
        diagnostics: &Diagnostics,
    ) -> Result<Self, KindError> {
        // a file may draw what it includes: the same for the same kind every time
        let mut random = Rng::named(0, &format!("{}{}", key.folder, key.type_name));
        let source = VehicleSource {
            folder: &key.folder,
            type_name: &key.type_name,
            name: &key.type_name,
            skin: &key.skin,
        };
        let mut definition = read_vehicle(files, source, Some(&mut random), diagnostics)?;
        rsz_vehicle::own_wipers::complete(&mut definition, &key.folder, |name| {
            bytes_of(files, &key.folder, name)
        });
        let of = |name: &str| load_rigged(files, &model_path(files, &key.folder, name)?);
        let main = with_models.then(|| of(&definition.mmd.models.main)).flatten();
        let interior = main
            .as_ref()
            .and_then(|_| of(definition.mmd.models.interior.as_deref()?));
        let pantographs = &definition.mmd.models.pantographs;
        if let (Some(main), Some(prefix)) = (&main, &pantographs.clips) {
            for number in 1..=definition.mmd.models.animations.pantographs {
                let name = format!("{prefix}{number}");
                if main.rig.clip(&name).is_none() {
                    tracing::warn!(
                        "{}: its model has no clip \"{name}\" for a pantograph",
                        key.type_name
                    );
                }
            }
        }
        let models = main.as_ref().map(|main| StockModels {
            main: &main.model,
            interior: interior.as_ref().map(|interior| &interior.model),
            rig: Some(&main.rig),
        });
        let stock =
            Stock::new(definition, models).map_err(|error| KindError::Definition(error.to_string()))?;
        Ok(Self {
            key: key.clone(),
            stock,
            files: files.clone(),
            cabs: OnceLock::new(),
            walk: OnceLock::new(),
        })
    }

    /// The model of a cab, where it has one of its own.
    fn cab_model(&self, place: CabPlace) -> Option<String> {
        let mmd = &self.stock.mmd;
        let own = mmd.cabs.get(place).and_then(|cab| match &cab.model {
            CabModel::File(name) => Some(name.as_str()),
            _ => None,
        });
        let named = match place {
            CabPlace::Front => &mmd.internal.cab_models.front,
            CabPlace::Middle => &mmd.internal.cab_models.middle,
            CabPlace::Rear => &mmd.internal.cab_models.rear,
        };
        own.or(named.as_deref())
            .and_then(|name| model_path(&self.files, &self.key.folder, name))
    }

    fn parts_of(
        &self,
        place: CabPlace,
        cab: &CabDef,
        interior: Option<&Model>,
        outside: Option<&Model>,
    ) -> CabParts {
        let own = self
            .cab_model(place)
            .and_then(|path| load_model(&self.files, &path));
        let own = match &cab.model {
            CabModel::Vehicle => own.as_ref().or(outside),
            _ => own.as_ref(),
        };
        if own.is_none() && outside.is_none() {
            return CabParts::everything();
        }
        CabParts::of_vehicle(own, interior, outside)
    }

    /// Its cabs. The first call reads their models, which takes some tenths of a second.
    pub fn cabs(&self) -> &Arc<CabKit> {
        self.cabs.get_or_init(|| {
            let mmd = &self.stock.mmd;
            let of = |name: &str| {
                let path = model_path(&self.files, &self.key.folder, name)?;
                load_model(&self.files, &path)
            };
            let outside = of(&mmd.models.main);
            let interior = mmd.models.interior.as_deref().and_then(of);
            CabKit::new(mmd, |place, cab| {
                self.parts_of(place, cab, interior.as_ref(), outside.as_ref())
            })
        })
    }

    /// Whether [`Kind::walk`] is worked out already.
    pub fn has_walk(&self) -> bool {
        self.walk.get().is_some()
    }

    /// Where one can walk in it and what is within reach. The first call works it out of the models, which takes a second for a large
    /// one.
    pub fn walk(&self) -> &Arc<VehicleWalk> {
        self.walk.get_or_init(|| Arc::new(self.build_walk()))
    }

    /// Another form than the models have, from a cache.
    pub fn set_walk(&self, walk: Arc<VehicleWalk>) -> bool {
        self.walk.set(walk).is_ok()
    }

    fn walk_config(&self) -> WalkConfig {
        let name = format!("{}{}.walk.toml", self.key.folder, self.key.type_name);
        let text = self.files.find(&name).and_then(|file| file.read().ok());
        let Some(text) = text else {
            return WalkConfig::default();
        };
        WalkConfig::parse(&name, &String::from_utf8_lossy(&text))
            .inspect_err(|error| tracing::warn!("{error}"))
            .unwrap_or_default()
    }

    fn build_walk(&self) -> VehicleWalk {
        let mmd = &self.stock.mmd;
        let mut wanted = vec![(
            PartRole::Exterior,
            model_path(&self.files, &self.key.folder, &mmd.models.main),
        )];
        let interior = mmd.models.interior.as_deref();
        wanted.push((
            PartRole::Interior,
            interior.and_then(|name| model_path(&self.files, &self.key.folder, name)),
        ));
        for (number, place) in [(0, CabPlace::Middle), (1, CabPlace::Front), (2, CabPlace::Rear)] {
            wanted.push((PartRole::Cab(number), self.cab_model(place)));
        }
        let mut seen = HashSet::new();
        let mut pieces: Vec<Piece> = Vec::new();
        for (role, path) in wanted {
            // one model may hold the cabs of both ends
            let Some(path) = path.filter(|path| seen.insert(path.clone())) else {
                continue;
            };
            if let Some(model) = load_model(&self.files, &path) {
                pieces.extend(pieces_of(&model, role));
            }
        }
        let parts: Vec<RawPart<'_>> = pieces
            .iter()
            .map(|piece| RawPart {
                name: &piece.name,
                role: piece.role,
                points: &piece.points,
                indices: &piece.indices,
            })
            .collect();
        let (walk, report) = build_vehicle(&parts, &self.hints(), &self.walk_config());
        for note in &report.notes {
            tracing::debug!(kind = %self.key.type_name, "{note:?}");
        }
        walk
    }

    /// Width, height and length \[m\].
    pub fn size(&self) -> DVec3 {
        let body = &self.stock.definition.fiz.body;
        let sound = |value: f64, usual: f64| {
            if value.is_finite() && value > 0.1 {
                value
            } else {
                usual
            }
        };
        DVec3::new(
            sound(body.width, 3.0),
            sound(body.height, 4.0),
            sound(body.length, 10.0),
        )
    }

    fn hints(&self) -> VehicleHints {
        let mmd = &self.stock.mmd;
        let mut hints = VehicleHints {
            size: Some(self.size()),
            door_prefix: mmd.models.doors.clone(),
            ..VehicleHints::default()
        };
        let point = |place: [f32; 3]| DVec3::new(place[0].into(), place[1].into(), place[2].into());
        for (cab, definition) in [(1, &mmd.cabs.front), (2, &mmd.cabs.rear), (0, &mmd.cabs.middle)] {
            let Some(definition) = definition else { continue };
            hints.cabs.push(CabHint {
                cab,
                min: point(definition.room[0]),
                max: point(definition.room[1]),
            });
            if let Some(eyes) = definition.eyes() {
                hints.drivers.push(DriverHint {
                    cab,
                    eyes: point(eyes),
                });
            }
        }
        let doors = mmd.locations.doors.iter().map(|door| {
            let side = match door.side {
                DoorSide::Left => Side::Left,
                DoorSide::Right => Side::Right,
            };
            (f64::from(door.place[2]), side)
        });
        hints.doors = doors.collect();
        hints
    }
}

/// A submodel with its triangles.
struct Piece {
    /// The names from the root down to it.
    name: String,
    role: PartRole,
    points: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

fn pieces_of(model: &Model, role: PartRole) -> Vec<Piece> {
    let mut names: Vec<String> = Vec::with_capacity(model.len());
    for (_, submodel) in model.iter() {
        let own = submodel.name.to_ascii_lowercase();
        let above = submodel.parent().and_then(|parent| names.get(parent.index()));
        names.push(match above {
            Some(above) => format!("{above}/{own}"),
            None => own,
        });
    }
    let parts = model.parts(|submodel| submodel.visible && submodel.drawn_at(0.0));
    parts
        .iter()
        .map(|part| Piece {
            name: names.get(part.id.index()).cloned().unwrap_or_default(),
            role,
            points: part.positions().iter().map(|point| point.to_array()).collect(),
            indices: part.geometry.indices().to_vec(),
        })
        .collect()
}

/// All kinds there are, read when they are first asked for. Shared by the simulations of one scenery.
pub struct Depot {
    files: Vfs,
    with_models: bool,
    kinds: Mutex<HashMap<KindKey, Option<Arc<Kind>>>>,
}

impl std::fmt::Debug for Depot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Depot")
            .field("kinds", &self.len())
            .finish_non_exhaustive()
    }
}

impl Depot {
    /// An empty one.
    pub fn new(files: Vfs, with_models: bool) -> Self {
        Self {
            files,
            with_models,
            kinds: Mutex::default(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<KindKey, Option<Arc<Kind>>>> {
        self.kinds.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How many kinds were read.
    pub fn len(&self) -> usize {
        self.lock().values().flatten().count()
    }

    /// Whether none was read.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// All kinds read so far, by their keys.
    pub fn all(&self) -> Vec<Arc<Kind>> {
        let mut all: Vec<_> = self.lock().values().flatten().cloned().collect();
        all.sort_by(|one, other| one.key.cmp(&other.key));
        all
    }

    /// A kind, read now if it wasn't yet. None for one whose files are missing or make no sense: the diagnostics say why, once.
    pub fn kind(&self, key: &KindKey, diagnostics: &Diagnostics) -> Option<Arc<Kind>> {
        if let Some(known) = self.lock().get(key) {
            return known.clone();
        }
        // read without the lock: others are read beside it
        let read = Kind::read(&self.files, key, self.with_models, diagnostics)
            .inspect_err(|error| {
                let at = rsz_text::Location::new(format!("{}{}.fiz", key.folder, key.type_name), 0);
                diagnostics.report(rsz_text::Severity::Error, at, error.to_string());
            })
            .ok()
            .map(Arc::new);
        self.lock().entry(key.clone()).or_insert(read).clone()
    }

    /// The kind with a definition, of those which were read.
    pub fn of_stock(&self, stock: &Arc<Stock>) -> Option<Arc<Kind>> {
        self.lock()
            .values()
            .flatten()
            .find(|kind| Arc::ptr_eq(&kind.stock, stock))
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_is_the_same_however_it_is_written() {
        let one = KindKey::new("PKP\\Ep07_v1", "303E", None);
        assert_eq!(one.folder, "dynamic/pkp/ep07_v1/");
        assert_eq!(one, KindKey::new("dynamic/pkp/ep07_v1/", "303e", Some("none")));
        assert_eq!(KindKey::new("", "a", None).folder, "dynamic/");
        assert_ne!(one, KindKey::new("pkp/ep07_v1", "303e", Some("ep07-424")));
    }
}
