// SPDX-License-Identifier: MPL-2.0
//! Checks all the models, those nothing asks for too.

use std::sync::Arc;

use rsz_text::{Location, Severity};

use crate::fault::{Fault, Kind};
use crate::find::{Material, TEXTURES, is_nothing, strip_extension, texture_folder};
use crate::watch::Stage;
use crate::work::Work;

/// The folders whose files are the game's; others hold tools and pictures of their own.
pub(crate) const FOLDERS: [&str; 4] = ["dynamic", "models", "scenery", "textures"];

/// Where a model in the folder of a vehicle may look for its textures: from its own folder up to that of all vehicles.
fn folders_of(path: &str) -> Vec<String> {
    let mut folders = Vec::new();
    let mut folder = path;
    while let Some((parent, _)) = folder.rsplit_once('/') {
        if parent.eq_ignore_ascii_case("dynamic") {
            break;
        }
        folders.push(format!("{parent}/"));
        folder = parent;
    }
    folders.push(TEXTURES.to_owned());
    folders
}

impl Work<'_> {
    /// Checks the models. Gives how many there are.
    pub fn check_models(&self) -> usize {
        let vfs = &self.finder.vfs;
        let files = FOLDERS
            .iter()
            .flat_map(|folder| vfs.walk(folder).into_iter().flatten());
        let paths: Vec<Arc<str>> = files
            .filter(|file| {
                let path = file.path();
                let is_model = match path.extension() {
                    Some("ng3d") => true,
                    // one model is taken in the place of the others of its name
                    Some(own @ ("e3d" | "t3d")) => {
                        let stem = strip_extension(path.as_str());
                        let is_there = |other: &str| vfs.find(&format!("{stem}.{other}")).is_some();
                        !is_there("ng3d") && (own == "e3d" || !is_there("e3d"))
                    }
                    _ => false,
                };
                is_model && self.in_scope(file)
            })
            .map(|file| strip_extension(file.path().as_str()).into())
            .collect();
        let paths = self.share(paths);
        self.each(
            Stage::Models,
            &paths,
            |path| path,
            |path| match path.to_lowercase().strip_prefix("models/") {
                Some(name) => {
                    self.check_model(path, &texture_folder(name), "");
                }
                None => self.check_part_of_vehicle(path),
            },
        )
    }

    /// Of a model no vehicle has it isn't known from where its textures are looked for, so only those are told of which
    /// can't be found from anywhere.
    fn check_part_of_vehicle(&self, path: &str) {
        let loaded = self.read_model(path);
        let Some(info) = &loaded.info else { return };
        if self.models_asked_for.has(&path.to_lowercase()) {
            return;
        }
        let folders = folders_of(path);
        for name in &info.materials {
            let found: Vec<Material> = folders
                .iter()
                .map(|folder| self.finder.material(folder, name))
                .collect();
            let missing = found.iter().find_map(|material| match material {
                Material::Missing(name) if !is_nothing(name) => Some(name),
                _ => None,
            });
            let is_lost = found.iter().all(|found| matches!(found, Material::Missing(_)));
            if let (true, Some(name)) = (is_lost, missing) {
                let at = Location::new(info.file.clone(), 0);
                let fault = Fault::new(Kind::MissingTexture, at, name.clone());
                self.faults.add(fault.severity(Severity::Warning));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Game, faults_of, model};

    #[test]
    fn models_and_their_materials_are_checked() {
        let part = model(&[("a", "wall"), ("b", "roof")]);
        let game = Game::new(&[
            ("models/town/house.t3d", &part),
            ("models/town/old.e3d", "nothing"),
            ("textures/town/wall.dds", ""),
            ("dynamic/car/parts/door.t3d", &part),
            ("dynamic/car/wall.dds", ""),
        ]);
        let faults = faults_of(&game, &[Stage::Models]);
        let told: Vec<_> = faults
            .iter()
            .map(|fault| (&*fault.at.file, fault.kind, &*fault.target))
            .collect();
        assert_eq!(told.len(), 3, "{told:?}");
        assert_eq!(
            told[0],
            ("dynamic/car/parts/door.t3d", Kind::MissingTexture, "roof")
        );
        assert_eq!(faults[0].severity, Severity::Warning);
        assert_eq!(told[1], ("models/town/house.t3d", Kind::MissingTexture, "roof"));
        assert_eq!(told[2].1, Kind::BrokenModel);
    }

    #[test]
    fn a_broken_model_with_bones_is_told_of_once() {
        let part = model(&[("a", "wall")]);
        let game = Game::new(&[
            ("models/crane.ng3d", "nothing"),
            ("models/barrier.ng3d", "nothing"),
            ("models/barrier.t3d", &part),
            ("textures/wall.dds", ""),
        ]);
        let faults = faults_of(&game, &[Stage::Models]);
        let of = |file: &str| faults.iter().filter(|fault| &*fault.at.file == file).count();
        assert_eq!(of("models/crane.ng3d"), 1, "{faults:?}");
        // the one of the older format is taken in the place of the other
        assert_eq!(of("models/barrier.ng3d"), 1, "{faults:?}");
        assert_eq!(faults.len(), 2, "{faults:?}");
    }

    #[test]
    fn folders_go_up_to_that_of_all_vehicles() {
        let folders = folders_of("dynamic/a/b/c");
        assert_eq!(folders, ["dynamic/a/b/", "dynamic/a/", "textures/"]);
        assert_eq!(folders_of("c"), ["textures/"]);
    }
}
