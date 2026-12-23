// SPDX-License-Identifier: MPL-2.0
//! The readers on every vehicle of a real installation, with the faults counted by their kinds. Run it so:
//! `cargo test -p rsz-vehicle-def --test installation -- --ignored --nocapture --test-threads 1`

mod common;

use common::{Disk, Report, files, folder};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use rsz_text::{Diagnostics, Location, Severity};
use rsz_vehicle_def::fiz::{FizDef, read_fiz};
use rsz_vehicle_def::load::{LOAD_WEIGHTS_FILE, read_load_weights};
use rsz_vehicle_def::mmd::{Vehicle, read_mmd};
use rsz_vehicle_def::textures::{VehicleDatabase, VehicleKind, read_textures};

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_fiz() {
    let Some(root) = folder("RSZ_MASZYNA_DIR") else {
        return;
    };
    let found = files(&root, ".fiz");
    let disk = Disk(root);
    let report = Report::of(&found, |(folder, name), diagnostics| {
        if let Err(error) = read_fiz(&disk, folder, name, diagnostics) {
            diagnostics.report(
                Severity::Error,
                Location::new(name.as_str(), 0),
                error.to_string(),
            );
        }
    });
    report.print(".fiz");
    assert_eq!(report.files[0], found.len());
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_mmd() {
    let Some(root) = folder("RSZ_MASZYNA_DIR") else {
        return;
    };
    let found = files(&root, ".mmd");
    let disk = Disk(root);
    let without_fiz = AtomicUsize::new(0);
    let report = Report::of(&found, |(folder, name), diagnostics| {
        let type_name = name.get(..name.len() - 4).unwrap_or_default();
        // its own faults are those of the test above
        let fiz = read_fiz(
            &disk,
            folder,
            &format!("{type_name}.fiz"),
            &Diagnostics::default(),
        );
        let fiz = fiz.unwrap_or_else(|_| {
            without_fiz.fetch_add(1, Ordering::Relaxed);
            FizDef::default()
        });
        let vehicle = Vehicle {
            name: "test",
            type_name,
            skin: "none",
            fiz: &fiz,
        };
        if let Err(error) = read_mmd(&disk, folder, &vehicle, None, diagnostics) {
            diagnostics.report(
                Severity::Error,
                Location::new(name.as_str(), 0),
                error.to_string(),
            );
        }
    });
    report.print(".mmd");
    println!(
        "{} files without a .fiz of the same name",
        without_fiz.into_inner()
    );
    assert_eq!(report.files[0], found.len());
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_textures_txt() {
    let Some(root) = folder("RSZ_MASZYNA_DIR") else {
        return;
    };
    let mut found = files(&root, "textures.txt");
    found.retain(|(_, name)| name.eq_ignore_ascii_case("textures.txt"));
    let all = Mutex::new(VehicleDatabase::default());
    let report = Report::of(&found, |(folder, name), diagnostics| {
        let content = std::fs::read(root.join(folder).join(name)).unwrap();
        let database = read_textures(folder, &content, diagnostics);
        all.lock().unwrap().merge(database);
    });
    report.print("textures.txt");
    let all = all.into_inner().unwrap();
    let vehicles = || all.vehicles.values();
    let without_fiz = vehicles().filter(|one| {
        !root
            .join(format!("{}{}.fiz", one.folder, one.type_name))
            .is_file()
    });
    println!(
        "{} vehicles, {} of no kind, {} without a .fiz; {} skins, {} with authors; {} groups; {} rules of coupling, {} of skins",
        all.vehicles.len(),
        vehicles()
            .filter(|vehicle| vehicle.kind == VehicleKind::Unknown)
            .count(),
        without_fiz.count(),
        vehicles().map(|vehicle| vehicle.skins.len()).sum::<usize>(),
        vehicles()
            .flat_map(|vehicle| &vehicle.skins)
            .filter(|skin| skin.info.is_some())
            .count(),
        all.groups().len(),
        vehicles()
            .map(|vehicle| vehicle.coupling_rules.len())
            .sum::<usize>(),
        vehicles().map(|vehicle| vehicle.skin_rules.len()).sum::<usize>(),
    );
    assert_eq!(report.files[0], found.len());
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_weights_of_the_loads() {
    let Some(root) = folder("RSZ_MASZYNA_DIR") else {
        return;
    };
    let diagnostics = Diagnostics::default();
    let weights = read_load_weights(&Disk(root), LOAD_WEIGHTS_FILE, &diagnostics).unwrap();
    println!("{} loads", weights.len());
    assert!(diagnostics.is_empty(), "{:?}", diagnostics.list());
    assert!(!weights.is_empty());
}
