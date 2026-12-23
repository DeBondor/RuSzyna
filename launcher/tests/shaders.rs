// SPDX-License-Identifier: MPL-2.0
//! The compiled shaders belong to the version of GPUI which is used, and nobody has changed them.

use std::collections::BTreeMap;
use std::path::Path;

fn read(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
        .unwrap_or_else(|error| panic!("{path}: {error}"))
}

#[test]
fn the_shaders_are_those_of_the_pinned_gpui() {
    let manifest: toml::Table = read("shaders/shaders.toml").parse().unwrap();
    let text = |key: &str| manifest[key].as_str().unwrap().to_owned();
    let lock: toml::Table = read("Cargo.lock").parse().unwrap();
    let packages = lock["package"].as_array().unwrap();
    let mut found = packages
        .iter()
        .filter(|package| package["name"].as_str() == Some(&text("crate")));
    let package = found.next().expect("the crate is in Cargo.lock");
    assert!(found.next().is_none(), "there are two versions of it");
    let again = "run `cargo run -p rsz-launcher-tools --bin shaders` in the folder launcher";
    assert_eq!(package["version"].as_str(), Some(&*text("version")), "{again}");
    assert_eq!(package["checksum"].as_str(), Some(&*text("checksum")), "{again}");

    let files: BTreeMap<String, String> = manifest["files"].clone().try_into().unwrap();
    assert_eq!(files.len(), 16);
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
    for (name, hash) in &files {
        let bytes = std::fs::read(folder.join(name)).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(bytes.starts_with(b"DXBC"), "{name} is no compiled shader");
        assert_eq!(
            blake3::hash(&bytes).to_string(),
            *hash,
            "{name} was changed: {again}"
        );
    }
    let there = std::fs::read_dir(&folder).unwrap().flatten();
    let compiled = there
        .filter(|entry| entry.path().extension().is_some_and(|end| end == "cso"))
        .count();
    assert_eq!(compiled, files.len(), "there are shaders nobody named");
    assert!(read("shaders/LICENSE-APACHE").contains("Apache License"));
}

#[test]
fn cargo_is_told_where_they_are() {
    let config: toml::Table = read(".cargo/config.toml").parse().unwrap();
    let place = &config["env"]["GPUI_SHADERS_DIR"];
    assert_eq!(place["value"].as_str(), Some("shaders"));
    assert_eq!(place["relative"].as_bool(), Some(true));
}
