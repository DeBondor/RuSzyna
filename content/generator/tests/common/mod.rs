// SPDX-License-Identifier: MPL-2.0
//! What the tests of the output share: the files in memory, and the models of a vehicle.

#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use content_generator::Files;
use rsz_model::eu07m::Rigged;
use rsz_model::{LoadOptions, MaterialFile, Model, search_paths};
use rsz_text::{Diagnostics, MemoryFiles};

/// All files, generated once.
pub static FILES: LazyLock<Files> =
    LazyLock::new(|| content_generator::generate().expect("everything can be generated"));

/// The same files for the crates which read them.
pub static WORLD: LazyLock<MemoryFiles> = LazyLock::new(|| {
    let mut out = MemoryFiles::default();
    for (path, bytes) in FILES.iter() {
        out.insert(path, bytes);
    }
    out
});

pub fn text(path: &str) -> &'static str {
    let bytes = FILES.get(path).unwrap_or_else(|| panic!("there is no {path}"));
    std::str::from_utf8(bytes).unwrap_or_else(|e| panic!("{path} is not UTF-8: {e}"))
}

/// The files whose path begins and ends so.
pub fn named(start: &'static str, end: &'static str) -> impl Iterator<Item = &'static str> {
    FILES
        .keys()
        .map(String::as_str)
        .filter(move |p| p.starts_with(start) && p.ends_with(end))
}

/// Fails with everything a reader complained about.
pub fn silent(what: &str, log: &Diagnostics) {
    let all: Vec<String> = log
        .take()
        .iter()
        .map(|d| format!("{:?} {}: {}", d.severity, d.at, d.message))
        .collect();
    assert!(all.is_empty(), "{what}:\n{}", all.join("\n"));
}

/// The textures a material has under all conditions, by the paths of their files.
pub fn textures(folder: &str, material: &str) -> BTreeSet<String> {
    let log = Diagnostics::default();
    let found = MaterialFile::find(&*WORLD, folder, material, &log).expect("materials can be read");
    let (path, _) = found.unwrap_or_else(|| panic!("no .mat for {material}, asked for from {folder}"));
    silent(&path, &log);
    let words = text(&format!("{path}.mat")).lines();
    let names: Vec<&str> = words
        .filter_map(|l| l.trim().strip_prefix("texture1: "))
        .collect();
    assert!(!names.is_empty(), "{path}.mat names no texture");
    names
        .iter()
        .map(|name| {
            let paths = search_paths(folder, name).map(|p| format!("{p}.png"));
            let found = paths.iter().find(|p| FILES.contains_key(*p));
            found
                .unwrap_or_else(|| panic!("{path}.mat: no texture {name}"))
                .clone()
        })
        .collect()
}

/// Loads a model and fails if there is anything to complain about.
pub fn model(path: &str, vehicle: bool) -> Model {
    let log = Diagnostics::default();
    let options = if vehicle {
        LoadOptions::vehicle(&|_| true)
    } else {
        LoadOptions::scenery()
    };
    let rigged = Rigged::load(&*WORLD, path, &options, &log).unwrap_or_else(|e| panic!("{path}: {e}"));
    silent(path, &log);
    rigged.model
}

/// The names of the submodels of all models of the scenery, in lower case, by the path of the model in `models/`.
pub fn submodels(path: &str) -> BTreeSet<String> {
    model(path, false)
        .iter()
        .map(|(_, s)| s.name.to_lowercase())
        .collect()
}

/// How often each word comes.
pub fn count<T: Ord>(all: impl IntoIterator<Item = T>) -> BTreeMap<T, usize> {
    let mut out = BTreeMap::new();
    for one in all {
        *out.entry(one).or_default() += 1;
    }
    out
}
