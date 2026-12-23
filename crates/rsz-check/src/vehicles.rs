// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/mmd.cpp, launcher/textures_scanner.cpp
//! Checks the vehicles: their definitions, all the files they name, and the skins the launcher offers.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::{Arc, Mutex};

use rayon::prelude::*;
use rsz_model::Skins;
use rsz_text::{Diagnostics, Location, MemoryFiles, Severity};
use rsz_vehicle_def::cab::CabModel;
use rsz_vehicle_def::mmd::{self, Mmd, Models};
use rsz_vehicle_def::sound::{Choice, SoundDef};
use rsz_vehicle_def::textures::picture_file;
use rsz_vehicle_def::{FizDef, VehicleDatabase, read_fiz, read_mmd, read_textures};

use crate::fault::{Fault, Hint, Kind};
use crate::find::{Loaded, Material, ModelInfo, ModelPlace, TEXTURES, is_nothing};
use crate::hints::nearest;
use crate::recorder::Recorder;
use crate::report::lock;
use crate::watch::Stage;
use crate::work::{Work, every_way};

/// The most skins of one vehicle its `.mmd` is read with, when it depends on the skin.
const MOST_SKINS: usize = 40;

/// A vehicle: its folder with a `/` at the end, and its type.
struct Vehicle {
    folder: String,
    type_name: String,
    path: String,
}

/// Files with one half of a vehicle, and all the files the vehicles were made of.
#[derive(Default)]
struct Halves {
    lonely: Vec<String>,
    opened: HashSet<String>,
}

/// All the sounds a vehicle has.
fn sounds(mmd: &Mmd) -> impl Iterator<Item = &SoundDef> {
    let speech = &mmd.sounds.announcements;
    let speech = [
        &speech.approaching,
        &speech.current,
        &speech.next,
        &speech.destination,
        &speech.chime,
    ];
    let devices = mmd.sounds.devices.values().map(|device| &device.sound);
    let clatter = mmd.sounds.wheel_clatter.iter().map(|clatter| &clatter.sound);
    let cab = mmd.cab_sounds.values();
    devices
        .chain(clatter)
        .chain(speech.into_iter().flatten())
        .chain(cab)
}

/// The sounds of a vehicle whose `.mmd` file is empty.
fn built_in_sounds() -> HashSet<String> {
    let mut files = MemoryFiles::default();
    files.insert("x.mmd", "");
    let vehicle = mmd::Vehicle {
        name: "x",
        type_name: "x",
        skin: "none",
        fiz: &FizDef::default(),
    };
    let mmd = read_mmd(&files, "", &vehicle, None, &Diagnostics::default());
    let mmd = mmd.unwrap_or_default();
    let files = sounds(&mmd).flat_map(SoundDef::files);
    files.map(str::to_owned).collect()
}

