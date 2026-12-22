// SPDX-License-Identifier: MPL-2.0
//! Looks at a real installation, whose folder is in `RSZ_MASZYNA_DIR`. It is only read: the archives and the add-ons
//! made of it are in the folder of the tests, and deleted at the end.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use rsz_addon::{Error, Fault, InspectOptions, InstallOptions, Scripts, Store, inspect};
use rsz_vfs::{Layer, LayerSource, UserDir, Vfs};
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

fn installation() -> Option<PathBuf> {
    let folder = PathBuf::from(std::env::var_os("RSZ_MASZYNA_DIR")?);
    folder.is_dir().then_some(folder)
}

fn game(root: &Path) -> Vfs {
    Vfs::new(vec![Layer::scan(LayerSource::installation(root)).unwrap().into()]).unwrap()
}

fn files(root: &Path, folder: &str) -> Vec<(String, u64)> {
    let entries = walkdir::WalkDir::new(root.join(folder))
        .sort_by_file_name()
        .into_iter();
    let entries = entries
        .map(Result::unwrap)
        .filter(|entry| entry.file_type().is_file());
    entries
        .map(|entry| {
            let name = entry
                .path()
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/");
            (name, entry.metadata().unwrap().len())
        })
        .collect()
}

/// The first vehicles of the game which together have about so many bytes.
fn vehicles(root: &Path, size: u64) -> Vec<(String, u64)> {
    let mut found = Vec::new();
    let mut total = 0;
    for folder in fs::read_dir(root.join("dynamic/pkp")).unwrap() {
        let name = folder.unwrap().file_name().into_string().unwrap();
        let folder = files(root, &format!("dynamic/pkp/{name}"));
        let own: u64 = folder.iter().map(|file| file.1).sum();
        if folder.iter().any(|file| file.0.ends_with(".fiz")) && own < size / 2 {
            found.extend(folder);
            total += own;
        }
        if total >= size {
            break;
        }
    }
    found
}

