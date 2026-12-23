// SPDX-License-Identifier: MPL-2.0
//! Settings and keys: which are shown, and what a pressed key is called.

use rsz_input::{Chord, Key, Modifiers};
use rsz_launcher_core::settings::{Setting, SettingKind};
use rsz_launcher_core::text::Language;
use serde_json::Value as Json;

use crate::format::{decimal, percent};

/// The settings of a section which are shown: the rarer ones only when the player wants them.
pub fn shown(settings: &[Setting], advanced: bool) -> impl Iterator<Item = &Setting> {
    settings
        .iter()
        .filter(move |setting| advanced || !setting.advanced)
}

/// Whether a setting is other than usual.
pub fn is_changed(setting: &Setting) -> bool {
    setting.value != setting.usual
}

/// The number of a setting, or its usual one when the quality decides.
pub fn number(setting: &Setting) -> f64 {
    let of = |value: &Json| value.as_f64();
    of(&setting.value)
        .or_else(|| of(&setting.usual))
        .unwrap_or_default()
}

/// A number of a setting as the player reads it: a part of a whole in per cent.
pub fn shown_number(setting: &Setting, value: f64, language: Language) -> String {
    match &setting.kind {
        SettingKind::Number { whole: true, .. } => crate::format::whole(value.max(0.0).round() as u64),
        SettingKind::Number { least, most, .. } if *least >= 0.0 && *most <= 3.0 => percent(value, language),
        SettingKind::Number { step, .. } => decimal(value, usize::from(*step < 1.0), language),
        _ => String::new(),
    }
}

/// The value next to a number, one step up or down, on the raster of the steps.
pub fn stepped(setting: &Setting, value: f64, up: bool) -> f64 {
    let SettingKind::Number {
        least, most, step, ..
    } = setting.kind
    else {
        return value;
    };
    let steps = (value - least) / step;
    let steps = if up {
        (steps + 1e-6).floor() + 1.0
    } else {
        (steps - 1e-6).ceil() - 1.0
    };
    (least + steps * step).clamp(least, most)
}

/// A number as the settings keep it: whole ones without a point, and without the dust of the arithmetic.
pub fn as_json(setting: &Setting, value: f64) -> Json {
    match setting.kind {
        SettingKind::Number { whole: true, .. } => (value.round() as i64).into(),
        _ => ((value * 1000.0).round() / 1000.0).into(),
    }
}

/// What a key is with Shift on the usual keyboards, as GPUI gives the letter and not the key.
const SHIFTED: &[(&str, &str)] = &[
    ("!", "1"),
    ("@", "2"),
    ("#", "3"),
    ("$", "4"),
    ("%", "5"),
    ("^", "6"),
    ("&", "7"),
    ("*", "8"),
    ("(", "9"),
    (")", "0"),
    ("_", "-"),
    ("+", "="),
    ("{", "["),
    ("}", "]"),
    ("|", "\\"),
    (":", ";"),
    ("\"", "'"),
    ("<", ","),
    (">", "."),
    ("?", "/"),
    ("~", "`"),
];

/// The names GPUI has for keys where the game has others.
const NAMES: &[(&str, &str)] = &[
    ("escape", "esc"),
    ("pageup", "page_up"),
    ("pagedown", "page_down"),
];

/// The combination of keys which was pressed, if the game knows the key.
pub fn chord(key: &str, ctrl: bool, shift: bool, alt: bool) -> Option<Chord> {
    let key = key.to_lowercase();
    let find = |table: &[(&str, &'static str)]| {
        table
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, known)| *known)
    };
    let unshifted = find(SHIFTED);
    let name = unshifted.or_else(|| find(NAMES)).unwrap_or(&key);
    let modifiers = Modifiers {
        shift: shift || unshifted.is_some(),
        ctrl,
        alt,
    };
    Key::from_name(name).map(|key| Chord::new(key, modifiers))
}

/// The same combination on the numeric keypad, which GPUI doesn't tell from the other keys. Nothing for a key which isn't
/// there.
pub fn on_keypad(chord: Chord) -> Option<Chord> {
    let name = match chord.key.name() {
        "enter" => "num_enter".to_owned(),
        // the plus of the main keys is a shifted `=`
        "=" if chord.modifiers.shift => "num_+".to_owned(),
        "8" if chord.modifiers.shift => "num_8".to_owned(),
        name @ ("0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "-" | "/" | "." | "=") => {
            format!("num_{name}")
        }
        // without Num Lock the keypad moves
        "insert" => "num_0".to_owned(),
        "end" => "num_1".to_owned(),
        "down" => "num_2".to_owned(),
        "page_down" => "num_3".to_owned(),
        "left" => "num_4".to_owned(),
        "right" => "num_6".to_owned(),
        "home" => "num_7".to_owned(),
        "up" => "num_8".to_owned(),
        "page_up" => "num_9".to_owned(),
        "delete" => "num_.".to_owned(),
        _ => return None,
    };
    let mut modifiers = chord.modifiers;
    if chord.key.name() == "=" {
        modifiers.shift = false;
    }
    Key::from_name(&name).map(|key| Chord::new(key, modifiers))
}