impl Work<'_> {
    /// Checks all the vehicles. Gives how many there are.
    pub fn check_vehicles(&self) -> usize {
        let database = self.check_skins();
        let vfs = &self.finder.vfs;
        // a vehicle belongs to an add-on also when only a part of it does
        let mut touched = BTreeSet::new();
        let mut definitions = BTreeMap::new();
        for file in vfs.walk("dynamic").into_iter().flatten() {
            let path = file.path();
            let key = path.key();
            if self.in_scope(&file) {
                touched.insert(path.parent().key().to_owned());
            }
            if let Some((stem, kind @ ("fiz" | "mmd"))) = key.rsplit_once('.') {
                let halves = definitions.entry(stem.to_owned()).or_insert([None, None]);
                halves[usize::from(kind == "mmd")] = Some(path.as_str().to_owned());
            }
        }
        let mut vehicles = Vec::new();
        let halves = Mutex::new(Halves::default());
        for paths in definitions.into_values() {
            let [fiz, appearance] = paths;
            let is_whole = appearance.is_some();
            // an `.mmd` alone is mostly a part of others
            let Some(path) = fiz else {
                lock(&halves).lonely.extend(appearance);
                continue;
            };
            if !is_whole {
                lock(&halves).lonely.push(path.clone());
            }
            let (folder, name) = path.rsplit_once('/').unwrap_or(("", &path));
            let type_name = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
            vehicles.push(Vehicle {
                folder: format!("{folder}/"),
                type_name: type_name.to_owned(),
                path,
            });
        }
        let built_in = built_in_sounds();
        let in_scope = |folder: &str| touched.contains(&folder.trim_end_matches('/').to_lowercase());
        let count = self.each(
            Stage::Vehicles,
            &vehicles,
            |vehicle| &vehicle.path,
            |vehicle| {
                // the others are still read, for the files they have in common with those of the add-on
                let opened = self.check_vehicle(vehicle, &database, &built_in, in_scope(&vehicle.folder));
                lock(&halves).opened.extend(opened);
            },
        );
        if count == vehicles.len() {
            let halves = lock(&halves);
            for path in &halves.lonely {
                let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
                if !halves.opened.contains(&path.to_lowercase()) && in_scope(folder) {
                    let name = path.rsplit('/').next().unwrap_or(path);
                    self.faults.add(Fault::new(
                        Kind::HalfVehicle,
                        Location::new(path.as_str(), 0),
                        name,
                    ));
                }
            }
        }
        vehicles
            .iter()
            .filter(|vehicle| in_scope(&vehicle.folder))
            .count()
            .min(count)
    }

    /// Checks one vehicle, and gives the files it includes.
    fn check_vehicle(
        &self,
        vehicle: &Vehicle,
        database: &VehicleDatabase,
        built_in: &HashSet<String>,
        is_told: bool,
    ) -> Vec<String> {
        let Vehicle {
            folder,
            type_name,
            path,
        } = vehicle;
        let files = Recorder::new(&self.finder.vfs);
        let diagnostics = Diagnostics::default();
        let user = path.strip_prefix("dynamic/").unwrap_or(path);
        let user = user.rsplit_once('.').map_or(user, |(stem, _)| stem);
        let name = path.rsplit('/').next().unwrap_or(path);
        let fiz = match read_fiz(&files, folder, name, &diagnostics) {
            Ok(fiz) => fiz,
            Err(error) => {
                if is_told {
                    self.unreadable(path, error);
                }
                return Vec::new();
            }
        };
        let sources = Recorder::new(&self.finder.vfs);
        let read = |skin: &str| {
            let vehicle = mmd::Vehicle {
                name: type_name,
                type_name,
                skin,
                fiz: &fiz,
            };
            every_way(|nth| {
                if let Ok(mmd) = read_mmd(&sources, folder, &vehicle, Some(nth), &diagnostics)
                    && is_told
                {
                    let check = Check {
                        work: self,
                        mmd: &mmd,
                        folder,
                        type_name,
                        files: &sources,
                        built_in,
                        user,
                    };
                    check.all();
                }
            });
        };
        read("none");
        // the third parameter is the skin
        if sources.has_text("(p3)") {
            let entry = database.vehicle(folder, type_name);
            let skins = entry.iter().flat_map(|entry| &entry.skins);
            for skin in skins.take(MOST_SKINS) {
                read(&skin.name);
            }
        }
        if is_told {
            let own = format!("{type_name}.mmd");
            let whole = format!("{folder}{own}");
            let mut said = diagnostics.take();
            for one in &mut said {
                // the original reads the file as if a text of one line included it, and that line isn't anywhere
                one.included_from.retain(|from| *from.file != *own);
                if *one.at.file == *own {
                    one.at = Location::new(whole.as_str(), 0);
                }
            }
            self.faults.add_text(said, user);
        }
        let own = path.to_lowercase();
        let own = own.trim_end_matches("fiz");
        let opened = files.opened().into_iter().chain(sources.opened());
        opened
            .map(|file| file.to_lowercase())
            .filter(|file| !file.starts_with(own))
            .collect()
    }

    /// Checks the `textures.txt` files of all the layers.
    fn check_skins(&self) -> VehicleDatabase {
        let vfs = &self.finder.vfs;
        let files: Vec<_> = vfs
            .walk("dynamic")
            .into_iter()
            .flatten()
            .filter(|file| file.path().key().ends_with("/textures.txt"))
            .flat_map(|file| vfs.providers(file.path().as_str()))
            .collect();
        let databases: Vec<VehicleDatabase> = files
            .par_iter()
            .filter(|_| !self.watch.cancel.is_cancelled())
            .filter_map(|file| {
                let path = file.path();
                let content = match file.read() {
                    Ok(content) => content,
                    Err(error) => {
                        self.unreadable(path.as_str(), error);
                        return None;
                    }
                };
                let folder = format!("{}/", path.parent().as_str());
                let diagnostics = Diagnostics::default();
                let database = read_textures(&folder, &content, &diagnostics);
                if self.in_scope(file) {
                    let layer: Arc<str> = file.layer().id().into();
                    self.faults.add_text_of(&layer, diagnostics.take(), "");
                    self.check_entries(&database, &content, path.as_str(), &layer);
                }
                Some(database)
            })
            .collect();
        let mut whole = VehicleDatabase::default();
        for database in databases {
            whole.merge(database);
        }
        whole
    }

    fn check_entries(&self, database: &VehicleDatabase, content: &[u8], path: &str, layer: &Arc<str>) {
        let text = rsz_text::decode(content).to_lowercase().replace('\\', "/");
        let lines: Vec<&str> = text.lines().collect();
        let line_with = |start: &str, vehicle: &str| {
            let start = start.to_lowercase().replace('\\', "/");
            let vehicle = vehicle.to_lowercase();
            let named = |line: &&str| {
                let rest = line.trim_start().strip_prefix(start.as_str());
                rest.is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric()))
            };
            let line = lines
                .iter()
                .position(|line| named(line) && line.contains(&vehicle));
            line.or_else(|| {
                lines
                    .iter()
                    .position(|line| !start.is_empty() && line.contains(&start))
            })
            .or_else(|| lines.iter().position(|line| line.contains(&vehicle)))
            .map_or(0, |line| line as u32 + 1)
        };
        let tell = |mut fault: Fault| {
            fault.layer = layer.clone();
            self.faults.add(fault);
        };
        for vehicle in database.vehicles.values() {
            let folder = &vehicle.folder;
            let type_name = &vehicle.type_name;
            let short = folder.strip_prefix("dynamic/").unwrap_or(folder);
            let user = format!("{short}{type_name}");
            if self.finder.file(&format!("{folder}{type_name}.fiz")).is_none() {
                let line = vehicle.skins.first().map_or_else(
                    || line_with("", type_name),
                    |skin| line_with(&skin.name, type_name),
                );
                let fault = Fault::new(Kind::MissingVehicle, Location::new(path, line), &user);
                tell(fault.severity(Severity::Warning));
            }
            for skin in &vehicle.skins {
                if let Some(missing) = self.missing_skin(folder, &skin.name, &user) {
                    let at = Location::new(path, line_with(&skin.name, type_name));
                    tell(
                        Fault::new(Kind::MissingSkin, at, missing)
                            .detail(folder)
                            .user(&user),
                    );
                }
                if let Some(picture) = skin.picture.as_deref().filter(|name| *name != "none")
                    && self.finder.file(&picture_file(picture)).is_none()
                {
                    let at = Location::new(path, line_with(&skin.name, type_name));
                    tell(Fault::new(Kind::MissingPicture, at, picture_file(picture)));
                }
            }
        }
        for picture in database.kind_pictures.values() {
            if self.finder.file(&picture_file(picture)).is_none() {
                let at = Location::new(path, line_with("!", picture));
                tell(Fault::new(Kind::MissingPicture, at, picture_file(picture)));
            }
        }
    }

    /// Looks for the materials of a skin, and checks those there are. Gives the name of the first which isn't there.
    pub fn missing_skin(&self, folder: &str, skin: &str, user: &str) -> Option<String> {
        if skin.is_empty() || skin.eq_ignore_ascii_case("none") {
            return None;
        }
        let skins = Skins::find(folder, skin, |path| self.finder.file(path).is_some());
        skins
            .names
            .into_iter()
            .find_map(|name| match self.finder.material(folder, &name) {
                Material::File(path) => {
                    self.asked_for.is_new(path.clone());
                    self.check_textures(&path, folder, user);
                    None
                }
                Material::Missing(name) if !is_nothing(&name) => Some(name),
                _ => None,
            })
    }
}