fn pack(path: &Path, root: Option<&Path>, method: CompressionMethod, files: &[(String, u64)]) {
    let mut writer = zip::ZipWriter::new(io::BufWriter::new(File::create(path).unwrap()));
    let options = SimpleFileOptions::default().compression_method(method);
    for (name, _) in files {
        writer
            .start_file(format!("Paczka/MaSzyna/{name}"), options)
            .unwrap();
        if let Some(root) = root {
            io::copy(&mut File::open(root.join(name)).unwrap(), &mut writer).unwrap();
        }
    }
    writer.finish().unwrap();
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_name_of_the_game_goes_to_its_place() {
    let Some(root) = installation() else { return };
    let mut names = Vec::new();
    for folder in ["dynamic", "models", "scenery", "scripts", "sounds", "textures"] {
        names.extend(files(&root, folder));
    }
    let game = game(&root);
    let folder = common::folder();
    let archive = folder.path().join("gra.zip");
    pack(&archive, None, CompressionMethod::Stored, &names);

    let start = Instant::now();
    let plan = inspect(&archive, &InspectOptions::default(), Some(&game), None, &mut ()).unwrap();
    println!(
        "{} names: looked at in {:.1} s",
        names.len(),
        start.elapsed().as_secs_f32()
    );
    println!(
        "{} files, {} documents, {} scripts",
        plan.files.len(),
        plan.documents.len(),
        plan.scripts.len()
    );
    println!(
        "{} vehicles, {} sceneries",
        plan.vehicles.len(),
        plan.sceneries.len()
    );
    println!("{} conflicts, {:?}", plan.conflicts.len(), plan.kinds);
    let mut kinds: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for fault in &plan.faults {
        let text = format!("{fault:?}");
        let kind = text.split([' ', '(', '{']).next().unwrap().to_owned();
        kinds.entry(kind).or_default().push(text);
    }
    for (kind, faults) in &kinds {
        println!("{kind}: {} {:?}", faults.len(), &faults[..faults.len().min(4)]);
    }
    assert!(plan.is_installable());
    for file in &plan.files {
        let expected = file.source.strip_prefix("Paczka/MaSzyna/").unwrap();
        assert_eq!(file.target.as_str(), expected);
    }
    // everything is either installed, kept for reading, or reported, except for what Python makes by itself
    let mut known: BTreeSet<_> = plan
        .files
        .iter()
        .chain(&plan.documents)
        .map(|file| file.source.as_str())
        .collect();
    known.extend(plan.faults.iter().filter_map(|fault| match fault {
        Fault::Program { path } | Fault::NestedArchive { path } => Some(path.as_str()),
        _ => None,
    }));
    let mut names = names.iter().map(|(name, _)| format!("Paczka/MaSzyna/{name}"));
    let silent = names.find(|name| !known.contains(name.as_str()) && !name.contains("/__pycache__/"));
    assert_eq!(silent, None);
    assert!(plan.files.len() * 100 > names.len() * 95);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn vehicles_go_in_and_out() {
    let Some(root) = installation() else { return };
    let files = vehicles(&root, 400 << 20);
    let size: u64 = files.iter().map(|file| file.1).sum();
    let game = game(&root);
    let folder = common::folder();
    let addons = UserDir::open(&folder.path().join("addons"), &[&root]).unwrap();
    let mut store = Store::open(addons).unwrap();
    let megabytes = |start: Instant| size as f32 / 1e6 / start.elapsed().as_secs_f32();
    for method in [CompressionMethod::Stored, CompressionMethod::Deflated] {
        let archive = folder.path().join("pojazdy.zip");
        pack(&archive, Some(&root), method, &files);
        let start = Instant::now();
        let plan = inspect(
            &archive,
            &InspectOptions::default(),
            Some(&game),
            Some(&store),
            &mut (),
        )
        .unwrap();
        println!(
            "{method}: {} files, {} MB, looked at in {:.2} s",
            files.len(),
            size / 1_000_000,
            start.elapsed().as_secs_f32()
        );
        println!(
            "{} vehicles, {} scripts, {} faults",
            plan.vehicles.len(),
            plan.scripts.len(),
            plan.faults.len()
        );

        // the game has it all
        let mut options = InstallOptions {
            scripts: Scripts::Install,
            ..InstallOptions::default()
        };
        let start = Instant::now();
        let result = store.install(&plan, &options, Some(&game), &mut ());
        assert!(matches!(result, Err(Error::NothingNew)));
        println!("compared with the game at {:.0} MB/s", megabytes(start));

        options.skip_same_as_game = false;
        let start = Instant::now();
        let addon = store.install(&plan, &options, None, &mut ()).unwrap();
        println!("installed at {:.0} MB/s", megabytes(start));
        let id = addon.id.clone();
        assert_eq!(addon.package().files, plan.files.len() as u64);
        let start = Instant::now();
        assert!(store.verify(&id, None, &mut ()).unwrap().is_good());
        println!("verified at {:.0} MB/s", megabytes(start));
        let installed = store.folder(&id).unwrap();
        for file in &plan.files {
            let target = file.target.as_str();
            assert_eq!(
                fs::read(installed.join(target)).unwrap(),
                fs::read(root.join(target)).unwrap(),
                "{target}"
            );
        }
        let start = Instant::now();
        store.uninstall(&id).unwrap();
        println!("removed in {:.2} s", start.elapsed().as_secs_f32());
        fs::remove_file(&archive).unwrap();
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_7z_with_one_changed_file() {
    let Some(root) = installation() else { return };
    let files = vehicles(&root, 40 << 20);
    let changed = files
        .iter()
        .find(|file| file.0.ends_with(".fiz"))
        .unwrap()
        .0
        .clone();
    let contents: Vec<_> = files
        .iter()
        .map(|(name, _)| {
            let mut content = fs::read(root.join(name)).unwrap();
            if *name == changed {
                content.extend(b"\r\n");
            }
            (
                name.trim_start_matches("dynamic/pkp/")
                    .replace('/', "\\")
                    .to_uppercase(),
                content,
            )
        })
        .collect();
    let contents: Vec<_> = contents
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    let folder = common::folder();
    let archive = folder.path().join("pojazdy.7z");
    fs::write(&archive, common::seven(&contents)).unwrap();

    let game = game(&root);
    let addons = UserDir::open(&folder.path().join("addons"), &[&root]).unwrap();
    let mut store = Store::open(addons).unwrap();
    let start = Instant::now();
    let plan = inspect(
        &archive,
        &InspectOptions::default(),
        Some(&game),
        Some(&store),
        &mut (),
    )
    .unwrap();
    println!(
        "{} files, looked at in {:.2} s",
        files.len(),
        start.elapsed().as_secs_f32()
    );
    println!("{:?}", plan.faults.iter().take(5).collect::<Vec<_>>());
    let options = InstallOptions {
        scripts: Scripts::Install,
        ..InstallOptions::default()
    };
    let start = Instant::now();
    let addon = store.install(&plan, &options, Some(&game), &mut ()).unwrap();
    println!("installed in {:.2} s", start.elapsed().as_secs_f32());
    assert_eq!(
        (addon.package().files, addon.package().in_game),
        (plan.files.len() as u64, plan.files.len() as u64 - 1)
    );
    let id = addon.id.clone();
    let kept = common::tree(&store.folder(&id).unwrap());
    assert_eq!(kept.len(), 1);
    assert!(kept[0].eq_ignore_ascii_case(&changed), "{} {changed}", kept[0]);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn archives_which_lie_in_the_installation() {
    let Some(root) = installation() else { return };
    let game = game(&root);
    let entries = walkdir::WalkDir::new(&root).into_iter().map(Result::unwrap);
    let archives = entries.filter(|entry| {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        entry.file_type().is_file()
            && [".zip", ".7z", ".zip.1", ".rar"]
                .iter()
                .any(|ending| name.ends_with(ending))
    });
    for archive in archives {
        let name = archive.path().strip_prefix(&root).unwrap().display();
        match inspect(
            archive.path(),
            &InspectOptions::default(),
            Some(&game),
            None,
            &mut (),
        ) {
            Ok(plan) => {
                println!(
                    "{name}: {} files, {:?}, installable {}",
                    plan.files.len(),
                    plan.kinds,
                    plan.is_installable()
                );
                println!(
                    "  {} faults: {:?}",
                    plan.faults.len(),
                    plan.faults.iter().take(4).collect::<Vec<_>>()
                );
                let programs = plan.files.iter().filter(|file| {
                    let path = file.target.as_str().to_lowercase();
                    path.ends_with(".exe") || path.ends_with(".dll")
                });
                assert_eq!(programs.count(), 0);
                assert_eq!(plan.is_installable(), plan.refusals().next().is_none());
            }
            Err(error) => println!("{name}: {error}"),
        }
    }
}
