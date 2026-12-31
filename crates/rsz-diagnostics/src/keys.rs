// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/scriptedinput.cpp, input/keyboardinput.cpp
//! Key name lookup matching `eu07_input-keyboard.ini` and MaSzyna self-test scripts.

use rsz_input::{Key, Modifiers};

/// Parses a key name from the diagnostic protocol or a self-test script.
///
/// Accepts the short names of `application/scriptedinput.cpp` (`ctrl`, `shift`, `alt`, `esc`,
/// `enter`, `backspace`, `del`, `space`, `tab`, `insert`, `home`, `end`), single ASCII letters,
/// digits and punctuation (`'`, `,`, `-`, `.`, `/`, `;`, `=`, `[`, `\`, `]`, `` ` ``), function
/// keys `f1`–`f24` (case-insensitive), and every binding name of a key known to [`Key::from_name`]
/// (`num_0`–`num_9`, `num_+`, `page_up`, `left`, `delete`, etc.). The buttons and the wheel of the mouse, which bindings know as
/// keys too, are none here: they have the commands `button` and `wheel`.
pub fn parse_key(name: &str) -> Option<Key> {
    if name.is_empty() {
        return None;
    }
    match name {
        "ctrl" => return Some(Key::LeftCtrl),
        "shift" => return Some(Key::LeftShift),
        "alt" => return Some(Key::LeftAlt),
        "esc" => return Some(Key::Escape),
        "enter" => return Some(Key::Enter),
        "backspace" => return Some(Key::Backspace),
        "del" | "delete" => return Some(Key::Delete),
        "space" => return Some(Key::Space),
        "tab" => return Some(Key::Tab),
        "insert" => return Some(Key::Insert),
        "home" => return Some(Key::Home),
        "end" => return Some(Key::End),
        _ => {}
    }

    if name.len() == 1 {
        let byte = name.as_bytes()[0];
        if byte.is_ascii_alphabetic() {
            let lower = (byte.to_ascii_lowercase()) as char;
            let mut buf = [0u8; 1];
            return Key::from_name(lower.encode_utf8(&mut buf));
        }
        if byte.is_ascii_digit() || b"',-./;=[\\]`".contains(&byte) {
            return Key::from_name(name);
        }
    }

    if name.len() > 1
        && matches!(name.as_bytes()[0], b'f' | b'F')
        && name.as_bytes()[1].is_ascii_digit()
        && name[1..].bytes().all(|b| b.is_ascii_digit())
    {
        let number: u8 = name[1..].parse().ok()?;
        return match number {
            1 => Some(Key::F1),
            2 => Some(Key::F2),
            3 => Some(Key::F3),
            4 => Some(Key::F4),
            5 => Some(Key::F5),
            6 => Some(Key::F6),
            7 => Some(Key::F7),
            8 => Some(Key::F8),
            9 => Some(Key::F9),
            10 => Some(Key::F10),
            11 => Some(Key::F11),
            12 => Some(Key::F12),
            13 => Some(Key::F13),
            14 => Some(Key::F14),
            15 => Some(Key::F15),
            16 => Some(Key::F16),
            17 => Some(Key::F17),
            18 => Some(Key::F18),
            19 => Some(Key::F19),
            20 => Some(Key::F20),
            21 => Some(Key::F21),
            22 => Some(Key::F22),
            23 => Some(Key::F23),
            24 => Some(Key::F24),
            _ => None,
        };
    }

    Key::from_name(name).filter(|key| !is_of_mouse(*key))
}

fn is_of_mouse(key: Key) -> bool {
    key.is_wheel()
        || matches!(
            key,
            Key::MouseLeft | Key::MouseRight | Key::MouseMiddle | Key::MouseBack | Key::MouseForward
        )
}

/// Applies a press or release of `key` to `modifiers`.
pub fn update_modifiers(modifiers: &mut Modifiers, key: Key, pressed: bool) {
    match key {
        Key::LeftCtrl | Key::RightCtrl => modifiers.ctrl = pressed,
        Key::LeftShift | Key::RightShift => modifiers.shift = pressed,
        Key::LeftAlt | Key::RightAlt => modifiers.alt = pressed,
        _ => {}
    }
}