/// The check of what one `.mmd` file names.
struct Check<'c, 'w> {
    work: &'c Work<'w>,
    mmd: &'c Mmd,
    folder: &'c str,
    type_name: &'c str,
    files: &'c Recorder<'c>,
    /// The sounds every vehicle has, whatever its `.mmd` says.
    built_in: &'c HashSet<String>,
    user: &'c str,
}

impl Check<'_, '_> {
    fn at(&self, name: &str) -> Location {
        self.files
            .locate(name)
            .unwrap_or_else(|| Location::new(format!("{}{}.mmd", self.folder, self.type_name), 0))
    }

    fn all(&self) {
        let models = &self.mmd.models;
        let main = self.model(self.folder, &models.main, self.folder);
        let interior = models
            .interior
            .as_deref()
            .and_then(|name| self.model(self.folder, name, self.folder));
        for name in models.attachments.iter().flat_map(Choice::names) {
            self.model(self.folder, name, self.folder);
        }
        for name in models.loads.values().flat_map(Choice::names) {
            self.model(self.folder, name, self.folder);
        }
        if let Some(adapter) = &models.coupler_adapter {
            self.model("", &adapter.model, TEXTURES);
        }
        if let Some(main) = &main {
            self.moving_parts(models, main);
        }
        sounds(self.mmd).for_each(|sound| self.sound(sound));
        self.sign();
        self.cabs(main.as_ref(), interior.as_ref());
    }