#[cfg(test)]
mod tests {
    use rsz_launcher_core::text::Message;

    use super::*;

    fn number_setting(least: f64, most: f64, step: f64, whole: bool, value: Json) -> Setting {
        Setting {
            id: "x".to_owned(),
            name: Message::plain("x"),
            help: Message::plain("x"),
            kind: SettingKind::Number {
                least,
                most,
                step,
                whole,
            },
            by_quality: true,
            advanced: false,
            value,
            usual: 0.5.into(),
        }
    }

    #[test]
    fn numbers_step_on_their_raster() {
        let volume = number_setting(0.0, 1.0, 0.05, false, 0.5.into());
        assert!((stepped(&volume, 0.5, true) - 0.55).abs() < 1e-9);
        assert!((stepped(&volume, 0.52, true) - 0.55).abs() < 1e-9);
        assert!((stepped(&volume, 0.52, false) - 0.5).abs() < 1e-9);
        assert_eq!(stepped(&volume, 1.0, true), 1.0);
        assert_eq!(stepped(&volume, 0.0, false), 0.0);
        assert_eq!(as_json(&volume, 0.1 + 0.2), Json::from(0.3));
        assert_eq!(shown_number(&volume, 0.55, Language::English), "55%");
        let mut step = 0.0;
        for _ in 0..20 {
            step = stepped(&volume, step, true);
        }
        assert_eq!(step, 1.0);
    }

    #[test]
    fn whole_numbers_and_those_of_the_quality() {
        let distance = number_setting(0.0, 2000.0, 50.0, true, Json::Null);
        assert_eq!(number(&distance), 0.5);
        assert_eq!(as_json(&distance, 149.6), Json::from(150));
        assert_eq!(shown_number(&distance, 1500.0, Language::Polish), "1500");
        let view = number_setting(10.0, 75.0, 1.0, false, 45.into());
        assert_eq!(shown_number(&view, 45.0, Language::Polish), "45");
        assert!(is_changed(&view));
    }

    #[test]
    fn rare_settings_are_hidden() {
        let mut rare = number_setting(0.0, 1.0, 0.1, false, 0.5.into());
        rare.advanced = true;
        let all = [number_setting(0.0, 1.0, 0.1, false, 0.5.into()), rare];
        assert_eq!(shown(&all, false).count(), 1);
        assert_eq!(shown(&all, true).count(), 2);
    }

    #[test]
    fn pressed_keys_have_the_names_of_the_game() {
        let name = |key, ctrl, shift, alt| chord(key, ctrl, shift, alt).map(|chord| chord.to_string());
        assert_eq!(name("a", false, false, false).as_deref(), Some("a"));
        assert_eq!(name("A", true, true, false).as_deref(), Some("ctrl+shift+a"));
        assert_eq!(name("escape", false, false, false).as_deref(), Some("esc"));
        assert_eq!(
            name("pagedown", false, false, true).as_deref(),
            Some("alt+page_down")
        );
        assert_eq!(name("!", false, false, false).as_deref(), Some("shift+1"));
        assert_eq!(name("f5", false, false, false).as_deref(), Some("f5"));
        assert_eq!(name("ą", false, false, false), None);
        assert_eq!(name("", false, false, false), None);
        for (_, plain) in SHIFTED.iter().chain(NAMES) {
            assert!(Key::from_name(plain).is_some(), "{plain}");
        }
    }

    #[test]
    fn keys_of_the_keypad() {
        let keypad = |key, shift| on_keypad(chord(key, false, shift, false)?).map(|chord| chord.to_string());
        assert_eq!(keypad("5", false).as_deref(), Some("num_5"));
        assert_eq!(keypad("+", false).as_deref(), Some("num_+"));
        assert_eq!(keypad("-", false).as_deref(), Some("num_-"));
        assert_eq!(keypad("enter", false).as_deref(), Some("num_enter"));
        assert_eq!(keypad("pageup", false).as_deref(), Some("num_9"));
        assert_eq!(keypad("a", false), None);
    }
}
