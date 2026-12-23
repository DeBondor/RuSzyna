// SPDX-License-Identifier: MPL-2.0
//! Draws the vehicles of the installation in `RSZ_MASZYNA_DIR`. Run with
//! `cargo test --release -p rsz-render --test installation -- --ignored --nocapture --test-threads 1`.

mod common;
#[allow(dead_code, reason = "the example `view-model` takes the rest")]
#[path = "../examples/support/installation.rs"]
mod installation;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use common::*;
use glam::{DMat4, DVec3};
use installation::Loader;
use rsz_model::{Conditions, MaterialFile};
use rsz_render::frame::{Fog, Instance};
use rsz_render::material::MaterialDesc;
use rsz_render::*;
use rsz_text::{Diagnostics, FileBytes, Files};

fn root() -> Option<PathBuf> {
    let root = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from);
    if root.is_none() {
        println!("RSZ_MASZYNA_DIR isn't set, nothing is checked");
    }
    root
}

/// All files with an extension under a folder, sorted.
fn files(folder: &Path, extension: &str, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).map(|entry| entry.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            files(&path, extension, found);
        } else if path
            .extension()
            .is_some_and(|other| other.eq_ignore_ascii_case(extension))
        {
            found.push(path);
        }
    }
}

struct Disk(PathBuf);