    /// Finds, reads and checks a model of the vehicle.
    fn model(&self, folder: &str, name: &str, textures: &str) -> Option<Arc<Loaded>> {
        if is_nothing(name) {
            return None;
        }
        match self.work.finder.model(folder, name) {
            ModelPlace::File(path) => Some(self.work.check_model(&path, textures, self.user)),
            ModelPlace::Made => None,
            ModelPlace::Missing => {
                let fault = Fault::new(Kind::MissingModel, self.at(name), name);
                self.work.faults.add(fault.detail(folder).user(self.user));
                None
            }
        }
    }

    /// The first part of each kind which should move, when none of them is there; one missing pantograph of several is
    /// told of as well.
    fn moving_parts(&self, models: &Models, main: &Loaded) {
        let Some(info) = &main.info else { return };
        let animations = &models.animations;
        let pantographs = &models.pantographs;
        let numbered = [
            (false, animations.wheels, &models.wheels),
            (false, animations.doors, &models.doors),
            (false, animations.mirrors, &models.mirrors),
            (true, animations.pantographs, &pantographs.lower_arms[0]),
            (true, animations.pantographs, &pantographs.lower_arms[1]),
            (true, animations.pantographs, &pantographs.upper_arms[0]),
            (true, animations.pantographs, &pantographs.upper_arms[1]),
            (true, animations.pantographs, &pantographs.shoes),
        ];
        let numbered = numbered
            .into_iter()
            .filter_map(|(each, count, prefix)| Some((each, count, prefix.as_deref()?)))
            .flat_map(|(each, count, prefix)| {
                let names = (1..=count.min(64)).map(|number| format!("{prefix}{number}"));
                let total = usize::try_from(count).unwrap_or_default();
                let mut missing: Vec<String> = names.filter(|name| !info.has(name)).collect();
                if missing.len() == total {
                    missing.truncate(1);
                } else if !each {
                    missing.clear();
                }
                missing.into_iter().map(move |name| (prefix, name))
            });
        let named = [&models.brake_mode, &models.load_mode]
            .into_iter()
            .flatten()
            .chain(models.slotted_levers.iter().map(|lever| &lever.name))
            .filter(|name| !info.has(name))
            .map(|name| (name.as_str(), name.clone()));
        for (written, submodel) in numbered.chain(named) {
            self.missing_submodel(written, submodel, info);
        }
    }

    fn missing_submodel(&self, written: &str, submodel: String, model: &ModelInfo) {
        let similar = nearest(&submodel, model.submodels()).map(|name| Hint::Similar(name.to_owned()));
        let mut fault = Fault::new(Kind::MissingSubmodel, self.at(written), submodel);
        fault.hint = similar;
        self.work.faults.add(fault.detail(&*model.file).user(self.user));
    }

