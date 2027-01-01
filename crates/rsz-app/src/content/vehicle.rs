// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/mmd.cpp in which models a vehicle has
//! The vehicles: which files each has, and the form people walk in.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use rsz_core::Rng;
use rsz_core::glam::DVec3;
use rsz_scenery::Load;
use rsz_text::Diagnostics;
use rsz_vehicle::own_wipers;
use rsz_vehicle_def::cab::{CabModel, Motion, Shows};
use rsz_vehicle_def::mmd::{DoorPlace, Side as DoorSide};
use rsz_vehicle_def::{VehicleDef, VehicleSource, read_vehicle};
use rsz_vfs::Vfs;
use rsz_walk::vehicle::Side;
use rsz_walk::{
    BuildReport, CabHint, DriverHint, PartRole, RawPart, VehicleHints, VehicleWalk, WalkConfig, build_vehicle,
};

use crate::content::knob;
use crate::content::materials::Materials;
use crate::content::models::{LoadedModel, ModelShelf, Purpose, load};
use crate::world::scene::VehicleModel;

/// Vehicles which look the same: one definition, one skin, one load. Shared by all of them.
#[derive(Debug)]
pub struct VehicleKind {
    /// The folder, `dynamic/.../`.
    pub folder: String,
    /// The name of its files.
    pub type_name: String,
    /// The skin, nothing for that of the model.
    pub skin: Option<String>,
    /// What it carries.
    pub load: Option<Load>,
    /// How it drives, looks and sounds.
    pub def: VehicleDef,
    /// Its models: the paths without their extensions, those which are there. Those of its loads are in `loads`.
    pub models: Vec<(VehicleModel, String)>,
    /// The model of each load it can carry, by the name of that; an empty name is the vehicle without any.
    pub(crate) loads: BTreeMap<String, String>,
    /// A number for the names of all that moves in it. Two kinds may have one file for a model, and move other parts of it.
    pub(crate) marks: u64,
}

/// The parts of vehicles which move or are lit, by what their names begin with. They stay apart from what is around them.
const MOVING: [&str; 27] = [
    "wheel",
    "axle",
    "door",
    "drzwi",
    "pant",
    "mirror",
    "wiper",
    "bogie",
    "boogie",
    "wozek",
    "light",
    "headlamp",
    "endsign",
    "endtab",
    "coupler",
    "hose",
    "cab0",
    "cab1",
    "cab2",
    "corridor",
    "compartment",
    "driver",
    "headdriver",
    "reardriver",
    "destin",
    "buffer",
    "step",
];

/// The hands of the clock of a cab.
const CLOCK: [&str; 3] = ["clockshand", "clockmhand", "clockhhand"];

fn file(files: &Vfs, folder: &str, name: &str) -> Option<String> {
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
    let there = |extension: &str| files.find(&format!("{path}.{extension}")).is_some();
    (there("ng3d") || there("e3d") || there("t3d")).then_some(path)
}

impl VehicleKind {
    /// The control a submodel of a cab belongs to, by the name of either: with an ending for its state or without.
    pub fn control_at(&self, submodel: &str) -> Option<Shows> {
        let bare = |name: &str| {
            let name = name.to_lowercase();
            let ending = ["_on", "_off"]
                .into_iter()
                .find_map(|ending| name.strip_suffix(ending));
            ending.map_or(name.clone(), str::to_owned)
        };
        let cabs = &self.def.mmd.cabs;
        let all = [&cabs.front, &cabs.middle, &cabs.rear].into_iter().flatten();
        let wanted = bare(submodel);
        all.flat_map(|cab| &cab.controls)
            .find(|control| bare(&control.gauge.submodel) == wanted)
            .map(|control| control.shows)
    }

