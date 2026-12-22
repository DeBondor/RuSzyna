// SPDX-License-Identifier: MPL-2.0
//! Reads the files of a real installation, whose folder is in `RSZ_MASZYNA_DIR`.

use rsz_input::{
    AxisBinding, ButtonBinding, Context, InputConfig, KeyboardIni, PadConfig, PadMap, read_desk_settings,
    read_gamepad_ini, read_mouse_ini, read_uart_ini,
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
