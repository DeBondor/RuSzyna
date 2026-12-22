// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/keyboardinput.cpp (keytonamemap)
//! Keys and combinations of keys, known by their place on the keyboard and independent of any window library.

use crate::text::Language;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use std::fmt;
use std::str::FromStr;

macro_rules! keys {
    ($($variant:ident $code:literal $name:literal $english:literal $polish:literal;)*) => {
        /// A key by its place on the keyboard, as on a US keyboard, whatever letter the layout of the player puts there.
        /// Mouse buttons and the wheel are keys as well, so that anything can be bound to them.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Key {
            $(#[doc = concat!("`", $name, "`")] $variant,)*
        }

        impl Key {
            /// Every key.
            pub const ALL: &[Key] = &[$(Key::$variant,)*];

            /// The name in binding files, the one MaSzyna uses where it knows the key.
            pub fn name(self) -> &'static str {
                match self { $(Key::$variant => $name,)* }
            }

            /// The `KeyboardEvent.code` of the web standard for the key. The names of winit's `KeyCode` are the same ones, so
            /// `Key::from_code(&format!("{code:?}"))` turns a key of winit into a `Key`.
            pub fn code(self) -> &'static str {
                match self { $(Key::$variant => $code,)* }
            }

            /// What is shown to the player.
            pub fn label(self, language: Language) -> &'static str {
                match (self, language) { $(
                    (Key::$variant, Language::English) => $english,
                    (Key::$variant, Language::Polish) => $polish,
                )* }
            }
        }
    };
}