    /// Reads the definition of a vehicle of a scenery and finds its models. `name` is its own, for the files which ask for it.
    pub fn read(
        files: &Vfs,
        vehicle: &rsz_scenery::Vehicle,
        diagnostics: &Diagnostics,
    ) -> std::io::Result<Self> {
        let folder = format!("dynamic/{}/", vehicle.folder.replace('\\', "/").trim_matches('/'));
        let name = vehicle.node.name.as_deref().unwrap_or("none");
        // a file may draw what it includes: the same for the same vehicle every time
        let mut random = Rng::named(0, name);
        let source = VehicleSource {
            folder: &folder,
            type_name: &vehicle.definition,
            name,
            skin: vehicle.skin.as_deref().unwrap_or("none"),
        };
        let mut def = read_vehicle(files, source, Some(&mut random), diagnostics)?;
        own_wipers::complete(&mut def, &folder, |name| {
            let path = file(files, &folder, name)?;
            let endings = ["ng3d", "e3d", "t3d"];
            let model = endings
                .iter()
                .find_map(|ending| files.find(&format!("{path}.{ending}")))?;
            model.read().ok()
        });
        let mut kind = Self {
            type_name: vehicle.definition.to_string(),
            skin: vehicle.skin.as_ref().map(ToString::to_string),
            load: vehicle.load.clone().filter(|load| load.count > 0),
            models: Vec::new(),
            loads: BTreeMap::new(),
            folder,
            marks: marks_of(&def),
            def,
        };
        kind.models = kind.find_models(files, &mut random);
        kind.loads = kind.find_loads(files, &mut random);
        Ok(kind)
    }

    fn find_models(&self, files: &Vfs, random: &mut Rng) -> Vec<(VehicleModel, String)> {
        let mmd = &self.def.mmd;
        let mut wanted: Vec<(VehicleModel, Vec<String>)> =
            vec![(VehicleModel::Main, vec![mmd.models.main.clone()])];
        wanted.extend(
            mmd.models
                .interior
                .iter()
                .map(|name| (VehicleModel::Interior, vec![name.clone()])),
        );
        let internal = &mmd.internal.cab_models;
        let cabs = [
            (0, &internal.middle, &mmd.cabs.middle),
            (1, &internal.front, &mmd.cabs.front),
            (2, &internal.rear, &mmd.cabs.rear),
        ];
        for (number, named, cab) in cabs {
            let own = cab.as_ref().and_then(|cab| match &cab.model {
                CabModel::File(name) => Some(name.clone()),
                _ => None,
            });
            let names: Vec<String> = own.into_iter().chain(named.clone()).collect();
            if !names.is_empty() {
                wanted.push((VehicleModel::Cab(number), names));
            }
        }
        for (number, choice) in mmd.models.attachments.iter().enumerate().take(256) {
            let name = choice.pick(random).map(str::to_owned);
            wanted.push((VehicleModel::Attachment(number as u8), name.into_iter().collect()));
        }
        let mut found: Vec<(VehicleModel, String)> = Vec::new();
        for (which, names) in wanted {
            let path = names.iter().find_map(|name| file(files, &self.folder, name));
            if let Some(path) = path {
                // some coaches name their interior as a cab as well, and one model may hold the cabs of both ends
                let cab = matches!(which, VehicleModel::Cab(_));
                if !(cab && found.iter().any(|(_, known)| *known == path)) {
                    found.push((which, path));
                }
            }
        }
        found
    }

    /// Passengers get in and coal is tipped out while the game runs, so the models of all loads are found at once.
    fn find_loads(&self, files: &Vfs, random: &mut Rng) -> BTreeMap<String, String> {
        let accepted = self.def.fiz.load.accepted.iter().map(|load| load.name.as_str());
        let given = self.load.iter().map(|load| &*load.kind);
        let mut found = BTreeMap::new();
        for load in accepted.chain(given).chain([""]) {
            let load = load.to_lowercase();
            if found.contains_key(&load) {
                continue;
            }
            let names = self.def.mmd.models.load_models(&self.type_name, &load);
            let path = names
                .iter()
                .find_map(|choice| file(files, &self.folder, choice.pick(random)?));
            if let Some(path) = path {
                found.insert(load, path);
            }
        }
        found
    }

