// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_keyboard_recall_characterisation.cpp
//! Tests of reading `eu07_input-keyboard.ini`.

use super::*;
use crate::action::PlayerAction;
use crate::command::Command as C;
use crate::defaults::{MASZYNA_KEYS, default_keys};
use proptest::prelude::*;
use std::fmt::Write as _;

/// The generator of the C++ standard library the files were drawn with.
struct Mt19937 {
    state: Vec<u32>,
    index: usize,
}

impl Mt19937 {
    fn new(seed: u32) -> Self {
        let mut state = vec![seed];
        for i in 1..624u32 {
            let last = state[state.len() - 1];
            state.push(1_812_433_253u32.wrapping_mul(last ^ (last >> 30)).wrapping_add(i));
        }
        Self { state, index: 624 }
    }

    fn next(&mut self) -> u32 {
        if self.index == 624 {
            for i in 0..624 {
                let y = (self.state[i] & 0x8000_0000) | (self.state[(i + 1) % 624] & 0x7FFF_FFFF);
                let odd = if y & 1 == 1 { 0x9908_B0DF } else { 0 };
                self.state[i] = self.state[(i + 397) % 624] ^ (y >> 1) ^ odd;
            }
            self.index = 0;
        }
        let mut y = self.state[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9D2C_5680;
        y ^= (y << 15) & 0xEFC6_0000;
        y ^ (y >> 18)
    }

    fn pick(&mut self, bound: usize) -> usize {
        self.next() as usize % bound
    }
}

/// The descriptions the C++ has in its default bindings, which its files would otherwise lose.
fn default_description(command: C) -> &'static str {
    match command {
        C::MoveLeft => "Move left",
        C::MoveRight => "Move right",
        C::MoveForward => "Move forwards",
        C::MoveBack => "Move backwards",
        C::MoveUp => "Move up",
        C::MoveDown => "Move down",
        C::TimeJumpLarge => "Big time jump (Debug Mode only)",
        C::TimeJumpSmall => "Small time jump (Debug Mode only)",
        C::VehicleMoveForwards => "Move the train forwards (Debug Mode only)",
        C::VehicleMoveBackwards => "Move the train backwards (Debug Mode only)",
        C::VehicleBoost => "Boost the train (Debug Mode only)",
        C::DebugToggle => "Toggle Debug Mode",
        C::PauseToggle => "Pause the game",
        C::SnapshotSave => "Save a snapshot of the simulation",
        _ => "",
    }
}

/// The number a command had when the C++ test was run: before the sixteen for the handles and the reducers of the wipers were there.
fn number_then(command: C) -> u16 {
    let added = C::Wiper1HandleSet.id()..=C::Wiper4ReducerSet.id();
    assert!(!added.contains(&command.id()));
    command.id() - if command.id() > *added.end() { 16 } else { 0 }
}

/// What `RecallKeyboard::read()` of the C++ test writes about a file.
fn reading_of(text: &str, with_defaults: bool) -> String {
    let mut bindings: BTreeMap<C, IniBinding> = BTreeMap::new();
    if with_defaults {
        for (command, chord) in MASZYNA_KEYS {
            let binding = IniBinding {
                key: Some(chord.key),
                shift: chord.modifiers.shift,
                ctrl: chord.modifiers.ctrl,
                description: default_description(*command).to_owned(),
            };
            bindings.insert(*command, binding);
        }
    }
    let ini = KeyboardIni::read_lines(text.as_bytes(), true);
    let recalled: Vec<C> = ini.entries.keys().copied().collect();
    bindings.extend(ini.entries);
    let mut out = String::from("read\n");
    for (command, binding) in &bindings {
        let mut code = binding.key.map_or(0, |k| u32::from(k.glfw_code().unwrap()));
        code |= if binding.shift { 0x10000 } else { 0 };
        code |= if binding.ctrl { 0x20000 } else { 0 };
        writeln!(
            out,
            "binding {} {code} [{}]",
            number_then(*command),
            binding.description
        )
        .unwrap();
    }
    for command in recalled {
        writeln!(out, "recalled {}", number_then(command)).unwrap();
    }
    for warning in ini.warnings {
        writeln!(out, "log {}", warning.text).unwrap();
    }
    out + "file kept\n"
}

