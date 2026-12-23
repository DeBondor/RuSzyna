// SPDX-License-Identifier: MPL-2.0
//! Reads the files of a real installation, whose folder is in `RSZ_MASZYNA_DIR`.

use rsz_input::{
    AxisBinding, ButtonBinding, Command, Context, InputConfig, KeyLayout, KeyboardFile, KeyboardIni,
    PadConfig, PadMap, read_desk_settings, read_gamepad_ini, read_head_settings, read_motion_settings,
    read_mouse_ini, read_uart_ini,
};
use std::path::PathBuf;

fn file(name: &str) -> Option<Vec<u8>> {
    let folder = PathBuf::from(std::env::var_os("RSZ_MASZYNA_DIR")?);
    let bytes = std::fs::read(folder.join(name)).ok();
    if bytes.is_none() {
        eprintln!("no {name} in the installation");
    }
    bytes
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_keyboard_file_is_read_whole() {
    let Some(bytes) = file("eu07_input-keyboard.ini") else {
        return;
    };
    let ini = KeyboardIni::read(&bytes);
    let mut config = InputConfig::default();
    let lost = ini.apply(config.keys_mut(Context::Driving));
    ini.apply(config.keys_mut(Context::Walking));
    let keys = config.keys(Context::Driving);
    let working = ini.entries.iter().filter(|(command, binding)| {
        binding
            .chord()
            .is_some_and(|c| keys.resolve(c.key, c.modifiers) == Some((**command).into()))
    });
    eprintln!(
        "{} commands, {} with a key, {} of them work, {} defaults gave way, {} conflicts",
        ini.entries.len(),
        ini.entries.values().filter(|b| b.key.is_some()).count(),
        working.count(),
        lost.len(),
        keys.conflicts().len(),
    );
    for warning in ini.warnings.iter().chain(&lost) {
        eprintln!("  {warning}");
    }
    for conflict in keys.conflicts() {
        let names: Vec<_> = conflict.actions.iter().map(|a| a.name()).collect();
        eprintln!("  {}: {}", conflict.chord, names.join(", "));
    }
    assert!(ini.entries.len() > 100);
    assert!(ini.warnings.iter().all(|w| w.line.is_some()));
    assert_eq!(config.keys(Context::Walking).conflicts(), []);
    let (back, _) = InputConfig::from_toml(&config.to_toml());
    assert_eq!(back, config);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_keyboard_file_is_changed_in_place() {
    let Some(bytes) = file("eu07_input-keyboard.ini") else {
        return;
    };
    let lines = |bytes: &[u8]| -> Vec<Vec<u8>> { bytes.split(|b| *b == b'\n').map(<[u8]>::to_vec).collect() };
    let mut file = KeyboardFile::read(&bytes).unwrap();
    assert_eq!(file.to_bytes(), bytes);
    let before = lines(&bytes);

    file.set(Command::BatteryToggle, Some("ctrl+shift+f11".parse().unwrap()))
        .unwrap();
    let after = lines(&file.to_bytes());
    let changed = before.iter().zip(&after).filter(|(a, b)| a != b).count();
    assert_eq!((after.len(), changed), (before.len(), 1));

    // the keys of the player as RuSzyna has them, then those for a laptop
    let mut config = InputConfig::default();
    KeyboardIni::read(&bytes).apply(config.keys_mut(Context::Driving));
    for (name, map) in [
        ("own", config.keys(Context::Driving).clone()),
        ("laptop", KeyLayout::Laptop.keys(Context::Driving)),
    ] {
        let mut file = KeyboardFile::read(&bytes).unwrap();
        let warnings = file.update(&map);
        let after = lines(&file.to_bytes());
        let changed = before.iter().zip(&after).filter(|(a, b)| a != b).count();
        eprintln!(
            "{name}: {changed} of {} lines changed, {} added, {} warnings",
            before.len(),
            after.len() - before.len(),
            warnings.len()
        );
        let mut back = InputConfig::default();
        file.bindings().apply(back.keys_mut(Context::Driving));
        let keys = back.keys(Context::Driving);
        for command in Command::ALL {
            let wheel = |c: &&rsz_input::Chord| !c.key.is_wheel();
            let (mine, theirs) = (map.chords(*command), keys.chords(*command));
            assert_eq!(
                mine.iter().find(wheel),
                theirs.iter().find(wheel),
                "{name}: {}",
                command.name()
            );
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_files_of_the_other_devices_are_read() {
    let mut config = InputConfig::default();
    if let Some(bytes) = file("eu07_input-mouse.ini") {
        assert_eq!(read_mouse_ini(&bytes, config.keys_mut(Context::Driving)), []);
    }
    if let Some(bytes) = file("eu07_input-gamepad.ini") {
        let (driving, warnings) = read_gamepad_ini(&bytes);
        let PadMap { buttons, axes } = &driving;
        let bindings = axes.values().flat_map(|layers| layers.values());
        let pairs = bindings
            .clone()
            .filter(|b| matches!(b, AxisBinding::Pair { .. }))
            .count();
        let modes = buttons.values().filter(|b| **b == ButtonBinding::Mode).count();
        eprintln!(
            "gamepad: {} buttons ({modes} modes), {} bindings of axes ({pairs} pairs)",
            buttons.len(),
            bindings.count()
        );
        assert_eq!(warnings, []);
        assert_eq!(driving.faults(Context::Driving), []);
        config.pads.push(PadConfig {
            driving,
            ..PadConfig::default()
        });
    }
    if let Some(bytes) = file("eu07.ini") {
        let (desk, warnings) = read_desk_settings(&bytes);
        eprintln!("desk enabled: {}", desk.enabled);
        assert_eq!(warnings, []);
        config.desk = desk;
        let (head, warnings) = read_head_settings(&bytes);
        assert_eq!(warnings, []);
        let (motion, warnings) = read_motion_settings(&bytes);
        assert_eq!(warnings, []);
        eprintln!(
            "head tracking: {}, motion platform at \"{}\"",
            head.enabled, motion.address
        );
        assert!(!motion.enabled);
        (config.head, config.motion) = (head, motion);
    }
    if let Some(bytes) = file("eu07_input-uart.ini") {
        let (pins, warnings) = read_uart_ini(&bytes);
        eprintln!("desk: {} switches", pins.len());
        for warning in &warnings {
            eprintln!("  {warning}");
        }
        assert_eq!(warnings, []);
        config.desk.pins = pins;
    }
    let (back, warnings) = InputConfig::from_toml(&config.to_toml());
    assert_eq!((back, warnings), (config, vec![]));
}