    /// The model of what the vehicle carries now, by its name; an empty vehicle may have one as well.
    pub fn model_of_load(&self, load: Option<&str>) -> Option<&str> {
        let load = load.unwrap_or_default().to_lowercase();
        self.loads.get(&load).map(String::as_str)
    }

    /// What a model of it is kept under: its path, and what this kind moves in it.
    pub fn name_of(&self, path: &str) -> String {
        format!("{path}|{:x}", self.marks)
    }

    /// Whether a model is that of a load.
    pub fn is_load(&self, path: &str) -> bool {
        self.loads.values().any(|own| own == path) && !self.models.iter().any(|(_, own)| own == path)
    }

    /// Metres over the buffers.
    pub fn length(&self) -> f64 {
        let length = self.def.fiz.body.length;
        if length.is_finite() && length > 0.0 {
            length
        } else {
            10.0
        }
    }

    /// Width and height, metres.
    pub fn cross(&self) -> (f64, f64) {
        let body = &self.def.fiz.body;
        let sound = |value: f64, usual: f64| {
            if value.is_finite() && value > 0.1 {
                value
            } else {
                usual
            }
        };
        (sound(body.width, 3.0), sound(body.height, 4.0))
    }

    /// Between the pivots of its bogies, or its outer axles, metres.
    pub fn axle_distance(&self) -> f64 {
        let wheels = &self.def.fiz.wheels;
        let distance = wheels.bogie_distance.max(wheels.bogie_axle_distance);
        let length = self.length();
        if distance.is_finite() {
            distance.clamp(0.2_f64.min(length), (length - 0.2).max(0.2))
        } else {
            length * 0.7
        }
    }

    /// A box to walk around, until the real form is known.
    pub fn solid(&self) -> VehicleWalk {
        let (width, height) = self.cross();
        VehicleWalk::solid(self.length(), width, 0.3, height)
    }

    /// Whether something may move or light a submodel of the vehicle.
    pub fn moves(&self, name: &str) -> bool {
        let name = name.to_ascii_lowercase();
        if name.ends_with("_on")
            || name.ends_with("_off")
            || MOVING.iter().any(|start| name.starts_with(start))
            || self.is_in_cab(&name)
        {
            return true;
        }
        let models = &self.def.mmd.models;
        let wipers = models
            .wipers
            .iter()
            .flat_map(|wiper| [&wiper.arm, &wiper.second_arm, &wiper.blade]);
        let named = [
            &models.wheels,
            &models.pendulums,
            &models.doors,
            &models.door_steps,
            &models.mirrors,
            &models.brake_mode,
            &models.load_mode,
            &models.pantographs.shoes,
            &models.steam_rods.pistons,
            &models.steam_rods.connecting,
            &models.steam_rods.links,
            &models.steam_rods.eccentric,
            &models.steam_rods.coupling,
            &models.fire,
        ];
        let arms = models
            .pantographs
            .lower_arms
            .iter()
            .chain(&models.pantographs.upper_arms);
        named
            .into_iter()
            .chain(arms)
            .chain(wipers)
            .flatten()
            .any(|start| !start.is_empty() && name.starts_with(&start.to_ascii_lowercase()))
            || models
                .slotted_levers
                .iter()
                .any(|lever| lever.name.eq_ignore_ascii_case(&name))
    }

    /// Whether it is a control, a needle or a lamp of a cab. The files of many cabs don't mark them as moving.
    fn is_in_cab(&self, name: &str) -> bool {
        let cabs = &self.def.mmd.cabs;
        let mut cabs = [&cabs.front, &cabs.middle, &cabs.rear].into_iter().flatten();
        cabs.any(|cab| {
            let controls = cab.controls.iter().map(|control| &control.gauge.submodel);
            let lamps = cab.lamps.iter().map(|lamp| &lamp.button.submodel);
            controls.chain(lamps).any(|own| own.eq_ignore_ascii_case(name))
                || cab.has_clock && CLOCK.iter().any(|hand| hand.eq_ignore_ascii_case(name))
        })
    }