#[test]
fn files_drawn_from_the_words_of_an_entry_are_read_as_the_cpp_reads_them() {
    const WORDS: [&str; 17] = [
        "shift", "ctrl", "none", "a", "z", "5", "f1", "space", "num_5", "page_up", "bogus", "//", "hello",
        "world", "shift", "ctrl", "a",
    ];
    let mut random = Mt19937::new(20_261_220);
    let mut hash: u64 = 14_695_981_039_346_656_037;
    for round in 0..400 {
        let mut text = String::new();
        for _ in 0..=random.pick(6) {
            match random.pick(8) {
                0 => text.push('\n'),
                1 => text.push_str("unknowncommand "),
                _ => {
                    text.push_str(C::ALL[random.pick(12)].name());
                    text.push(' ');
                }
            }
            for _ in 0..random.pick(7) {
                text.push_str(WORDS[random.pick(WORDS.len())]);
                text.push(' ');
            }
            text.push('\n');
        }
        for byte in reading_of(&text, round % 3 == 0).bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(1_099_511_628_211);
        }
    }
    assert_eq!(hash, 989_722_560_549_047_285);
}

fn entry(text: &str) -> IniBinding {
    let ini = KeyboardIni::read(text.as_bytes());
    ini.entries.into_values().next().unwrap_or_default()
}

#[test]
fn the_entries_of_a_file_are_read_as_they_were() {
    let modified = entry("aidriverdisable shift ctrl a\n");
    assert_eq!(modified.chord(), Some(Chord::ctrl_shift(Key::A)));
    assert_eq!(
        entry("aidriverdisable ctrl a b\n").chord(),
        Some(Chord::ctrl(Key::B))
    );
    assert_eq!(entry("aidriverdisable shift a none\n"), IniBinding::default());
    let described = entry("aidriverdisable a // the first word  and the others\n");
    assert_eq!(described.key, Some(Key::A));
    assert_eq!(described.description, "the first word and the others");
    let bare = KeyboardIni::read(b"aidriverdisable\n");
    assert_eq!(bare, KeyboardIni::default());
}

#[test]
fn faults_come_with_their_lines() {
    let ini = KeyboardIni::read(
        b"\xEF\xBB\xBFBatteryToggle J\r\n\r\nnosuchcommand a\r\nhornlowactivate shift bogus\r\n",
    );
    let lines: Vec<_> = ini.warnings.iter().map(|w| w.line).collect();
    assert_eq!(lines, [Some(3), Some(4)]);
    assert!(ini.warnings[1].to_string().starts_with("line 4: "));
    assert_eq!(ini.entries[&C::BatteryToggle].key, Some(Key::J));
    assert!(ini.entries[&C::HornLowActivate].shift);
}

#[test]
fn the_file_wins_over_the_defaults() {
    let mut map = default_keys(Context::Driving);
    // d is the default of the reverser, and v talks
    let ini = KeyboardIni::read(b"batterytoggle d\nradiotoggle v\nmastercontrollerincrease num_7\n");
    let warnings = ini.apply(&mut map);
    assert_eq!(
        map.resolve(Key::D, Modifiers::NONE),
        Some(C::BatteryToggle.into())
    );
    assert_eq!(map.resolve(Key::V, Modifiers::NONE), Some(C::RadioToggle.into()));
    assert_eq!(map.chords(C::ReverserIncrease), []);
    assert_eq!(map.chords(PlayerAction::PushToTalk), []);
    // the wheel stays
    assert_eq!(
        map.chords(C::MasterControllerIncrease),
        [Chord::plain(Key::WheelUp), Chord::plain(Key::Num7)]
    );
    assert!(
        warnings.iter().any(|w| w.text.contains("reverserincrease")),
        "{warnings:?}"
    );
}

#[test]
fn none_leaves_a_command_without_a_key() {
    let mut map = default_keys(Context::Driving);
    KeyboardIni::read(b"batterytoggle none\n").apply(&mut map);
    assert_eq!(map.chords(C::BatteryToggle), []);
}

#[test]
fn walking_keeps_its_keys() {
    let mut map = default_keys(Context::Walking);
    KeyboardIni::read(b"flashlighttoggle w\npausetoggle p\nbatterytoggle j\n").apply(&mut map);
    let forward = Some(PlayerAction::WalkForward.into());
    assert_eq!(map.resolve(Key::W, Modifiers::NONE), forward);
    assert_eq!(map.chords(C::PauseToggle), [Chord::plain(Key::P)]);
    assert_eq!(map.resolve(Key::J, Modifiers::NONE), None);
}

proptest! {
    #[test]
    fn any_bytes_are_taken(bytes in proptest::collection::vec(any::<u8>(), 0..400)) {
        KeyboardIni::read(&bytes);
    }

    #[test]
    fn words_in_any_order_are_taken(words in proptest::collection::vec(
        prop_oneof![Just("batterytoggle"), Just("shift"), Just("//"), Just("\n"), Just("num_+"), Just("\r"), Just("é")], 0..60,
    )) {
        let ini = KeyboardIni::read(words.join(" ").as_bytes());
        ini.apply(&mut default_keys(Context::Driving));
    }
}
