// SPDX-License-Identifier: MPL-2.0
//! The brakes of all the vehicles of an installation of MaSzyna, `RSZ_MASZYNA_DIR`.

use super::super::{AnyDistributor, DistributorConfig, DistributorSetup, InitialState};
use super::rig::Rig;
use crate::flags::BrakeDelays;
use crate::friction::FrictionPair;
use crate::kinds::DistributorKind;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// The .fiz files under a directory.
fn definitions(directory: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            definitions(&path, found);
        } else if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("fiz"))
        {
            found.push(path);
        }
    }
}

/// The value of a key in a line of a definition, or a default one.
fn value<T: FromStr>(line: &str, key: &str, missing: T) -> T {
    line.split_whitespace()
        .filter_map(|word| word.split_once('='))
        .find(|(name, _)| *name == key)
        .and_then(|(_, value)| value.parse().ok())
        .unwrap_or(missing)
}

/// The brake of a definition, as far as a distributor is concerned.
fn setup(text: &str) -> Option<DistributorSetup> {
    let line = |start: &str| {
        text.lines()
            .find(|line| line.trim_start().starts_with(start))
            .unwrap_or_default()
    };
    let brake = line("Brake:");
    let parameters: String = value(brake, "BrakeValve", String::new());
    let number = |key| value(brake, key, 0.0);
    if parameters.is_empty() || number("MaxBP") <= 0.0 || number("BCN") < 1.0 {
        return None;
    }
    let delays: String = value(line("Cntrl."), "BrakeDelays", "GPR".to_owned());
    let delays = [
        ('G', BrakeDelays::G),
        ('P', BrakeDelays::P),
        ('R', BrakeDelays::R),
    ]
    .into_iter()
    .filter(|(letter, _)| delays.contains(*letter))
    .fold(BrakeDelays::P, |all, (_, delay)| all | delay);
    let material: String = value(brake, "BM", String::new());
    Some(DistributorSetup {
        config: DistributorConfig {
            max_pressure: number("MaxBP"),
            cylinder_radius: number("BCR"),
            cylinder_stroke: number("BCD"),
            auxiliary_volume: number("BVV"),
            cylinder_count: number("BCN") as u32,
            delays,
            friction: FrictionPair::from_fiz(&material).map_or(FrictionPair::P10, |(pair, _)| pair),
        }
        .with_auxiliary_reservoir(false),
        size: number("Size") as i32,
        parameters,
        tare_mass: value(line("Param."), "M", 0.0),
        load_mass: 1000.0 * value(line("Cntrl."), "MaxBPMass", 0.001),
        tare_pressure: number("TareMaxBP"),
        anti_slip_pressure: number("MaxASBP"),
        rapid_ratio: value(brake, "RM", 1.0),
        rapid_speed: value(brake, "RV", 55.0),
        rapid_on_speed: number("RapidOnSpeed"),
        rapid_off_speed: number("RapidOffSpeed"),
    })
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_vehicle_brakes_and_releases() {
    let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        println!("RSZ_MASZYNA_DIR is not set, nothing to go through");
        return;
    };
    let mut files = Vec::new();
    definitions(&Path::new(&root).join("dynamic"), &mut files);
    let mut brakes = BTreeMap::new();
    let mut vehicles = 0;
    for file in &files {
        // the texts are in a Windows code page; the brakes are plain letters
        let text = String::from_utf8_lossy(&std::fs::read(file).expect("a readable file")).into_owned();
        if let Some(setup) = setup(&text) {
            vehicles += 1;
            brakes
                .entry(format!("{setup:?}"))
                .or_insert_with(|| (file.clone(), setup));
        }
    }
    println!(
        "{} definitions, {vehicles} with a brake, {} different ones",
        files.len(),
        brakes.len()
    );

    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut odd = Vec::new();
    for (file, setup) in brakes.values() {
        let kind = DistributorKind::from_fiz(&setup.parameters);
        *kinds.entry(format!("{kind:?}")).or_default() += 1;
        let mut valve = AnyDistributor::new(kind, setup);
        valve.init(&InitialState {
            pipe: 5.0,
            pipe_high: 5.0,
            pipe_low: 3.5,
            cylinder: 0.0,
            delay: BrakeDelays::P,
        });
        // empty, and at the setting for it when the pressure goes by a lever
        let by_mass = setup.load_mass >= 2.0;
        let pressure = if setup.tare_pressure > 0.0 {
            setup.tare_pressure
        } else {
            setup.config.max_pressure
        };
        valve.weigh(if by_mass { setup.tare_mass } else { pressure });
        let mut rig = Rig::new(valve);
        rig.main = 8.0;
        let [charge, light, medium, full, _, _, _, emergency, _] = [
            (5.0, 90.0),
            (4.6, 20.0),
            (4.2, 20.0),
            (3.5, 20.0),
            (5.0, 40.0),
            (5.4, 15.0),
            (5.0, 45.0),
            (0.0, 15.0),
            (5.0, 90.0),
        ]
        .map(|(pipe, seconds)| rig.hold(pipe, seconds));
        let plain = matches!(rig.valve, AnyDistributor::Plain(_));
        let brakes = charge < 0.1
            && light <= medium
            && medium <= full + 0.01
            && full > 1.0
            && emergency > 0.5
            && emergency < 1.1 * f64::max(8.0, setup.config.max_pressure);
        if !brakes && !plain {
            odd.push(format!(
                "{} ({}): {charge:.2} {light:.2} {medium:.2} {full:.2} {emergency:.2}",
                file.file_name().unwrap_or_default().to_string_lossy(),
                setup.parameters,
            ));
        }
    }
    println!("{kinds:?}");
    assert!(vehicles > 0, "no vehicle with a brake under {root:?}");
    assert!(odd.is_empty(), "{odd:#?}");
}