    fn hints(&self) -> VehicleHints {
        let (width, height) = self.cross();
        let mmd = &self.def.mmd;
        let mut hints = VehicleHints {
            size: Some(DVec3::new(width, height, self.length())),
            door_prefix: mmd.models.doors.clone(),
            ..VehicleHints::default()
        };
        let point = |place: [f32; 3]| DVec3::new(place[0].into(), place[1].into(), place[2].into());
        for (cab, def) in [(1, &mmd.cabs.front), (2, &mmd.cabs.rear), (0, &mmd.cabs.middle)] {
            let Some(def) = def else { continue };
            hints.cabs.push(CabHint {
                cab,
                min: point(def.room[0]),
                max: point(def.room[1]),
            });
            if let Some(eyes) = def.eyes() {
                hints.drivers.push(DriverHint {
                    cab,
                    eyes: point(eyes),
                });
            }
        }
        hints.doors = mmd.locations.doors.iter().map(place_of).collect();
        hints
    }

    /// Works out how one walks in it. Takes a second for a large one.
    pub fn build_form(
        &self,
        files: &Vfs,
        materials: &Materials,
        shelf: &ModelShelf,
        diagnostics: &Diagnostics,
    ) -> (VehicleWalk, BuildReport) {
        let config = format!("{}{}.walk.toml", self.folder, self.type_name);
        let config = files
            .find(&config)
            .and_then(|file| file.read().ok())
            .and_then(|bytes| {
                let text = String::from_utf8_lossy(&bytes);
                match WalkConfig::parse(&config, &text) {
                    Ok(config) => Some(config),
                    Err(error) => {
                        tracing::warn!("{error}");
                        None
                    }
                }
            })
            .unwrap_or_default();
        let mut submodels: Vec<Piece> = Vec::new();
        for (which, path) in &self.models {
            let role = match which {
                VehicleModel::Main => PartRole::Exterior,
                VehicleModel::Interior => PartRole::Interior,
                VehicleModel::Cab(cab) => PartRole::Cab(*cab),
                VehicleModel::Load | VehicleModel::Attachment(_) => continue,
            };
            match self.load_model(files, materials, shelf, path, diagnostics) {
                Ok(loaded) => submodels.extend(raw_parts(&loaded, role)),
                Err(error) => tracing::warn!("{error}"),
            }
        }
        let parts: Vec<RawPart<'_>> = submodels
            .iter()
            .map(|(name, role, points, indices)| RawPart {
                name,
                role: *role,
                points,
                indices,
            })
            .collect();
        build_vehicle(&parts, &self.hints(), &config)
    }

    /// Finds the knobs of its cabs in a model which turn where they sit, for no axis of theirs is known, and the buttons which would go too far.
    fn seat_knobs(&self, loaded: &mut LoadedModel) {
        let cabs = &self.def.mmd.cabs;
        let cabs = [&cabs.front, &cabs.middle, &cabs.rear].into_iter().flatten();
        let controls = || cabs.clone().flat_map(|cab| &cab.controls);
        let is_button =
            |shows: &Shows| matches!(shows, Shows::Control(control) if control.key().ends_with("_bt:"));
        let buttons =
            controls().filter(|control| is_button(&control.shows) && control.gauge.motion == Motion::Move);
        let buttons = buttons.filter_map(|button| {
            let id = loaded.model.find(&button.gauge.submodel)?;
            Some((id, knob::pushed(&loaded.model, id, button.gauge.scale)?))
        });
        let buttons: Vec<_> = buttons.collect();
        if !buttons.is_empty() {
            Arc::make_mut(&mut loaded.info).buttons = buttons;
        }
        let gauges = controls().map(|control| &control.gauge);
        let names: BTreeSet<&str> = gauges
            .filter(|gauge| gauge.motion == Motion::Knob)
            .map(|gauge| gauge.submodel.as_str())
            .collect();
        for name in names {
            let Some(id) = loaded.model.find(name) else {
                continue;
            };
            let own = knob::free(loaded, id);
            Arc::make_mut(&mut loaded.info)
                .knobs
                .extend(own.into_iter().map(|knob| (id, knob)));
        }
    }

