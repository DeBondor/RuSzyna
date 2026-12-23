// SPDX-License-Identifier: MPL-2.0
//! The vehicles with their skins, and the figures of them a train is put together by.

use std::collections::{BTreeMap, HashMap};

use rsz_core::End;
use rsz_text::Diagnostics;
use rsz_vehicle_def::fiz::{Category, Coupler, EngineKind, FizDef, read_fiz};
use rsz_vehicle_def::textures::{SkinInfo, VehicleDatabase, VehicleKind, picture_file, read_textures};
use rsz_vfs::{Vfs, VfsFile};
use serde::{Deserialize, Serialize};

use super::cache::{Kept, Work, bring_up_to_date};
use super::scenery::addon_of;
use super::search::Search;
use crate::text::plain;

/// What stands at one end of a vehicle.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EndFacts {
    /// The kinds of connection there are, as bits: see [`Coupling`](crate::train::Coupling).
    pub connections: u32,
    /// The kind of the control cable. Only vehicles of one kind work in multiple.
    pub control: String,
    /// The kind of the coupler: `screw`, `automatic`, `articulated`, `bare`, `chain` or `none`.
    pub coupler: String,
}

/// What an engine lives on. An electric and a diesel one can't work in multiple.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Traction {
    /// No engine, or one of steam, muscles and the like.
    #[default]
    None,
    /// Electricity from a wire or a rail.
    Electric,
    /// Diesel fuel.
    Diesel,
}

/// What the definition of a vehicle says about its driving.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Facts {
    /// Without a load, kg.
    pub mass: f64,
    /// Over the buffers, m.
    pub length: f64,
    /// km/h; 0 or less when it isn't given.
    pub max_speed: f64,
    /// The power of its engine, kW; 0 for a vehicle which is only pulled.
    pub power: f64,
    /// It has an engine of its own.
    pub powered: bool,
    /// What the engine lives on.
    pub traction: Traction,
    /// It goes by rail. The others are cars, ships and people.
    pub rail: bool,
    /// The loads it takes, in lower case.
    pub loads: Vec<String>,
    /// The most of a load, in the units of it.
    pub max_load: f32,
    /// The settings of the brake there are, as bits: G 1, P 2, R 4, Mg 8.
    pub brake_settings: u8,
    /// The front.
    pub front: EndFacts,
    /// The rear.
    pub rear: EndFacts,
}

impl Facts {
    fn of(def: &FizDef) -> Self {
        let end = |coupler: &Coupler| EndFacts {
            connections: coupler.allowed.0,
            control: coupler.control_type.clone(),
            coupler: format!("{:?}", coupler.kind).to_lowercase(),
        };
        let finite = |number: f64| if number.is_finite() { number } else { 0.0 };
        Self {
            mass: finite(def.body.empty_mass).max(0.0),
            length: finite(def.body.length).max(0.0),
            max_speed: finite(def.body.max_speed),
            power: finite(def.body.power),
            powered: def.engine.kind != EngineKind::None,
            traction: match def.engine.kind {
                EngineKind::ElectricSeriesMotor | EngineKind::ElectricInductionMotor => Traction::Electric,
                kind if kind.is_diesel() => Traction::Diesel,
                _ => Traction::None,
            },
            rail: matches!(def.body.category, Category::Train | Category::Unimog),
            loads: def
                .load
                .accepted
                .iter()
                .map(|load| load.name.to_lowercase())
                .collect(),
            max_load: if def.load.max.is_finite() {
                def.load.max.max(0.0)
            } else {
                0.0
            },
            brake_settings: def.brakes.available_delays.flags() as u8,
            front: end(&def.couplers[End::Front]),
            rear: end(&def.couplers[End::Rear]),
        }
    }
}

/// A skin with everything a list shows of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SkinEntry {
    /// Its name, as a scenery gives it.
    pub name: String,
    /// The class of vehicles it belongs to.
    pub group: String,
    /// Its picture, from the folder of the game, if it's there.
    pub picture: Option<String>,
    /// What it shows and who made it.
    pub info: Option<SkinInfo>,
}

/// A type of vehicle.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VehicleType {
    /// What tells it from others: the folder and the type in lower case, as `pkp/ep07_v1/303e`.
    pub id: String,
    /// Its folder in `dynamic/`, as a scenery gives it.
    pub folder: String,
    /// The name of its definition.
    pub model: String,
    /// What it is.
    pub kind: VehicleKind,
    /// Whether its author says that it can be driven.
    pub controllable: Option<bool>,
    /// The add-on it comes from. Nothing for those of the game.
    pub addon: Option<String>,
    /// How it drives. Nothing without a definition: the game leaves such a vehicle out.
    pub facts: Option<Facts>,
    /// Its skins.
    pub skins: Vec<SkinEntry>,
}