    fn sound(&self, sound: &SoundDef) {
        for file in sound.files() {
            let at = || match self.built_in.contains(file) {
                // it is missing for all the vehicles, so it is told of once
                true => Location::new(format!("sounds/{file}"), 0),
                false => self.at(file),
            };
            self.work.check_sound(file, Some(self.folder), at, self.user);
        }
    }

    fn script(&self, script: &str) {
        let found = |path: &str| {
            ["", ".py", ".lua", ".wasm"]
                .iter()
                .any(|ending| self.work.finder.file(&format!("{path}{ending}")).is_some())
        };
        if is_nothing(script) || found(script) || found(&format!("python/local/{script}")) {
            return;
        }
        let name = script.rsplit('/').next().unwrap_or(script);
        let fault = Fault::new(Kind::MissingScript, self.at(name), script);
        self.work.faults.add(fault.user(self.user));
    }

    fn sign(&self) {
        let sign = &self.mmd.internal.destination_sign;
        for script in &sign.scripts {
            self.script(&script.script);
        }
        let backgrounds = sign
            .scripts
            .iter()
            .filter_map(|script| script.background.as_ref());
        for name in backgrounds.chain(&sign.background) {
            let kind = Kind::MissingTexture;
            self.work
                .check_material(name, self.folder, self.at(name), self.user, kind);
        }
    }

