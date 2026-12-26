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
        triangles += stats.counts.triangles;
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

/// The coach a player saw flicker: its red lamps are discs of 18 cm, 2 mm behind the unlit ones, in the picture of the end wall. It goes away
/// from the camera with its lamps lit, and all of 32 pictures one after another have to show both lamps red. `RSZ_RENDER_PICTURES` names a
/// folder which gets the lamps of each distance in one picture.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_lamps_at_the_end_of_a_coach_stay_red() {
    const SIZE: (u32, u32) = (1280, 720);
    const PART: (usize, usize) = (160, 90);
    let Some(root) = root() else { return };
    let mut wrong = 0;
    let settings = Settings {
        upload_bytes: 1 << 30,
        ..Settings::of(Quality::High)
    };
    let Some(mut stage) = Stage::new(SIZE, settings) else {
        return;
    };
    let folder = "dynamic/pkp/11xa_v2/";
    if !root.join(folder).join("main/112ae.e3d").is_file() {
        println!("the coach isn't in this installation");
        return;
    }
    let mut loader = Loader::new(&root);
    let resources = &mut stage.renderer.resources;
    let skins = loader.skins(resources, folder, "adu_1970598-3");
    let (id, model) = loader
        .model(resources, "dynamic/pkp/11xa_v2/main/112ae", folder)
        .expect("a coach");
    let states: Vec<_> = model
        .iter()
        .filter_map(|(id, submodel)| {
            let name = submodel.name.to_ascii_lowercase();
            let lamp = name.starts_with("endsignal");
            let lit = name.starts_with("endsignal2") && name.ends_with("_on");
            let off = lamp && name.ends_with("_off") && !name.starts_with("endsignal2");
            (lamp || name.starts_with("endtab")).then(|| rsz_render::frame::SubmodelState {
                submodel: id.index() as u32,
                visible: Some(lit || off),
                ..Default::default()
            })
        })
        .collect();
    let lamps = [0.95, -0.95].map(|x| DVec3::new(x, 1.8, -12.094));
    for distance in [5.0, 20.0, 40.0, 80.0, 150.0] {
        // as a player looks from farther away: with the middle button of the mouse
        let fov = if distance > 30.0 { 15_f32 } else { 45.0 }.to_radians();
        let camera = Camera {
            fov,
            ..Camera::looking_at(DVec3::new(0.4, 2.2, 0.0), DVec3::new(0.0, 1.9, distance))
        };
        let coach = |along: f64| Instance {
            skins,
            states: states.clone().into(),
            ..Instance::new(1, id, at(0.0, 0.0, along + 12.1))
        };
        let instances = [coach(distance)];
        let frame = Frame {
            camera,
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        };
        settle(&mut stage, &mut loader, &frame);
        let scale = f64::from(SIZE.1) * 0.5 / f64::from(fov * 0.5).tan();
        let mut sheet = vec![0_u8; PART.0 * 8 * PART.1 * 4 * 4];
        let mut others = [0; 2];
        for number in 0..40_usize {
            // 60 km/h at 50 pictures a second: here the depth comes back after one picture, in a game at 100 a second after two or three
            let along = distance + 16.7 * number as f64 / 50.0;
            stage.draw(&Frame {
                instances: &[coach(along)],
                ..frame
            });
            let Some(number) = number.checked_sub(8) else {
                continue;
            };
            let picture = stage.read();
            let mut middle = (0, 0);
            for (lamp, others) in lamps.iter().zip(&mut others) {
                let place = *lamp + DVec3::new(0.0, 0.0, along + 12.1) - camera.position;
                let seen = camera.rotation.inverse() * place;
                let x = f64::from(SIZE.0) * 0.5 + seen.x / -seen.z * scale;
                let y = f64::from(SIZE.1) * 0.5 - seen.y / -seen.z * scale;
                // the middle half of the disc
                let half = (0.045 / -seen.z * scale).max(0.5);
                let columns = (x - half).round() as usize..((x + half).round() as usize).max(1);
                let rows = (y - half).round() as usize..((y + half).round() as usize).max(1);
                let (mut sum, mut count) = ([0; 3], 0);
                for (x, y) in rows.flat_map(|y| columns.clone().map(move |x| (x, y))) {
                    let pixel = picture.pixel(x.min(SIZE.0 as usize - 1), y.min(SIZE.1 as usize - 1));
                    (0..3).for_each(|part| sum[part] += pixel[part]);
                    count += 1;
                }
                let red = count > 0 && 2 * sum[0] > 3 * sum[1].max(sum[2]);
                *others += u32::from(!red);
                middle = (middle.0 + x as usize / 2, middle.1 + y as usize / 2);
            }
            let left = middle.0.clamp(PART.0 / 2, SIZE.0 as usize - PART.0 / 2) - PART.0 / 2;
            let top = middle.1.clamp(PART.1 / 2, SIZE.1 as usize - PART.1 / 2) - PART.1 / 2;
            for row in 0..PART.1 {
                let from = ((top + row) * picture.width + left) * 4;
                let to = ((number / 8 * PART.1 + row) * PART.0 * 8 + number % 8 * PART.0) * 4;
                sheet[to..to + PART.0 * 4].copy_from_slice(&picture.rgba[from..from + PART.0 * 4]);
            }
        }
        println!("{distance} m: of another colour in {others:?} of 32 pictures");
        wrong += others[0] + others[1];
        Picture {
            width: PART.0 * 8,
            height: PART.1 * 4,
            rgba: sheet,
        }
        .save(&format!("coach {distance} m"));
    }
    assert_eq!(wrong, 0, "lamps of another colour");
}
