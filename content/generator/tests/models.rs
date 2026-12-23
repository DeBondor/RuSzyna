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
