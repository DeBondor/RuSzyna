// SPDX-License-Identifier: MPL-2.0
//! The levers, needles and lamps of cabs stay apart from the walls when a model is made ready for the card, or they would never be
//! seen to move. Many files don't mark them as moving.
//!
//! For all cabs of an installation: `cargo test -p rsz-app --test levers -- --ignored --nocapture`, with `RSZ_MASZYNA_DIR`.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use rsz_app::content::files::mount;
use rsz_app::content::materials::Materials;
use rsz_app::content::models::{LoadedModel, Purpose, load};
use rsz_app::content::vehicle::VehicleKind;
use rsz_app::world::scene::VehicleModel;
use rsz_scenery::{Node, Vehicle};
use rsz_text::Diagnostics;
use rsz_vfs::Vfs;

fn vehicle(folder: &str, definition: &str) -> Vehicle {
    Vehicle {
        node: Node {
            name: Some("test".into()),
            ..Node::default()
        },
        folder: folder.into(),
        skin: None,
        definition: definition.into(),
        own_track: None,
        offset: 0.0,
        turned: false,
        driver: "nobody".into(),
        coupling: 0,
        parameters: None,
        load: None,
        destination: None,
        at: ("".into(), 0),
    }
}

/// The submodels of the controls of a kind and of its lamps, in lower case.
fn names_of(kind: &VehicleKind) -> BTreeSet<String> {
    let cabs = &kind.def.mmd.cabs;
    let cabs = [&cabs.front, &cabs.middle, &cabs.rear].into_iter().flatten();
    cabs.flat_map(|cab| {
        let controls = cab.controls.iter().map(|control| &control.gauge.submodel);
        let lamps = cab.lamps.iter().map(|lamp| &lamp.button.submodel);
        controls.chain(lamps).map(|name| name.to_lowercase())
    })
    .collect()
}

/// How many submodels of those names a model has, and those of them which would be melted into the walls.
fn melted(loaded: &LoadedModel, names: &BTreeSet<String>) -> (usize, Vec<String>) {
    let (mut all, mut still) = (0, Vec::new());
    for (_, submodel) in loaded.model.iter() {
        let name = submodel.name.to_lowercase();
        let of_state = [name.strip_suffix("_on"), name.strip_suffix("_off")];
        if names.contains(&name) || of_state.into_iter().flatten().any(|name| names.contains(name)) {
            all += 1;
            if !submodel.animated {
                still.push(submodel.name.clone());
            }
        }
    }
    (all, still)
}

struct Reader {
    files: Vfs,
    materials: Materials,
    diagnostics: Arc<Diagnostics>,
}

impl Reader {
    fn new(game: &Path) -> Self {
        let files = mount(game, None, None, false).expect("the folder of the game");
        let diagnostics = Arc::new(Diagnostics::default());
        let conditions = rsz_model::Conditions::default();
        Self {
            materials: Materials::new(files.clone(), conditions, Arc::clone(&diagnostics)),
            files,
            diagnostics,
        }
    }

    fn kind(&self, folder: &str, definition: &str) -> Option<VehicleKind> {
        VehicleKind::read(&self.files, &vehicle(folder, definition), &self.diagnostics).ok()
    }

    /// A model of a kind. Without `marks`, only what its file says moves.
    fn model(&self, kind: &VehicleKind, path: &str, marks: bool) -> Option<LoadedModel> {
        let moves = |name: &str| marks && kind.moves(name);
        let purpose = Purpose::Vehicle(&moves);
        load(
            &self.files,
            &self.materials,
            path,
            &kind.folder,
            purpose,
            &self.diagnostics,
        )
        .ok()
    }
}

#[test]
fn the_levers_of_the_own_locomotive_stay_apart_from_the_walls() {
    let reader = Reader::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/testowo"));
    let kind = reader.kind("testowo", "tek4").expect("the locomotive");
    let names = names_of(&kind);
    assert!(names.contains("hamulec_zespolony") && names.contains("hamulec_pomocniczy"));
    assert!(!kind.moves("sciana"), "a wall");
    let cabs = kind
        .models
        .iter()
        .filter(|(which, _)| matches!(which, VehicleModel::Cab(_)));
    let mut seen = 0;
    for (_, path) in cabs {
        let (all, still) = melted(&reader.model(&kind, path, true).expect("the cab"), &names);
        assert!(still.is_empty(), "{path}: {still:?}");
        assert!(all > 20, "{path}: only {all} are there");
        seen += 1;
    }
    assert_eq!(seen, 2);
}

/// The folder and the name of every definition of a vehicle.
fn definitions(game: &Path) -> Vec<(String, String)> {
    let list = |folder: &Path| {
        std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
    };
    let name = |path: &Path| {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    let mut found = Vec::new();
    for owner in list(&game.join("dynamic")) {
        for folder in list(&owner) {
            for file in list(&folder) {
                let is_definition = file
                    .extension()
                    .is_some_and(|end| end.eq_ignore_ascii_case("mmd"));
                if let Some(stem) = file.file_stem().filter(|_| is_definition) {
                    let place = format!("{}/{}", name(&owner), name(&folder));
                    found.push((place, stem.to_string_lossy().into_owned()));
                }
            }
        }
    }
    found
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_levers_of_every_cab_stay_apart_from_the_walls() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let reader = Reader::new(&game);
    let definitions = definitions(&game);
    let count = || AtomicUsize::new(0);
    let (next, cabs, controls, unmarked) = (count(), count(), count(), count());
    let known: Mutex<HashSet<String>> = Mutex::default();
    let faults: Mutex<Vec<String>> = Mutex::default();
    let work = || {
        while let Some((folder, definition)) = definitions.get(next.fetch_add(1, Ordering::Relaxed)) {
            let Some(kind) = reader.kind(folder, definition) else {
                continue;
            };
            let names = names_of(&kind);
            for (which, path) in &kind.models {
                let is_cab = matches!(which, VehicleModel::Cab(_));
                if !is_cab || !known.lock().expect("no panic").insert(path.clone()) {
                    continue;
                }
                let both = [true, false].map(|marks| reader.model(&kind, path, marks));
                let [Some(own), Some(bare)] = both else { continue };
                let (all, still) = melted(&own, &names);
                cabs.fetch_add(1, Ordering::Relaxed);
                controls.fetch_add(all, Ordering::Relaxed);
                unmarked.fetch_add(melted(&bare, &names).1.len(), Ordering::Relaxed);
                if !still.is_empty() {
                    let fault = format!("{folder}/{definition}, {path}: {still:?}");
                    faults.lock().expect("no panic").push(fault);
                }
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(work);
        }
    });
    println!(
        "{} models of cabs, {} submodels of controls, {} of them not marked as moving in their files",
        cabs.load(Ordering::Relaxed),
        controls.load(Ordering::Relaxed),
        unmarked.load(Ordering::Relaxed)
    );
    let faults = faults.into_inner().expect("no panic");
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