    fn cabs(&self, main: Option<&Arc<Loaded>>, interior: Option<&Arc<Loaded>>) {
        let cabs = &self.mmd.cabs;
        let places = rsz_vehicle_def::cab::CabPlace::ALL;
        for (place, cab) in places
            .into_iter()
            .filter_map(|place| Some((place, cabs.get(place)?)))
        {
            let model = match &cab.model {
                CabModel::File(name) => self.model(self.folder, name, self.folder),
                CabModel::Vehicle => main.cloned(),
                CabModel::Unchanged => None,
            };
            // a front cab lists also what the file has for the rear one
            let controls = || cab.controls.iter().filter(|control| control.cab == place);
            let lamps = || cab.lamps.iter().filter(|lamp| lamp.cab == place);
            let screens = || cab.screens.iter().filter(|screen| screen.cab == place);
            for control in controls() {
                let gauge = &control.gauge;
                let sounds = [
                    &gauge.sound_increase,
                    &gauge.sound_decrease,
                    &gauge.sound_on,
                    &gauge.sound_off,
                ];
                let sounds = sounds.into_iter().flatten().chain(gauge.sound_values.values());
                sounds.for_each(|sound| self.sound(sound));
            }
            for lamp in lamps() {
                let sounds = [&lamp.button.sound_on, &lamp.button.sound_off];
                sounds.into_iter().flatten().for_each(|sound| self.sound(sound));
            }
            for screen in screens() {
                let script = &screen.screen.script;
                // the parsers keep what the vehicle has in its folder without it
                let own = rsz_vehicle_def::screens::script_path(self.folder, script);
                self.script(own.as_deref().unwrap_or(script));
            }
            // without the model of the cab every control would be missing, and that is told once
            let Some(model) = model.as_ref().and_then(|model| model.info.as_ref()) else {
                continue;
            };
            let interior = interior.and_then(|interior| interior.info.as_ref());
            let body = main.and_then(|main| main.info.as_ref());
            let has = |name: &str| model.has(name) || interior.is_some_and(|other| other.has(name));
            let missing = |name: &str| self.missing_submodel(name, name.to_owned(), model);
            let named = |name: &&str| !name.is_empty() && !name.eq_ignore_ascii_case("none");
            controls()
                .map(|control| control.gauge.submodel.as_str())
                .filter(named)
                .filter(|name| !has(name) && !has(&format!("{name}_off")))
                .for_each(missing);
            lamps()
                .map(|lamp| lamp.button.submodel.as_str())
                .filter(named)
                .filter(|name| {
                    !["_on", "_off"].iter().any(|state| {
                        let name = format!("{name}{state}");
                        has(&name) || body.is_some_and(|body| body.has(&name))
                    })
                })
                .for_each(missing);
            screens()
                .map(|screen| screen.screen.target.as_str())
                .chain(cab.fm_radio_speaker.as_deref())
                .filter(named)
                .filter(|name| !has(name))
                .for_each(missing);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Game, faults_of, model};

    const FIZ: &str = "Param. Category=train\nLoad: LoadAccepted=coal\n";

    fn told(files: &[(&str, &str)]) -> Vec<(String, u32, Kind, String)> {
        let faults = faults_of(&Game::new(files), &[Stage::Vehicles]);
        let faults = faults.into_iter().filter(|fault| fault.kind != Kind::Text);
        faults
            .map(|fault| (fault.at.file.to_string(), fault.at.line, fault.kind, fault.target))
            .collect()
    }

    #[test]
    fn what_a_vehicle_names_is_looked_for() {
        let body = model(&[("wheel1", "red"), ("lamp_on", "gone")]);
        let cab = model(&[("handle", "red")]);
        let mmd = "models: body.t3d
animations: 2 0 0 0 0 0 0 0 end
animwheelprefix: wheel
loads: { coal: heap }
endmodels
internaldata:
cab1definition: -1 0 0 1 2 3
cab1model: cab.t3d
mainctrl: handle rot 1 0 0
jointctrl: hande rot 1 0 0
endinternaldata
";
        let files = [
            ("dynamic/car/x.fiz", FIZ),
            ("dynamic/car/x.mmd", mmd),
            ("dynamic/car/body.t3d", &body),
            ("dynamic/car/cab.t3d", &cab),
            ("dynamic/car/red.dds", ""),
            ("dynamic/car/part.mmd", ""),
        ];
        let told = told(&files);
        let has = |file: &str, line, kind, target: &str| {
            told.contains(&(format!("dynamic/car/{file}"), line, kind, target.to_owned()))
        };
        assert!(has("body.t3d", 0, Kind::MissingTexture, "gone"), "{told:#?}");
        assert!(has("x.mmd", 4, Kind::MissingModel, "heap"), "{told:#?}");
        assert!(has("x.mmd", 10, Kind::MissingSubmodel, "hande"), "{told:#?}");
        assert!(has("part.mmd", 0, Kind::HalfVehicle, "part.mmd"), "{told:#?}");
        assert!(
            !told.iter().any(|(_, _, _, target)| target == "handle"),
            "{told:#?}"
        );
    }

    #[test]
    fn included_parts_are_no_halves() {
        let files = [
            ("dynamic/car/x.fiz", FIZ),
            ("dynamic/car/x.mmd", "include part.mmd end"),
            ("dynamic/car/part.mmd", "models: body.t3d endmodels"),
        ];
        let told = told(&files);
        assert!(
            !told.iter().any(|(_, _, kind, _)| *kind == Kind::HalfVehicle),
            "{told:#?}"
        );
        assert!(
            told.iter()
                .any(|(file, _, kind, _)| file.ends_with("part.mmd") && *kind == Kind::MissingModel)
        );
    }

    #[test]
    fn skins_of_the_launcher_are_looked_for() {
        let textures =
            "!=e,engine\r\nred.mat=x,group,engine//v1\r\nblue=x,group,none//v1\r\nred=y,group,none//v1\r\n";
        let files = [
            ("dynamic/car/x.fiz", FIZ),
            ("dynamic/car/x.mmd", ""),
            ("dynamic/car/red.dds", ""),
            ("dynamic/car/textures.txt", textures),
            ("textures/mini/engine.bmp", ""),
        ];
        let told = told(&files);
        let own = "dynamic/car/textures.txt".to_owned();
        assert!(
            told.contains(&(own.clone(), 3, Kind::MissingSkin, "blue".into())),
            "{told:#?}"
        );
        assert!(
            told.contains(&(own, 4, Kind::MissingVehicle, "car/y".into())),
            "{told:#?}"
        );
        assert!(
            !told.iter().any(|(_, _, kind, _)| *kind == Kind::MissingPicture),
            "{told:#?}"
        );
    }
}
