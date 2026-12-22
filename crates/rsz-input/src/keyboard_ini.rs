// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/keyboardinput.cpp (recall_bindings, yield_default)
//! The player's `eu07_input-keyboard.ini`.

use crate::action::{Action, Context};
use crate::bindings::{KeyMap, OnConflict};
use crate::command::Command;
use crate::key::{Chord, Key, Modifiers};
use crate::warning::{Warning, Warnings, decode, excerpt};
use std::collections::BTreeMap;

/// One entry of the file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IniBinding {
    /// Nothing for `none`, and for a line with modifiers only.
    pub key: Option<Key>,
    /// Whether Shift has to be held.
    pub shift: bool,
    /// Whether Ctrl has to be held.
    pub ctrl: bool,
    /// The text after `//`.
    pub description: String,
}

impl IniBinding {
    /// The combination of keys, if there is a key.
    pub fn chord(&self) -> Option<Chord> {
        let modifiers = Modifiers {
            shift: self.shift,
            ctrl: self.ctrl,
            alt: false,
        };
        self.key.map(|key| Chord::new(key, modifiers))
    }
}

/// What a keyboard file says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyboardIni {
    /// The last entry of each command.
    pub entries: BTreeMap<Command, IniBinding>,
    /// What couldn't be read.
    pub warnings: Vec<Warning>,
}

impl KeyboardIni {
    /// Reads the file. A line has the name of a command, then `shift`, `ctrl` and a key in any order, then a description after
    /// `//`. Of several keys the last one counts; so does the last line of a command. A line with a command alone means nothing.
    pub fn read(bytes: &[u8]) -> Self {
        Self::read_lines(bytes, false)
    }

    /// The C++ takes a line which begins with `//` for one about an unknown command, which `strict` does too.
    fn read_lines(bytes: &[u8], strict: bool) -> Self {
        let mut warnings = Warnings::default();
        let text = decode(bytes, &mut warnings);
        let mut entries = BTreeMap::new();
        for (line, content) in numbered_lines(&text) {
            let mut words = content.split([' ', '\t']).filter(|w| !w.is_empty());
            let Some(name) = words.next().map(str::to_ascii_lowercase) else {
                continue;
            };
            let Some(command) = Command::from_name(&name) else {
                if strict || !name.starts_with("//") {
                    let name = excerpt(&name);
                    warnings.add(
                        line,
                        format!("Keyboard binding defined for unknown command, \"{name}\""),
                    );
                }
                continue;
            };
            let mut words = words.peekable();
            if words.peek().is_some() {
                entries.insert(command, read_entry(words, line, &mut warnings));
            }
        }
        Self {
            entries,
            warnings: warnings.finish(),
        }
    }

    /// Puts the keys of the file into a map. Returns what was left without a key by that.
    ///
    /// The file only knows the seat, so at the controls it wins over the defaults: one whose key the file gives to another
    /// command loses it. On foot a key which already does something keeps doing it.
    pub fn apply(&self, map: &mut KeyMap) -> Vec<Warning> {
        let mut warnings = Warnings::default();
        for (command, binding) in &self.entries {
            let action = Action::from(*command);
            if map.check(action).is_err() {
                continue;
            }
            // MaSzyna can't bind the wheel this way, so a default on it isn't replaced
            let mut chords: Vec<Chord> = map.chords(action).to_vec();
            chords.retain(|chord| chord.key.is_wheel());
            if map.set(action, &chords).is_err() {
                continue;
            }
            let Some(chord) = binding.chord() else {
                continue;
            };
            if map.context() == Context::Walking {
                // refused if taken, which is what is wanted
                let _holders = map.add(action, chord, OnConflict::Refuse);
                continue;
            }
            for holder in map.holders(chord) {
                let listed = matches!(holder, Action::Command(c) if self.entries.contains_key(&c));
                if listed {
                    continue;
                }
                map.remove(holder, chord);
                if map.chords(holder).is_empty() {
                    let (loser, winner) = (holder.name(), action.name());
                    warnings.add(
                        None,
                        format!(
                            "\"{loser}\" is left without a key, its default one is bound to \"{winner}\""
                        ),
                    );
                }
            }
            chords.push(chord);
            // checked above
            let _set = map.set(action, &chords);
        }
        warnings.finish()
    }
}

/// The lines with their numbers, whether they end with `\n`, `\r\n` or, as on old Macs, with `\r`.
pub(crate) fn numbered_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut number = 1;
    let mut after_return = false;
    text.split_inclusive(['\n', '\r']).filter_map(move |piece| {
        let content = piece.trim_end_matches(['\n', '\r']);
        let line = number;
        let end_of_pair = after_return && piece == "\n";
        if !end_of_pair {
            number += 1;
        }
        after_return = piece.ends_with('\r');
        (!content.is_empty()).then_some((line, content))
    })
}

fn read_entry<'a>(words: impl Iterator<Item = &'a str>, line: usize, warnings: &mut Warnings) -> IniBinding {
    let mut binding = IniBinding::default();
    let mut words = words;
    for word in words.by_ref() {
        match word.to_ascii_lowercase().as_str() {
            "//" => break,
            "shift" => binding.shift = true,
            "ctrl" => binding.ctrl = true,
            "none" => binding = IniBinding::default(),
            name => {
                // only the keys MaSzyna knows: the others didn't work there, so nobody means them
                if let Some(key) = Key::from_name(name).filter(|k| k.glfw_code().is_some()) {
                    binding.key = Some(key);
                } else {
                    let name = excerpt(name);
                    warnings.add(
                        line,
                        format!("Keyboard binding included unrecognized key, \"{name}\""),
                    );
                }
            }
        }
    }
    binding.description = words.collect::<Vec<_>>().join(" ");
    binding
}

impl Key {
    /// The number GLFW has for the key, for the keys the files of MaSzyna can name.
    pub fn glfw_code(self) -> Option<u16> {
        use Key as K;
        // the letters, digits and so on follow one another in both lists
        for (first, last, code) in [
            (K::A, K::Z, 65),
            (K::Digit0, K::Digit9, 48),
            (K::F1, K::F12, 290),
            (K::Num0, K::Num9, 320),
        ] {
            if (first..=last).contains(&self) {
                return Some(code + self as u16 - first as u16);
            }
        }
        match self {
            K::Space => Some(32),
            K::Quote => Some(39),
            K::Comma => Some(44),
            K::Minus => Some(45),
            K::Period => Some(46),
            K::Slash => Some(47),
            K::Semicolon => Some(59),
            K::Equal => Some(61),
            K::BracketLeft => Some(91),
            K::Backslash => Some(92),
            K::BracketRight => Some(93),
            K::Escape => Some(256),
            K::Enter => Some(257),
            K::Tab => Some(258),
            K::Backspace => Some(259),
            K::Insert => Some(260),
            K::Delete => Some(261),
            K::Right => Some(262),
            K::Left => Some(263),
            K::Down => Some(264),
            K::Up => Some(265),
            K::PageUp => Some(266),
            K::PageDown => Some(267),
            K::Home => Some(268),
            K::End => Some(269),
            K::Pause => Some(284),
            K::NumDecimal => Some(330),
            K::NumDivide => Some(331),
            K::NumMultiply => Some(332),
            K::NumSubtract => Some(333),
            K::NumAdd => Some(334),
            K::NumEnter => Some(335),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "keyboard_ini_tests.rs"]
mod tests;
