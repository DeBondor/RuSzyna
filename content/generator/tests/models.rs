// SPDX-License-Identifier: MPL-2.0
//! Every model and every material is read back by the crates of the game.

mod common;

use std::collections::BTreeSet;

use common::{FILES, model, named, silent, textures};
use rsz_model::{MaterialFile, Surface};
use rsz_text::Diagnostics;

#[test]
fn every_model_loads_and_finds_its_textures() {
    let all = named("", ".t3d");
    let mut n = 0;
    for path in all {
        let path = path.strip_suffix(".t3d").unwrap();
        let folder = &path[..=path.rfind('/').unwrap()];
        let vehicle = path.starts_with("dynamic/");
        let model = model(path, vehicle);
        let parts = model.parts(|_| true);
        assert!(!parts.is_empty(), "{path} has nothing to draw");
        for part in &parts {
            assert!(
                !part.geometry.indices().is_empty(),
                "{path}: {} is empty",
                part.name()
            );
            match part.surface() {
                Surface::Material(name) => drop(textures(folder, name)),
                Surface::Skin(_) => assert!(vehicle, "{path}: {} wants a skin", part.name()),
                Surface::Colour => {}
            }
        }
        n += 1;
    }
    assert!(n > 80, "{n} models");
}

#[test]
fn every_material_has_its_textures_and_every_texture_its_material() {
    let mut used = BTreeSet::new();
    for path in named("", ".mat") {
        let name = path.strip_suffix(".mat").unwrap();
        let log = Diagnostics::default();
        let file = MaterialFile::open(&*common::WORLD, path, &log).unwrap();
        silent(path, &log);
        assert!(!file.is_empty(), "{path}");
        let name = name.strip_prefix("textures/").unwrap_or(name);
        used.extend(textures("", name));
    }
    for path in named("", ".png").filter(|p| !p.starts_with("scenery/images/")) {
        assert!(used.contains(path), "nothing uses {path}");
    }
}

#[test]
fn every_texture_can_be_a_texture() {
    for path in named("", ".png") {
        let reader = png::Decoder::new(std::io::Cursor::new(&FILES[path]))
            .read_info()
            .unwrap();
        let (w, h) = (reader.info().width, reader.info().height);
        if !path.starts_with("scenery/images/") {
            assert!(w.is_power_of_two() && h.is_power_of_two(), "{path}: {w} x {h}");
        }
        assert!(w <= 512 && h <= 512, "{path}: {w} x {h}");
    }
}

#[test]
fn the_crane_bends_by_its_clip_and_turns_by_its_channel() {
    use content_generator::crane::{CHANNEL, CLIP, CLIP_LENGTH, MOST_TURN};
    use rsz_core::glam::Vec3;
    use rsz_model::LoadOptions;
    use rsz_model::eu07m::Rigged;
    use rsz_model::rig::{Animator, Play, Pose};

    let log = Diagnostics::default();
    let options = LoadOptions::scenery();
    let crane = Rigged::load(&*common::WORLD, "models/testowo/zuraw", &options, &log).expect("a sound file");
    silent("zuraw", &log);
    let (mesh, _) = crane.rig.skins[0];
    assert_eq!(crane.rig.skeletons[0].bones.len(), 2);
    // the tip of the jib, and the foot of the column
    let ends = |animator: &Animator, now: f64| {
        let mut pose = Pose::new(&crane.model);
        animator.apply(&crane.rig, now, &mut pose);
        let places = crane.model.pose(&Default::default(), |id| pose.motion(id));
        let palette = crane.rig.skeletons[0].palette(mesh, &places);
        [
            palette[1].transform_point3(Vec3::new(0.0, 3.1, 6.7)),
            palette[0].transform_point3(Vec3::new(0.0, 0.0, 0.0)),
        ]
    };
    let mut animator = Animator::default();
    let rest = Vec3::new(0.0, 3.1, 6.7);
    assert!(ends(&animator, 0.0)[0].distance(rest) < 1e-4);
    assert!(animator.play(&crane.rig, CLIP, 0.0, Play::default()));
    let [high, foot] = ends(&animator, 7.0);
    assert!(high.y > 7.0 && high.z > 3.0, "{high}");
    assert!(foot.length() < 1e-4);
    assert!(ends(&animator, CLIP_LENGTH + 1.0)[0].distance(rest) < 1e-3);
    // to the right, which is -x in the game
    assert!(animator.set_channel(&crane.rig, CHANNEL, MOST_TURN as f32));
    let aside = ends(&animator, 20.0)[0];
    assert!(aside.distance(Vec3::new(-6.7, 3.1, 0.0)) < 1e-3, "{aside}");
}
