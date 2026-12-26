// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/keyboardinput.cpp (dump_bindings)
//! Changing the player's `eu07_input-keyboard.ini`. The C++ writes the whole file anew; here only the keys on the lines
//! concerned change, and descriptions, comments, order and line ends stay.

use crate::action::Action;
use crate::bindings::KeyMap;
use crate::command::Command;
use crate::defaults::{MASZYNA_KEYS, MORE_COMMANDS};
use crate::key::Chord;
use crate::keyboard_ini::KeyboardIni;
use crate::warning::{LARGEST_FILE, Warning, Warnings};
use std::ops::Range;

/// The text of an `eu07_input-keyboard.ini`, to be changed and written back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyboardFile {
    /// The lines with their ends. They needn't be UTF-8: old files have Polish letters in the code page of Windows.
    lines: Vec<Vec<u8>>,
}

/// Why a file can't be changed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum KeyboardFileError {
    /// It has more than 1 MiB, so it is something else.
    #[error("the file is larger than 1 MiB")]
    TooLarge,
    /// MaSzyna has no name for the key, or doesn't know Alt.
    #[error("MaSzyna doesn't know the key \"{0}\"")]
    UnknownKey(Chord),
}

const BOM: &[u8] = b"\xEF\xBB\xBF";

fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

fn is_end(byte: u8) -> bool {
    matches!(byte, b'\n' | b'\r')
}

/// The places of the words of a line, without its end.
fn words(line: &[u8]) -> Vec<Range<usize>> {
    let mut start = if line.starts_with(BOM) { BOM.len() } else { 0 };
    let end = line.iter().rposition(|b| !is_end(*b)).map_or(0, |last| last + 1);
    let mut found = Vec::new();
    while let Some(skip) = line
        .get(start..end)
        .and_then(|rest| rest.iter().position(|b| !is_blank(*b)))
    {
        start += skip;
        let rest = line.get(start..end).unwrap_or_default();
        let length = rest.iter().position(|b| is_blank(*b)).unwrap_or(rest.len());
        found.push(start..start + length);
        start += length;
    }
    found
}

fn command_of(line: &[u8]) -> Option<Command> {
    let name = line.get(words(line).first()?.clone())?;
    Command::from_name(&std::str::from_utf8(name).ok()?.to_ascii_lowercase())
}

/// As the file writes a combination, if it can.
fn written(chord: Chord) -> Option<String> {
    chord.key.glfw_code()?;
    if chord.modifiers.alt {
        return None;
    }
    let ctrl = if chord.modifiers.ctrl { "ctrl " } else { "" };
    let shift = if chord.modifiers.shift { "shift " } else { "" };
    Some(format!("{ctrl}{shift}{}", chord.key.name()))
}