keys! {
    A "KeyA" "a" "A" "A";
    B "KeyB" "b" "B" "B";
    C "KeyC" "c" "C" "C";
    D "KeyD" "d" "D" "D";
    E "KeyE" "e" "E" "E";
    F "KeyF" "f" "F" "F";
    G "KeyG" "g" "G" "G";
    H "KeyH" "h" "H" "H";
    I "KeyI" "i" "I" "I";
    J "KeyJ" "j" "J" "J";
    K "KeyK" "k" "K" "K";
    L "KeyL" "l" "L" "L";
    M "KeyM" "m" "M" "M";
    N "KeyN" "n" "N" "N";
    O "KeyO" "o" "O" "O";
    P "KeyP" "p" "P" "P";
    Q "KeyQ" "q" "Q" "Q";
    R "KeyR" "r" "R" "R";
    S "KeyS" "s" "S" "S";
    T "KeyT" "t" "T" "T";
    U "KeyU" "u" "U" "U";
    V "KeyV" "v" "V" "V";
    W "KeyW" "w" "W" "W";
    X "KeyX" "x" "X" "X";
    Y "KeyY" "y" "Y" "Y";
    Z "KeyZ" "z" "Z" "Z";
    Digit0 "Digit0" "0" "0" "0";
    Digit1 "Digit1" "1" "1" "1";
    Digit2 "Digit2" "2" "2" "2";
    Digit3 "Digit3" "3" "3" "3";
    Digit4 "Digit4" "4" "4" "4";
    Digit5 "Digit5" "5" "5" "5";
    Digit6 "Digit6" "6" "6" "6";
    Digit7 "Digit7" "7" "7" "7";
    Digit8 "Digit8" "8" "8" "8";
    Digit9 "Digit9" "9" "9" "9";
    Minus "Minus" "-" "-" "-";
    Equal "Equal" "=" "=" "=";
    Backquote "Backquote" "`" "`" "`";
    BracketLeft "BracketLeft" "[" "[" "[";
    BracketRight "BracketRight" "]" "]" "]";
    Backslash "Backslash" "\\" "\\" "\\";
    Semicolon "Semicolon" ";" ";" ";";
    Quote "Quote" "'" "'" "'";
    Comma "Comma" "," "," ",";
    Period "Period" "." "." ".";
    Slash "Slash" "/" "/" "/";
    IntlBackslash "IntlBackslash" "iso_backslash" "\\ (next to Shift)" "\\ (obok Shift)";
    Space "Space" "space" "Space" "Spacja";
    Enter "Enter" "enter" "Enter" "Enter";
    Tab "Tab" "tab" "Tab" "Tab";
    Backspace "Backspace" "backspace" "Backspace" "Backspace";
    Escape "Escape" "esc" "Esc" "Esc";
    Insert "Insert" "insert" "Insert" "Insert";
    Delete "Delete" "delete" "Delete" "Delete";
    Home "Home" "home" "Home" "Home";
    End "End" "end" "End" "End";
    PageUp "PageUp" "page_up" "Page Up" "Page Up";
    PageDown "PageDown" "page_down" "Page Down" "Page Down";
    Left "ArrowLeft" "left" "Left arrow" "Strzałka w lewo";
    Right "ArrowRight" "right" "Right arrow" "Strzałka w prawo";
    Up "ArrowUp" "up" "Up arrow" "Strzałka w górę";
    Down "ArrowDown" "down" "Down arrow" "Strzałka w dół";
    Pause "Pause" "pause" "Pause" "Pause";
    PrintScreen "PrintScreen" "print_screen" "Print Screen" "Print Screen";
    ScrollLock "ScrollLock" "scroll_lock" "Scroll Lock" "Scroll Lock";
    CapsLock "CapsLock" "caps_lock" "Caps Lock" "Caps Lock";
    NumLock "NumLock" "num_lock" "Num Lock" "Num Lock";
    F1 "F1" "f1" "F1" "F1";
    F2 "F2" "f2" "F2" "F2";
    F3 "F3" "f3" "F3" "F3";
    F4 "F4" "f4" "F4" "F4";
    F5 "F5" "f5" "F5" "F5";
    F6 "F6" "f6" "F6" "F6";
    F7 "F7" "f7" "F7" "F7";
    F8 "F8" "f8" "F8" "F8";
    F9 "F9" "f9" "F9" "F9";
    F10 "F10" "f10" "F10" "F10";
    F11 "F11" "f11" "F11" "F11";
    F12 "F12" "f12" "F12" "F12";
    F13 "F13" "f13" "F13" "F13";
    F14 "F14" "f14" "F14" "F14";
    F15 "F15" "f15" "F15" "F15";
    F16 "F16" "f16" "F16" "F16";
    F17 "F17" "f17" "F17" "F17";
    F18 "F18" "f18" "F18" "F18";
    F19 "F19" "f19" "F19" "F19";
    F20 "F20" "f20" "F20" "F20";
    F21 "F21" "f21" "F21" "F21";
    F22 "F22" "f22" "F22" "F22";
    F23 "F23" "f23" "F23" "F23";
    F24 "F24" "f24" "F24" "F24";
    Num0 "Numpad0" "num_0" "Num 0" "Num 0";
    Num1 "Numpad1" "num_1" "Num 1" "Num 1";
    Num2 "Numpad2" "num_2" "Num 2" "Num 2";
    Num3 "Numpad3" "num_3" "Num 3" "Num 3";
    Num4 "Numpad4" "num_4" "Num 4" "Num 4";
    Num5 "Numpad5" "num_5" "Num 5" "Num 5";
    Num6 "Numpad6" "num_6" "Num 6" "Num 6";
    Num7 "Numpad7" "num_7" "Num 7" "Num 7";
    Num8 "Numpad8" "num_8" "Num 8" "Num 8";
    Num9 "Numpad9" "num_9" "Num 9" "Num 9";
    NumAdd "NumpadAdd" "num_+" "Num +" "Num +";
    NumSubtract "NumpadSubtract" "num_-" "Num -" "Num -";
    NumMultiply "NumpadMultiply" "num_*" "Num *" "Num *";
    NumDivide "NumpadDivide" "num_/" "Num /" "Num /";
    NumDecimal "NumpadDecimal" "num_." "Num ." "Num .";
    NumEqual "NumpadEqual" "num_=" "Num =" "Num =";
    NumEnter "NumpadEnter" "num_enter" "Num Enter" "Num Enter";
    LeftShift "ShiftLeft" "lshift" "Left Shift" "Lewy Shift";
    LeftCtrl "ControlLeft" "lctrl" "Left Ctrl" "Lewy Ctrl";
    LeftAlt "AltLeft" "lalt" "Left Alt" "Lewy Alt";
    LeftSuper "SuperLeft" "lsuper" "Left Super" "Lewy Super";
    RightShift "ShiftRight" "rshift" "Right Shift" "Prawy Shift";
    RightCtrl "ControlRight" "rctrl" "Right Ctrl" "Prawy Ctrl";
    RightAlt "AltRight" "ralt" "Right Alt" "Prawy Alt";
    RightSuper "SuperRight" "rsuper" "Right Super" "Prawy Super";
    Menu "ContextMenu" "menu" "Menu" "Menu";
    MouseLeft "MouseLeft" "mouse_left" "Left mouse button" "Lewy przycisk myszy";
    MouseRight "MouseRight" "mouse_right" "Right mouse button" "Prawy przycisk myszy";
    MouseMiddle "MouseMiddle" "mouse_middle" "Middle mouse button" "Środkowy przycisk myszy";
    MouseBack "MouseBack" "mouse_back" "Mouse button 4" "Przycisk myszy 4";
    MouseForward "MouseForward" "mouse_forward" "Mouse button 5" "Przycisk myszy 5";
    WheelUp "WheelUp" "wheel_up" "Mouse wheel up" "Kółko myszy w górę";
    WheelDown "WheelDown" "wheel_down" "Mouse wheel down" "Kółko myszy w dół";
}