/// What of the vehicles is kept for the next start.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct VehicleCache {
    databases: Vec<Kept<VehicleDatabase>>,
    facts: Vec<Kept<Facts>>,
}

/// The vehicles of all layers.
#[derive(Debug, Default)]
pub(super) struct Vehicles {
    /// By their ids.
    pub types: BTreeMap<String, VehicleType>,
    /// The figures of everything which has a definition, by the id, also of what no `textures.txt` names.
    pub facts: HashMap<String, Facts>,
}

/// The id of a vehicle a scenery names by its folder and its definition.
pub fn vehicle_id(folder: &str, model: &str) -> String {
    let folder = folder.replace('\\', "/").trim_matches('/').to_lowercase();
    let model = model.replace('\\', "/").trim_matches('/').to_lowercase();
    if folder.is_empty() {
        model
    } else {
        format!("{folder}/{model}")
    }
}

/// Reads every `textures.txt` and every `.fiz` there is.
pub(super) fn list(vfs: &Vfs, cache: VehicleCache) -> (Vehicles, VehicleCache, Work) {
    let mut texts = Vec::new();
    let mut definitions = Vec::new();
    for file in vfs.walk("dynamic").into_iter().flatten() {
        let path = file.path();
        if path.file_name().eq_ignore_ascii_case("textures.txt") {
            // add-ons may bring one for the same folder, and each counts
            texts.extend(vfs.providers(path.as_str()));
        } else if path.extension() == Some("fiz") {
            definitions.push(file);
        }
    }
    let (databases, mut work) = bring_up_to_date_by_place(cache.databases, &texts, |file| {
        let folder = format!("{}/", file.path().parent());
        Some(read_textures(
            &folder,
            &file.read_limited(64 << 20).ok()?,
            &Diagnostics::default(),
        ))
    });
    let (facts, more) = bring_up_to_date(cache.facts, &definitions, |file| {
        let path = file.path();
        let folder = format!("{}/", path.parent());
        let def = read_fiz(vfs, &folder, path.file_name(), &Diagnostics::default()).ok()?;
        Some(Facts::of(&def))
    });
    work.add(more);

    let known: HashMap<String, Facts> = facts
        .iter()
        .filter_map(|(key, one)| {
            let id = key.strip_prefix("dynamic/")?.strip_suffix(".fiz")?;
            Some((id.to_owned(), one.value.clone()))
        })
        .collect();
    let mut types: BTreeMap<String, VehicleType> = BTreeMap::new();
    // the higher layers stand first, and what is there already stays
    for (file, database) in texts.iter().zip(&databases) {
        let Some(database) = database else {
            continue;
        };
        let addon = addon_of(file);
        for entry in database.value.vehicles.values() {
            let folder = entry.folder.trim_matches('/');
            let folder = folder.strip_prefix("dynamic/").unwrap_or(folder);
            let id = vehicle_id(folder, &entry.type_name);
            let found = types.entry(id.clone()).or_insert_with(|| VehicleType {
                facts: known.get(&id).cloned(),
                id,
                folder: folder.to_owned(),
                model: entry.type_name.clone(),
                addon: addon.clone(),
                ..VehicleType::default()
            });
            if found.kind == VehicleKind::Unknown {
                found.kind = entry.kind;
            }
            found.controllable = found.controllable.or(entry.controllable);
            for skin in &entry.skins {
                if found.skins.iter().all(|known| known.name != skin.name) {
                    found.skins.push(SkinEntry {
                        name: skin.name.clone(),
                        group: skin.group.clone(),
                        picture: skin
                            .picture
                            .as_ref()
                            .and_then(|name| Some(vfs.find(&picture_file(name))?.path().to_string())),
                        info: skin.info.clone(),
                    });
                }
            }
        }
    }
    // names in rules make entries of their own; without skins and a definition they are nothing to choose
    types.retain(|_, vehicle| !vehicle.skins.is_empty() || vehicle.facts.is_some());
    let cache = VehicleCache {
        databases: databases.into_iter().flatten().collect(),
        facts: facts.into_values().collect(),
    };
    (Vehicles { types, facts: known }, cache, work)
}

