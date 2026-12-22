// SPDX-License-Identifier: MPL-2.0
//! The `Security:` sections of every vehicle of a real installation of MaSzyna.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::{env, fs};

use rsz_core::End;
use rsz_protection::*;

fn files_of(folder: &Path, extensions: &[&str], found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files_of(&path, extensions, found);
        } else if path.extension().is_some_and(|found| {
            extensions
                .iter()
                .any(|extension| found.eq_ignore_ascii_case(extension))
        }) {
            found.push(path);
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_security_section_of_every_vehicle_reads_and_works() {
    let Some(root) = env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    let mut files = Vec::new();
    files_of(&Path::new(&root).join("dynamic"), &["fiz"], &mut files);
    let (mut sections, mut shp, mut radio_stop, mut kinds) = (0, 0, 0, BTreeMap::new());
    let mut faults = Vec::new();
    for file in &files {
        let text = fs::read(file).expect("a file which was just listed");
        let text = String::from_utf8_lossy(&text);
        for line in text
            .lines()
            .filter_map(|line| line.trim_start().strip_prefix("Security:"))
        {
            sections += 1;
            let keys: HashMap<_, _> = line
                .split_whitespace()
                .filter_map(|word| word.split_once('='))
                .collect();
            *kinds
                .entry(keys.get("AwareSystem").copied().unwrap_or_default().to_owned())
                .or_insert(0) += 1;
            let (config, found) =
                ProtectionConfig::from_keys(|key| keys.get(key).copied(), 120.0, 18.0, true);
            faults.extend(
                found
                    .into_iter()
                    .map(|fault| format!("{}: {fault}", file.display())),
            );
            shp += i32::from(config.atp.shp);
            radio_stop += i32::from(config.security.radio_stop);

            // a drive nobody watches ends braked by whatever the vehicle has
            let mut protection = TrainProtection::new(&config);
            protection.security.set_enabled(true);
            let inputs = ProtectionInputs {
                speed: 60.0,
                travel_speed: 60.0 / 3.6,
                powered: true,
                cab: Some(End::Front),
                brake_pipe: 5.0,
                radio_on: true,
                ..ProtectionInputs::default()
            };
            protection.update(&inputs, 0.1);
            protection.security.reset();
            assert!(
                !protection.update(&inputs, 0.1).emergency_brake,
                "{}",
                file.display()
            );
            assert_eq!(protection.read(&Telegram::shp()), config.atp.shp);
            let braked = (0..3000).any(|_| protection.update(&inputs, 0.1).emergency_brake);
            assert_eq!(
                braked,
                config.security.vigilance || config.security.cab_signal,
                "{}",
                file.display()
            );
        }
    }
    println!(
        "{} definitions, {sections} Security sections, {shp} with SHP, {radio_stop} with a radio-stop",
        files.len()
    );
    println!("{kinds:?}\n{faults:#?}");
    assert!(sections > 0, "no Security section in {}", files.len());
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_scripts_of_the_screens_find_every_key_they_read() {
    let Some(root) = env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    let config = AtpConfig {
        shp: true,
        etcs_level1: true,
        ..AtpConfig::default()
    };
    let known: BTreeSet<_> = etcs_screen_values(&Atp::new(config))
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    let mut scripts = Vec::new();
    files_of(&Path::new(&root).join("dynamic"), &["py", "lua"], &mut scripts);
    files_of(&Path::new(&root).join("scripts"), &["py", "lua"], &mut scripts);
    let (mut readers, mut unknown) = (0, BTreeMap::<String, BTreeSet<String>>::new());
    for file in &scripts {
        let text =
            String::from_utf8_lossy(&fs::read(file).expect("a file which was just listed")).into_owned();
        // a key is a whole quoted word: state['etcs_mode'], state.get("etcs_mode"); etcs_main is an image of the Vectron
        let keys: BTreeSet<_> = text.split(['\'', '"']).filter(|word| is_key(word)).collect();
        readers += usize::from(!keys.is_empty());
        for key in keys
            .into_iter()
            .filter(|key| *key != "etcs_main" && !known.contains(key))
        {
            unknown
                .entry(key.into())
                .or_default()
                .insert(file.display().to_string());
        }
    }
    println!("{} scripts, {readers} with keys of the ETCS", scripts.len());
    assert!(unknown.is_empty(), "not of this crate: {unknown:#?}");
}

fn is_key(word: &str) -> bool {
    word.strip_prefix("etcs").is_some_and(|rest| {
        rest.is_empty() || rest.starts_with('_') && rest.bytes().all(|b| b == b'_' || b.is_ascii_lowercase())
    })
}