impl Key {
    /// The key of a name used in binding files.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|k| k.name() == name)
    }

    /// The key of a `KeyboardEvent.code` or of the name of a winit `KeyCode`.
    pub fn from_code(code: &str) -> Option<Self> {
        // what the web standard and winit call differently
        let code = match code {
            "MetaLeft" => "SuperLeft",
            "MetaRight" => "SuperRight",
            other => other,
        };
        Self::ALL.iter().copied().find(|k| k.code() == code)
    }

    /// Whether the key is a turn of the wheel, which has no moment of being let go.
    pub fn is_wheel(self) -> bool {
        matches!(self, Key::WheelUp | Key::WheelDown)
    }

    /// Whether the key changes what other keys do.
    pub fn is_modifier(self) -> bool {
        self.modifier() != Modifiers::NONE
    }

    /// The modifier the key is, if it is one.
    pub(crate) fn modifier(self) -> Modifiers {
        let mut modifiers = Modifiers::NONE;
        match self {
            Key::LeftShift | Key::RightShift => modifiers.shift = true,
            Key::LeftCtrl | Key::RightCtrl => modifiers.ctrl = true,
            Key::LeftAlt | Key::RightAlt => modifiers.alt = true,
            _ => {}
        }
        modifiers
    }
}

/// The modifiers held together with a key. The left and the right one are the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Modifiers {
    /// Either Shift.
    pub shift: bool,
    /// Either Ctrl.
    pub ctrl: bool,
    /// Either Alt.
    pub alt: bool,
}

impl Modifiers {
    /// No modifier.
    pub const NONE: Self = Self {
        shift: false,
        ctrl: false,
        alt: false,
    };

    pub(crate) fn union(self, other: Self) -> Self {
        Self {
            shift: self.shift || other.shift,
            ctrl: self.ctrl || other.ctrl,
            alt: self.alt || other.alt,
        }
    }
}

/// A key with the modifiers held before it, such as Ctrl+Shift+F.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Chord {
    /// The key pressed last.
    pub key: Key,
    /// What is held with it.
    pub modifiers: Modifiers,
}

impl Chord {
    /// A combination of a key with modifiers. A modifier which is itself the key stands alone: the C++ doesn't join them
    /// either.
    pub const fn new(key: Key, modifiers: Modifiers) -> Self {
        let modifiers = match key {
            Key::LeftShift
            | Key::RightShift
            | Key::LeftCtrl
            | Key::RightCtrl
            | Key::LeftAlt
            | Key::RightAlt => Modifiers::NONE,
            _ => modifiers,
        };
        Self { key, modifiers }
    }

    /// The key alone.
    pub const fn plain(key: Key) -> Self {
        Self::new(key, Modifiers::NONE)
    }

    /// The key with Shift.
    pub const fn shift(key: Key) -> Self {
        let modifiers = Modifiers {
            shift: true,
            ..Modifiers::NONE
        };
        Self::new(key, modifiers)
    }