/// As [`bring_up_to_date`], for files several layers have, whose paths in the game are the same: in the order of `files`.
fn bring_up_to_date_by_place<T: Send + Sync>(
    kept: Vec<Kept<T>>,
    files: &[VfsFile],
    read: impl Fn(&VfsFile) -> Option<T> + Sync,
) -> (Vec<Option<Kept<T>>>, Work) {
    let mut by_layer: BTreeMap<&str, Vec<(usize, VfsFile)>> = BTreeMap::new();
    for (number, file) in files.iter().enumerate() {
        by_layer
            .entry(file.layer().id())
            .or_default()
            .push((number, file.clone()));
    }
    let mut kept: Vec<Kept<T>> = kept;
    let mut found: Vec<Option<Kept<T>>> = files.iter().map(|_| None).collect();
    let mut work = Work::default();
    for files in by_layer.into_values() {
        let places: std::collections::HashSet<_> = files.iter().map(|(_, file)| file.disk_path()).collect();
        let (ours, others) = kept.into_iter().partition(|one| places.contains(one.place()));
        kept = others;
        let list: Vec<VfsFile> = files.iter().map(|(_, file)| file.clone()).collect();
        let (mut values, more) = bring_up_to_date(ours, &list, &read);
        work.add(more);
        for (number, file) in files {
            if let Some(slot) = found.get_mut(number) {
                *slot = values.remove(file.path().key());
            }
        }
    }
    work.gone += kept.len();
    (found, work)
}

/// What to look for among the vehicles. Everything left out fits all.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VehicleQuery {
    /// Words, as [`Search`] takes them.
    pub search: String,
    /// Only of these kinds.
    pub kinds: Vec<VehicleKind>,
    /// Only of this class.
    pub group: Option<String>,
    /// Only of this add-on.
    pub addon: Option<String>,
    /// Only those one can drive.
    pub drivable: bool,
    /// How many to leave out from the beginning.
    pub skip: usize,
    /// The most to give; 0 for 100.
    pub limit: usize,
}

/// A skin which fits a query.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VehicleHit {
    /// Its vehicle.
    pub id: String,
    /// The folder of the vehicle in `dynamic/`.
    pub folder: String,
    /// The definition of the vehicle.
    pub model: String,
    /// What the vehicle is.
    pub kind: VehicleKind,
    /// The skin.
    pub skin: SkinEntry,
}

/// Some of the skins which fit, and how many there are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VehiclePage {
    /// All which fit, also those not given here.
    pub total: usize,
    /// Those asked for, by kind, class and name.
    pub hits: Vec<VehicleHit>,
}

impl VehicleType {
    /// Whether a player can drive it: the author says so, or it has an engine and nobody says anything.
    pub fn is_drivable(&self) -> bool {
        self.controllable.unwrap_or_else(|| {
            self.facts
                .as_ref()
                .is_some_and(|facts| facts.powered && facts.rail)
        })
    }
}

/// Finds skins.
pub(super) fn find(types: &BTreeMap<String, VehicleType>, query: &VehicleQuery) -> VehiclePage {
    let search = Search::parse(&query.search);
    let mut hits: Vec<(&VehicleType, &SkinEntry)> = types
        .values()
        .filter(|vehicle| query.kinds.is_empty() || query.kinds.contains(&vehicle.kind))
        .filter(|vehicle| query.addon.is_none() || vehicle.addon == query.addon)
        .filter(|vehicle| !query.drivable || vehicle.is_drivable())
        .flat_map(|vehicle| vehicle.skins.iter().map(move |skin| (vehicle, skin)))
        .filter(|(_, skin)| {
            query
                .group
                .as_ref()
                .is_none_or(|group| skin.group.eq_ignore_ascii_case(group))
        })
        .filter(|(vehicle, skin)| {
            let about = skin.info.as_ref();
            let texts = [
                skin.name.as_str(),
                &vehicle.id,
                &skin.group,
                about.map_or("", |info| &info.search),
            ]
            .map(plain);
            let texts = texts.each_ref().map(String::as_str);
            search.fits(&texts, about.and_then(|info| info.revision_year))
        })
        .collect();
    hits.sort_by_key(|(vehicle, skin)| (vehicle.kind, skin.group.to_lowercase(), &skin.name, &vehicle.id));
    let limit = if query.limit == 0 { 100 } else { query.limit };
    VehiclePage {
        total: hits.len(),
        hits: hits
            .into_iter()
            .skip(query.skip)
            .take(limit)
            .map(|(vehicle, skin)| VehicleHit {
                id: vehicle.id.clone(),
                folder: vehicle.folder.clone(),
                model: vehicle.model.clone(),
                kind: vehicle.kind,
                skin: skin.clone(),
            })
            .collect(),
    }
}