impl Files for Disk {
    fn open(&self, path: &str) -> std::io::Result<FileBytes> {
        std::fs::read(self.0.join(path)).map(FileBytes::new)
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_shaders_of_all_materials_are_known() {
    let Some(root) = root() else { return };
    let mut paths = Vec::new();
    files(&root, "mat", &mut paths);
    let (disk, diagnostics) = (Disk(root.clone()), Diagnostics::default());
    let (mut kinds, mut unknown) = (BTreeMap::<String, u32>::new(), BTreeMap::<String, u32>::new());
    let mut read = 0;
    for path in &paths {
        let Ok(short) = path.strip_prefix(&root) else {
            continue;
        };
        let Ok(file) = MaterialFile::open(&disk, &short.to_string_lossy(), &diagnostics) else {
            continue;
        };
        let material = file.resolve(&Conditions::default(), None);
        read += 1;
        match MaterialDesc::from_file(&material, 0, |_, _| None) {
            Ok(_) => {
                *kinds
                    .entry(material.shader.clone().unwrap_or_else(|| "(none)".into()))
                    .or_default() += 1
            }
            Err(error) => *unknown.entry(error.0).or_default() += 1,
        }
    }
    println!(
        "{read} of {} materials read; shaders: {kinds:#?}; not known: {unknown:#?}",
        paths.len()
    );
    assert!(read > 0);
    // these are for the sky and the errors of the original, no model has them
    unknown.retain(|name, _| !["clouds", "stars", "invalid"].contains(&name.as_str()));
    assert!(unknown.is_empty(), "{unknown:?}");
}

/// The largest model of each vehicle, with the folder its materials are in.
fn vehicles(root: &Path) -> Vec<(String, String)> {
    let base = root.join("dynamic/pkp");
    let Ok(entries) = std::fs::read_dir(&base) else {
        return Vec::new();
    };
    let mut folders: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    folders.sort();
    let size = |path: &PathBuf| std::fs::metadata(path).map_or(0, |data| data.len());
    let text = |path: &Path| {
        path.strip_prefix(root)
            .ok()
            .map(|path| path.to_string_lossy().replace('\\', "/"))
    };
    let mut result = Vec::new();
    for folder in folders {
        let mut models = Vec::new();
        files(&folder, "e3d", &mut models);
        if let Some(largest) = models.iter().max_by_key(|path| size(path))
            && let (Some(model), Some(folder)) = (text(&largest.with_extension("")), text(&folder))
        {
            result.push((model, format!("{folder}/")));
        }
    }
    result
}

/// Draws until nothing more comes.
fn settle(stage: &mut Stage, loader: &mut Loader, frame: &Frame<'_>) -> Stats {
    let mut stats = stage.draw(&Frame { cut: true, ..*frame });
    let mut calm = 0;
    for _ in 0..200 {
        let asked = loader.serve(&mut stage.renderer.resources);
        stats = stage.draw(frame);
        calm = if asked == 0 && stats.uploaded == 0 {
            calm + 1
        } else {
            0
        };
        if calm == 2 {
            break;
        }
    }
    stats
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn vehicles_are_drawn() {
    let Some(root) = root() else { return };
    let Some(mut stage) = Stage::new((192, 108), plain_settings()) else {
        return;
    };
    let mut loader = Loader::new(&root);
    let start = Instant::now();
    let (mut drawn, mut triangles, mut empty) = (0, 0_u64, Vec::new());
    for (path, folder) in vehicles(&root).into_iter().step_by(3) {
        // the memory of a renderer is not for all vehicles at a time
        let (id, model) = match loader.model(&mut stage.renderer.resources, &path, &folder) {
            Ok(loaded) => loaded,
            Err(error) => {
                empty.push(format!("{path}: {error}"));
                continue;
            }
        };
        let Some(bounds) = model.bounds() else { continue };
        let (middle, radius) = (
            bounds.centre().as_dvec3(),
            f64::from((bounds.max - bounds.min).length()) * 0.5,
        );
        let camera = Camera::looking_at(
            middle + DVec3::new(0.7, 0.25, 0.7).normalize() * radius * 2.6,
            middle,
        );
        let frame = Frame {
            camera,
            sky: noon(),
            ..Frame::default()
        };
        let nothing = stage.shoot(&frame);
        let instances = [Instance::new(1, id, DMat4::IDENTITY)];
        let stats = settle(
            &mut stage,
            &mut loader,
            &Frame {
                instances: &instances,
                ..frame
            },
        );
        let changed = stage.read().changed(&nothing, 12);
        triangles += stats.counts.triangles as u64;
        drawn += 1;
        if changed < 100 {
            empty.push(format!("{path}: {changed} pixels"));
        }
    }
    println!(
        "{drawn} models drawn with {triangles} triangles in {:.1?}, {:?} of it reading; {:?}",
        start.elapsed(),
        loader.reading,
        stage.renderer.resources.holdings()
    );
    println!(
        "{} names of textures or materials without a file",
        loader.missing.len()
    );
    assert!(empty.is_empty(), "nothing is seen of {empty:#?}");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn two_thousand_vehicles_in_view() {
    let Some(root) = root() else { return };
    for quality in [Quality::Low, Quality::High] {
        let settings = Settings {
            upload_bytes: 1 << 30,
            ..Settings::of(quality)
        };
        let Some(mut stage) = Stage::new((1920, 1080), settings) else {
            return;
        };
        let mut loader = Loader::new(&root);
        let models: Vec<ModelId> = vehicles(&root)
            .into_iter()
            .step_by(8)
            .filter_map(|(path, folder)| loader.model(&mut stage.renderer.resources, &path, &folder).ok())
            .map(|(id, _)| id)
            .collect();
        assert!(!models.is_empty());
        // a yard of 40 tracks with 50 vehicles each
        let instances: Vec<Instance> = (0..2000_usize)
            .map(|index| {
                let place = DVec3::new((index % 40) as f64 * 6.0 - 117.0, 0.0, (index / 40) as f64 * 24.0);
                Instance::new(
                    index as u64,
                    models[index * 7 % models.len()],
                    DMat4::from_translation(place),
                )
            })
            .collect();
        let camera = Camera::looking_at(DVec3::new(0.0, 25.0, -40.0), DVec3::new(0.0, 0.0, 60.0));
        let fog = Fog {
            visibility: 8000.0,
            ..Fog::default()
        };
        let frame = Frame {
            camera,
            sky: noon(),
            fog,
            instances: &instances,
            ..Frame::default()
        };
        let stats = settle(&mut stage, &mut loader, &frame);
        let (mut processor, mut whole) = (Vec::new(), Vec::new());
        for _ in 0..60 {
            let start = Instant::now();
            stage.draw(&frame);
            processor.push(start.elapsed());
            stage
                .renderer
                .gpu
                .device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("the card answers");
            whole.push(start.elapsed());
        }
        processor.sort();
        whole.sort();
        println!(
            "{quality:?}: 2000 instances of {} models: processor {:.2?}, with the card {:.2?} (middle of 60 frames); {:?} {:?}",
            models.len(),
            processor[30],
            whole[30],
            stats.counts,
            stage.renderer.resources.holdings()
        );
        stage.read().save(&format!("yard-{quality:?}"));
        assert!(stats.counts.seen > 1000);
    }
}