    /// The key with Ctrl.
    pub const fn ctrl(key: Key) -> Self {
        let modifiers = Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        };
        Self::new(key, modifiers)
    }

    /// The key with Ctrl and Shift.
    pub const fn ctrl_shift(key: Key) -> Self {
        let modifiers = Modifiers {
            shift: true,
            ctrl: true,
            alt: false,
        };
        Self::new(key, modifiers)
    }

    /// What is shown to the player.
    pub fn label(self, language: Language) -> String {
        let mut label = String::new();
        for (held, name) in [
            (self.modifiers.ctrl, "Ctrl + "),
            (self.modifiers.shift, "Shift + "),
            (self.modifiers.alt, "Alt + "),
        ] {
            if held {
                label.push_str(name);
            }
        }
        label + self.key.label(language)
    }
}

/// As binding files write it: `ctrl+shift+f`.
impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (held, name) in [
            (self.modifiers.ctrl, "ctrl+"),
            (self.modifiers.shift, "shift+"),
            (self.modifiers.alt, "alt+"),
        ] {
            if held {
                f.write_str(name)?;
            }
        }
        f.write_str(self.key.name())
    }
}

/// Why a text is no combination of keys.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("unknown key \"{0}\", expected something like \"a\", \"num_+\" or \"ctrl+shift+f\"")]
pub struct UnknownKey(pub String);

impl FromStr for Chord {
    type Err = UnknownKey;

    fn from_str(text: &str) -> Result<Self, UnknownKey> {
        let lower = text.trim().to_ascii_lowercase();
        let mut rest = lower.as_str();
        let mut modifiers = Modifiers::NONE;
        // the modifiers are taken off the front one by one, so that the + of "num_+" is left alone
        loop {
            if let Some(after) = rest.strip_prefix("shift+") {
                (rest, modifiers.shift) = (after, true);
            } else if let Some(after) = rest.strip_prefix("ctrl+") {
                (rest, modifiers.ctrl) = (after, true);
            } else if let Some(after) = rest.strip_prefix("alt+") {
                (rest, modifiers.alt) = (after, true);
            } else {
                break;
            }
            rest = rest.trim_start();
        }
        match Key::from_name(rest) {
            Some(key) => Ok(Self::new(key, modifiers)),
            None => Err(UnknownKey(text.to_owned())),
        }
    }
}

impl Serialize for Key {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::from_name(&name).ok_or_else(|| D::Error::custom(UnknownKey(name)))
    }
}

impl Serialize for Chord {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Chord {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(D::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_and_codes_are_unique_and_lead_back() {
        let names: HashSet<_> = Key::ALL.iter().map(|k| k.name()).collect();
        let codes: HashSet<_> = Key::ALL.iter().map(|k| k.code()).collect();
        assert_eq!((names.len(), codes.len()), (Key::ALL.len(), Key::ALL.len()));
        for key in Key::ALL {
            assert_eq!(Key::from_name(key.name()), Some(*key));
            assert_eq!(Key::from_code(key.code()), Some(*key));
        }
        assert_eq!(Key::from_code("MetaLeft"), Some(Key::LeftSuper));
    }

    #[test]
    fn every_combination_is_read_back_as_written() {
        for key in Key::ALL {
            for bits in 0..8 {
                let modifiers = Modifiers {
                    shift: bits & 1 != 0,
                    ctrl: bits & 2 != 0,
                    alt: bits & 4 != 0,
                };
                let chord = Chord::new(*key, modifiers);
                assert_eq!(chord.to_string().parse(), Ok(chord));
            }
        }
    }

    #[test]
    fn combinations_are_read_leniently_but_not_blindly() {
        assert_eq!("Shift+Ctrl+Num_+".parse(), Ok(Chord::ctrl_shift(Key::NumAdd)));
        assert_eq!(" ctrl+ = ".parse(), Ok(Chord::ctrl(Key::Equal)));
        // a modifier as the key itself is held alone
        assert_eq!("shift+lalt".parse(), Ok(Chord::plain(Key::LeftAlt)));
        for wrong in ["", "ctrl+", "ctrl", "x+y", "num_", "żółć"] {
            assert_eq!(wrong.parse::<Chord>(), Err(UnknownKey(wrong.to_owned())));
        }
    }

    #[test]
    fn labels() {
        let chord = Chord::ctrl_shift(Key::Space);
        assert_eq!(chord.label(Language::Polish), "Ctrl + Shift + Spacja");
        assert_eq!(chord.label(Language::English), "Ctrl + Shift + Space");
    }
}