impl KeyboardFile {
    /// Takes the contents of the file. Nothing at all makes a new file.
    pub fn read(bytes: &[u8]) -> Result<Self, KeyboardFileError> {
        if bytes.len() > LARGEST_FILE {
            return Err(KeyboardFileError::TooLarge);
        }
        let mut lines = Vec::new();
        let mut line = Vec::new();
        for (i, byte) in bytes.iter().enumerate() {
            line.push(*byte);
            let ends = *byte == b'\n' || *byte == b'\r' && bytes.get(i + 1) != Some(&b'\n');
            if ends {
                lines.push(std::mem::take(&mut line));
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        Ok(Self { lines })
    }

    /// The contents to write. Without changes they are what was read, to the byte.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.lines.concat()
    }

    /// What the file says now.
    pub fn bindings(&self) -> KeyboardIni {
        KeyboardIni::read(&self.to_bytes())
    }

    /// Gives a command a key, or none. A command the file doesn't have gets a new line at its end.
    pub fn set(&mut self, command: Command, chord: Option<Chord>) -> Result<(), KeyboardFileError> {
        let keys = match chord {
            Some(chord) => written(chord).ok_or(KeyboardFileError::UnknownKey(chord))?,
            None => "none".to_owned(),
        };
        let mut place = None;
        for (i, line) in self.lines.iter().enumerate() {
            if command_of(line) == Some(command) {
                // the last line counts, but one with a command alone means nothing
                let counts = words(line).len() > 1;
                if counts || !matches!(place, Some((_, true))) {
                    place = Some((i, counts));
                }
            }
        }
        if let Some(line) = place.and_then(|(i, _)| self.lines.get_mut(i)) {
            replace_keys(line, &keys);
        } else {
            let end = self.line_end();
            if let Some(last) = self
                .lines
                .last_mut()
                .filter(|line| !line.last().is_some_and(|b| is_end(*b)))
            {
                last.extend(&end);
            }
            let mut line = format!("{} {keys}", command.name()).into_bytes();
            line.extend(end);
            self.lines.push(line);
        }
        Ok(())
    }

    /// The line end the file uses; the one of Windows for a new file, as the C++ writes it.
    fn line_end(&self) -> Vec<u8> {
        let first = self.lines.first().map(Vec::as_slice).unwrap_or_default();
        let content = first.iter().rposition(|b| !is_end(*b)).map_or(0, |last| last + 1);
        match first.get(content..) {
            Some(end) if !end.is_empty() => end.to_vec(),
            _ => b"\r\n".to_vec(),
        }
    }

    /// Changes the file so that MaSzyna has the keys of the map at the controls. The commands which have them already are left
    /// alone, in the file or out of it. Returns what the file can't say: MaSzyna knows one key to a command, without
    /// Alt, and keeps the mouse wheel in another file.
    pub fn update(&mut self, map: &KeyMap) -> Vec<Warning> {
        let mut warnings = Warnings::default();
        let now = self.bindings().entries;
        let wanted = |command: Command| {
            let chords = map.chords(command).iter().copied();
            chords
                .filter(|chord| written(*chord).is_some())
                .collect::<Vec<_>>()
        };
        for command in Command::ALL.iter().copied() {
            let name = command.name();
            let chords = wanted(command);
            let unknown = map
                .chords(command)
                .iter()
                .filter(|c| !c.key.is_wheel() && !chords.contains(c));
            for chord in unknown.chain(chords.iter().skip(1)) {
                warnings.add(
                    None,
                    format!("\"{name}\" can't have the key \"{chord}\" as well in MaSzyna"),
                );
            }
            let present = match now.get(&command) {
                Some(binding) => binding.chord(),
                None => {
                    // the ones RuSzyna adds need no line until the player changes them
                    let mut known = MASZYNA_KEYS.iter().chain(MORE_COMMANDS);
                    let default = known.find(|(c, _)| *c == command);
                    default.map(|(_, chord)| *chord)
                }
            };
            let chord = chords.first().copied();
            if chord == present {
                continue;
            }
            // of two commands with one key the later works, so the earlier is without one already
            let is_dead = |key: Chord| {
                let holders = map.holders(key);
                holders
                    .iter()
                    .any(|holder| matches!(holder, Action::Command(c) if *c > command))
            };
            if chord.is_none() && present.is_some_and(is_dead) {
                continue;
            }
            if let Err(error) = self.set(command, chord) {
                warnings.add(None, error.to_string());
            }
        }
        warnings.finish()
    }
}

/// Puts other keys in the line, between the name of the command and the description.
fn replace_keys(line: &mut Vec<u8>, keys: &str) {
    let words = words(line);
    let Some((name, rest)) = words.split_first() else {
        return;
    };
    // Where the slashes stick to a word MaSzyna doesn't see a description, but the player means one.
    let slashes = rest.iter().find_map(|word| {
        let text = line.get(word.clone())?;
        let start = word.start + text.windows(2).position(|pair| pair == b"//")?;
        Some((start, start + 2 < word.end))
    });
    let (end, sticks) = slashes.unwrap_or((line.len(), false));
    if sticks {
        line.insert(end + 2, b' ');
    }
    let old = rest.iter().filter(|word| word.start < end);
    let start = old.clone().map(|word| word.start).next();
    let last = old.map(|word| word.end.min(end)).next_back();
    let (place, keys) = match (start.zip(last), slashes) {
        (Some((start, last)), Some(_)) if last == end => (start..last, format!("{keys} ")),
        (Some((start, last)), _) => (start..last, keys.to_owned()),
        (None, Some(_)) => (end..end, format!("{keys} ")),
        (None, None) => (name.end..name.end, format!(" {keys}")),
    };
    line.splice(place, keys.into_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{Context, PlayerAction};
    use crate::bindings::OnConflict;
    use crate::command::Command as C;
    use crate::defaults::default_keys;
    use crate::key::Key;
    use crate::layout::KeyLayout;
    use proptest::prelude::*;

    // the second line has a Polish letter in the code page of Windows
    const FILE: &[u8] =
        b"// my keys\r\nBatteryToggle   j\t// w\xB3\xB9cz bateri\xEA\r\n\r\nradiotoggle ctrl shift r\r\n\
        hornlowactivate // no key\r\nbatterytoggle\r\nnosuchcommand x";

    fn changed(command: C, chord: Option<Chord>) -> Vec<u8> {
        let mut file = KeyboardFile::read(FILE).unwrap();
        file.set(command, chord).unwrap();
        let entry = file.bindings().entries[&command].clone();
        assert_eq!(entry.chord(), chord);
        file.to_bytes()
    }

    /// The one line of the file which changed, before and after.
    fn difference(after: &[u8]) -> (String, String) {
        let split =
            |bytes: &[u8]| -> Vec<Vec<u8>> { bytes.split(|b| *b == b'\n').map(<[u8]>::to_vec).collect() };
        let (before, after) = (split(FILE), split(after));
        assert_eq!(before.len(), after.len());
        let mut pairs = before.iter().zip(&after).filter(|(a, b)| a != b);
        let (a, b) = pairs.next().unwrap();
        assert_eq!(pairs.next(), None);
        let text = |line: &[u8]| String::from_utf8_lossy(line).into_owned();
        (text(a), text(b))
    }

    #[test]
    fn a_file_which_is_not_changed_stays_as_it_is() {
        assert_eq!(KeyboardFile::read(FILE).unwrap().to_bytes(), FILE);
        let huge = vec![b'a'; LARGEST_FILE + 1];
        assert_eq!(KeyboardFile::read(&huge), Err(KeyboardFileError::TooLarge));
    }

    #[test]
    fn only_the_keys_of_the_line_change() {
        let after = changed(C::BatteryToggle, Some(Chord::ctrl_shift(Key::NumAdd)));
        let (_, line) = difference(&after);
        assert_eq!(
            line,
            "BatteryToggle   ctrl shift num_+\t// w\u{FFFD}\u{FFFD}cz bateri\u{FFFD}\r"
        );
        // the bytes of the description too
        assert!(after.windows(6).any(|w| w == b"w\xB3\xB9cz "));
        let (_, line) = difference(&changed(C::RadioToggle, None));
        assert_eq!(line, "radiotoggle none\r");
        let (_, line) = difference(&changed(C::HornLowActivate, Some(Chord::shift(Key::A))));
        assert_eq!(line, "hornlowactivate shift a // no key\r");
    }

    #[test]
    fn a_comment_stuck_to_the_key_is_kept() {
        for (before, after) in [
            ("batterytoggle j//on board", "batterytoggle k // on board"),
            ("batterytoggle j //on j", "batterytoggle k // on j"),
            ("batterytoggle //on", "batterytoggle k // on"),
            ("batterytoggle  ctrl j  // on", "batterytoggle  k  // on"),
        ] {
            let mut file = KeyboardFile::read(before.as_bytes()).unwrap();
            file.set(C::BatteryToggle, Some(Chord::plain(Key::K))).unwrap();
            assert_eq!(String::from_utf8(file.to_bytes()).unwrap(), after);
            let binding = &file.bindings().entries[&C::BatteryToggle];
            assert_eq!(binding.chord(), Some(Chord::plain(Key::K)));
        }
    }

    #[test]
    fn a_new_command_gets_a_line_of_its_own() {
        let after = changed(C::CompressorToggle, Some(Chord::plain(Key::K)));
        let expected = [FILE, b"\r\ncompressortoggle k\r\n"].concat();
        assert_eq!(after, expected);
        let mut file = KeyboardFile::read(b"batterytoggle j\n").unwrap();
        file.set(C::CompressorToggle, None).unwrap();
        assert_eq!(file.to_bytes(), b"batterytoggle j\ncompressortoggle none\n");
        let mut file = KeyboardFile::default();
        file.set(C::CompressorToggle, None).unwrap();
        assert_eq!(file.to_bytes(), b"compressortoggle none\r\n");
    }

    #[test]
    fn the_first_line_may_have_a_mark_before_it() {
        let mut file = KeyboardFile::read(b"\xEF\xBB\xBFbatterytoggle").unwrap();
        file.set(C::BatteryToggle, Some(Chord::plain(Key::B))).unwrap();
        assert_eq!(file.to_bytes(), b"\xEF\xBB\xBFbatterytoggle b");
    }

    #[test]
    fn keys_maszyna_has_no_name_for_are_refused() {
        let mut file = KeyboardFile::default();
        let alt = "alt+a".parse().unwrap();
        for chord in [Chord::plain(Key::WheelUp), Chord::plain(Key::F13), alt] {
            let refused = file.set(C::BatteryToggle, Some(chord));
            assert_eq!(refused, Err(KeyboardFileError::UnknownKey(chord)));
        }
        assert_eq!(file, KeyboardFile::default());
    }

    #[test]
    fn the_standard_keys_need_no_file() {
        let mut file = KeyboardFile::default();
        assert_eq!(file.update(&default_keys(Context::Driving)), []);
        assert_eq!(file.to_bytes(), b"");
    }

    /// The keys of the commands which a file of MaSzyna can have.
    fn sayable(map: &KeyMap) -> Vec<(C, Chord)> {
        let commands = C::ALL.iter();
        let chords = commands.flat_map(|c| map.chords(*c).iter().map(|chord| (*c, *chord)));
        chords.filter(|(_, chord)| written(*chord).is_some()).collect()
    }

    #[test]
    fn a_layout_can_be_taken_to_maszyna_and_back() {
        let laptop = KeyLayout::Laptop.keys(Context::Driving);
        let mut file = KeyboardFile::read(FILE).unwrap();
        assert_eq!(file.update(&laptop), []);
        let mut back = default_keys(Context::Driving);
        file.bindings().apply(&mut back);
        assert_eq!(sayable(&back), sayable(&laptop));
        // the second time there is nothing left to do
        let once = file.clone();
        file.update(&laptop);
        assert_eq!(file, once);
    }

    #[test]
    fn what_the_file_cannot_say_is_told() {
        let mut map = default_keys(Context::Driving);
        map.add(C::BatteryToggle, "alt+b".parse().unwrap(), OnConflict::Refuse)
            .unwrap();
        map.add(C::BatteryToggle, Chord::ctrl(Key::B), OnConflict::Refuse)
            .unwrap();
        let mut file = KeyboardFile::default();
        let warnings = file.update(&map);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert_eq!(file, KeyboardFile::default());
    }

    #[test]
    fn a_key_taken_by_an_action_of_ruszyna_is_free_in_maszyna_too() {
        let mut map = default_keys(Context::Driving);
        map.add(PlayerAction::Chat, Chord::plain(Key::J), OnConflict::Take)
            .unwrap();
        let mut file = KeyboardFile::default();
        assert_eq!(file.update(&map), []);
        assert_eq!(file.to_bytes(), b"batterytoggle none\r\n");
    }

    proptest! {
        #[test]
        fn any_file_can_be_changed(
            words in proptest::collection::vec(prop_oneof![
                Just("batterytoggle"), Just("BatteryToggle"), Just("shift"), Just("//"), Just("\n"), Just("\r\n"), Just("\r"),
                Just("num_+"), Just("none"), Just("é"), Just("a//b"), Just("//b"), Just("\t"), Just("radiotoggle"),
            ], 0..40),
            key in proptest::option::of(any::<prop::sample::Index>()),
        ) {
            let text = words.join(" ");
            let mut file = KeyboardFile::read(text.as_bytes()).unwrap();
            prop_assert_eq!(file.to_bytes(), text.as_bytes());
            let mut expected = file.bindings();
            let keys: Vec<Key> = Key::ALL.iter().copied().filter(|k| k.glfw_code().is_some()).collect();
            let chord = key.map(|i| Chord::shift(*i.get(&keys)));
            file.set(C::BatteryToggle, chord).unwrap();
            let mut after = file.bindings();
            prop_assert_eq!(after.entries.remove(&C::BatteryToggle).unwrap().chord(), chord);
            expected.entries.remove(&C::BatteryToggle);
            prop_assert_eq!(after.entries, expected.entries);
        }

        #[test]
        fn any_bytes_are_kept(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
            let mut file = KeyboardFile::read(&bytes).unwrap();
            prop_assert_eq!(file.to_bytes(), bytes);
            file.update(&default_keys(Context::Driving));
        }
    }
}