    /// Reads one of its models, or takes it from the shelf.
    pub fn load_model(
        &self,
        files: &Vfs,
        materials: &Materials,
        shelf: &ModelShelf,
        path: &str,
        diagnostics: &Diagnostics,
    ) -> Result<LoadedModel, rsz_model::eu07m::RiggedError> {
        let name = self.name_of(path);
        if let Some(known) = shelf.get(&name) {
            return Ok(known);
        }
        let moves = |name: &str| self.moves(name);
        let mut loaded = load(
            files,
            materials,
            path,
            &self.folder,
            Purpose::VehicleMade(&moves, shelf.simplifies()),
            diagnostics,
        )?;
        self.seat_knobs(&mut loaded);
        shelf.put(&name, &loaded);
        Ok(loaded)
    }
}

/// A number for the names of the parts a definition moves.
fn marks_of(def: &VehicleDef) -> u64 {
    let mut hasher = DefaultHasher::new();
    let models = &def.mmd.models;
    // whatever the figures are, these name submodels
    format!(
        "{:?}",
        (
            (
                &models.wheels,
                &models.pendulums,
                &models.doors,
                &models.door_steps
            ),
            (&models.mirrors, &models.brake_mode, &models.load_mode),
            (&models.pantographs, &models.wipers, &models.slotted_levers),
        )
    )
    .hash(&mut hasher);
    let cabs = &def.mmd.cabs;
    for cab in [&cabs.front, &cabs.middle, &cabs.rear].into_iter().flatten() {
        let controls = cab.controls.iter().map(|control| &control.gauge);
        let controls = controls.map(|gauge| (gauge.submodel.as_str(), format!("{:?}", gauge.motion)));
        let lamps = cab.lamps.iter().map(|lamp| lamp.button.submodel.as_str());
        let all: BTreeSet<_> = controls.chain(lamps.map(|lamp| (lamp, String::new()))).collect();
        (all, cab.has_clock).hash(&mut hasher);
    }
    hasher.finish()
}

fn place_of(door: &DoorPlace) -> (f64, Side) {
    let side = match door.side {
        DoorSide::Left => Side::Left,
        DoorSide::Right => Side::Right,
    };
    (f64::from(door.place[2]), side)
}

/// A submodel: its whole path, the model it is of, its corners, and three of their numbers for each triangle.
type Piece = (String, PartRole, Vec<[f32; 3]>, Vec<u32>);

/// The triangles of a model with the whole paths of their submodels, as the builder wants them.
fn raw_parts(loaded: &LoadedModel, role: PartRole) -> Vec<Piece> {
    let mut names: Vec<String> = Vec::with_capacity(loaded.model.len());
    for (_, submodel) in loaded.model.iter() {
        let own = submodel.name.to_ascii_lowercase();
        let above = submodel.parent().and_then(|parent| names.get(parent.index()));
        names.push(match above {
            Some(above) => format!("{above}/{own}"),
            None => own,
        });
    }
    let parts = loaded
        .model
        .parts(|submodel| submodel.visible && submodel.drawn_at(0.0));
    parts
        .iter()
        .map(|part| {
            (
                names.get(part.id.index()).cloned().unwrap_or_default(),
                role,
                part.positions().iter().map(|point| point.to_array()).collect(),
                part.geometry.indices().to_vec(),
            )
        })
        .collect()
}

/// What tells two kinds apart.
pub fn key_of(vehicle: &rsz_scenery::Vehicle) -> (String, String, Option<String>, Option<String>) {
    (
        vehicle.folder.to_lowercase(),
        vehicle.definition.to_lowercase(),
        vehicle.skin.as_ref().map(|skin| skin.to_lowercase()),
        vehicle
            .load
            .as_ref()
            .filter(|load| load.count > 0)
            .map(|load| load.kind.to_string()),
    )
}

/// The kinds of vehicles read so far.
pub type Kinds =
    std::collections::HashMap<(String, String, Option<String>, Option<String>), Option<Arc<VehicleKind>>>;
