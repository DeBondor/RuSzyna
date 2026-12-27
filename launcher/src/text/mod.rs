// SPDX-License-Identifier: MPL-2.0
//! What the window says, in Polish and in English. What the launcher itself reports comes from `rsz-launcher-core`, which has
//! both languages in each message.

mod addons;
mod devices;
mod drive;
mod help;
mod home;
mod learn;
mod lessons;
mod log;
mod program;
mod saves;
mod settings;
mod shell;
mod together;
mod train;

use std::collections::HashMap;
use std::sync::LazyLock;

use gpui_kit::{App, SharedString};
use rsz_launcher_core::text::Language;

use crate::theme::look;

/// Key, English, Polish.
type Table = &'static [(&'static str, &'static str, &'static str)];

const TABLES: [Table; 14] = [
    program::TEXTS,
    devices::TEXTS,
    saves::TEXTS,
    addons::TEXTS,
    drive::TEXTS,
    help::TEXTS,
    home::TEXTS,
    learn::TEXTS,
    lessons::TEXTS,
    log::TEXTS,
    settings::TEXTS,
    shell::TEXTS,
    together::TEXTS,
    train::TEXTS,
];

/// By the key; there are many texts, and a screen asks for a hundred of them each time it is drawn.
static TEXTS: LazyLock<HashMap<&'static str, (&'static str, &'static str)>> = LazyLock::new(|| {
    let texts = TABLES.iter().flat_map(|table| table.iter());
    texts.map(|(key, en, pl)| (*key, (*en, *pl))).collect()
});

/// The text of a key as it is written, with its places unfilled. A key without a text gives itself, so that it is seen.
pub fn raw(language: Language, key: &'static str) -> &'static str {
    debug_assert!(TEXTS.contains_key(key), "no text for the key {key}");
    match TEXTS.get(key) {
        Some((en, pl)) => match language {
            Language::English => en,
            Language::Polish => pl,
        },
        None => key,
    }
}

/// The text of a key with the values in its places, as `{name}`.
pub fn filled(language: Language, key: &'static str, values: &[(&str, &str)]) -> String {
    let mut text = String::new();
    let mut rest = raw(language, key);
    // piece by piece, so that braces in a value aren't taken for places of others
    while let Some((before, after)) = rest.split_once('{') {
        text.push_str(before);
        let Some((name, after)) = after.split_once('}') else {
            return text;
        };
        if let Some((_, value)) = values.iter().find(|(known, _)| *known == name) {
            text.push_str(value);
        }
        rest = after;
    }
    text.push_str(rest);
    text
}

/// The three forms of a number of things, as Polish has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Forms {
    /// 1 wagon.
    pub one: &'static str,
    /// 2, 3, 4, 22 wagony. In English the same as `many`.
    pub few: &'static str,
    /// 0, 5, 12, 21 wagonów.
    pub many: &'static str,
}

/// A number with the right form of its word. The text of `key` has the three forms between bars: `wagon|wagony|wagonów`.
pub fn counted(language: Language, key: &'static str, number: u64) -> String {
    let forms = forms(raw(language, key));
    let word = match (language, number) {
        (_, 1) => forms.one,
        (Language::Polish, number) if matches!(number % 10, 2..=4) && !matches!(number % 100, 12..=14) => {
            forms.few
        }
        _ => forms.many,
    };
    format!("{} {word}", crate::format::whole(number))
}

fn forms(text: &'static str) -> Forms {
    let mut parts = text.split('|');
    let one = parts.next().unwrap_or(text);
    let few = parts.next().unwrap_or(one);
    Forms {
        one,
        few,
        many: parts.next().unwrap_or(few),
    }
}

/// The text of a key in the language of the window.
pub fn tr(cx: &App, key: &'static str) -> SharedString {
    SharedString::new_static(raw(look(cx).language, key))
}

/// The text of a key in the language of the window, with values in its places.
pub fn trf(cx: &App, key: &'static str, values: &[(&str, &str)]) -> SharedString {
    filled(look(cx).language, key, values).into()
}

/// A number of things in the language of the window.
pub fn trn(cx: &App, key: &'static str, number: usize) -> SharedString {
    counted(look(cx).language, key, number as u64).into()
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashSet};
    use std::path::Path;

    use super::*;

    fn all() -> impl Iterator<Item = &'static (&'static str, &'static str, &'static str)> {
        TABLES.iter().flat_map(|table| table.iter())
    }

    fn places(text: &str) -> BTreeSet<&str> {
        let parts = text.split('{').skip(1);
        parts
            .filter_map(|rest| rest.split_once('}'))
            .map(|(name, _)| name)
            .collect()
    }

    #[test]
    fn every_key_has_both_languages() {
        let mut seen = HashSet::new();
        for (key, en, pl) in all() {
            assert!(seen.insert(key), "{key} is there twice");
            assert_eq!(places(en), places(pl), "{key} has other places in the languages");
            assert_eq!(
                en.contains('|'),
                pl.contains('|'),
                "{key} counts in one language only"
            );
            for (text, forms) in [(en, 2), (pl, 3)] {
                assert!(!text.trim().is_empty(), "{key} is empty in a language");
                assert_eq!(text.trim(), *text, "{key} has spaces around it");
                assert!(!text.contains("  "), "{key} has two spaces");
                assert!(
                    !text.contains("..."),
                    "{key} has three dots in place of an ellipsis"
                );
                assert!(!text.contains(" - "), "{key} has a hyphen in place of a dash");
                if text.contains('|') {
                    assert_eq!(text.split('|').count(), forms, "{key} has other forms: {text}");
                }
            }
        }
        assert!(seen.len() > 300, "only {} texts", seen.len());
    }

    /// The names of a product or a unit are the same in both languages; all other texts differ.
    #[test]
    fn nothing_was_left_untranslated() {
        const SAME: &[&str] = &["app.name", "nav.home", "help.system", "desk.port"];
        let same: Vec<_> = all()
            .filter(|(key, en, pl)| en == pl && !SAME.contains(key))
            .map(|(key, ..)| *key)
            .collect();
        assert!(same.is_empty(), "the same in both languages: {same:?}");
    }

    fn sources(folder: &Path, code: &mut String) {
        for entry in std::fs::read_dir(folder).expect("the sources are there") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                if !path.ends_with("text") {
                    sources(&path, code);
                }
            } else {
                code.push_str(&std::fs::read_to_string(&path).expect("a source is a text"));
            }
        }
    }

    /// Every key somebody asks for is there, and every text is asked for.
    #[test]
    fn keys_in_the_code_and_in_the_tables_agree() {
        let mut code = String::new();
        sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut code);
        let known: HashSet<&str> = all().map(|text| text.0).collect();
        let mut missing = BTreeSet::new();
        for call in [
            "tr(cx, \"",
            "trf(cx, \"",
            "trn(cx, \"",
            "raw(language, \"",
            "filled(language, \"",
        ] {
            for piece in code.split(call).skip(1) {
                let key = piece.split('"').next().unwrap_or_default();
                if !known.contains(key) {
                    missing.insert(key);
                }
            }
        }
        assert!(missing.is_empty(), "these keys have no text: {missing:?}");
        let unused: Vec<_> = known
            .iter()
            .filter(|key| !code.contains(&format!("\"{key}\"")))
            .collect();
        assert!(unused.is_empty(), "nobody says {unused:?}");
    }

    #[test]
    fn numbers_take_the_right_form() {
        let wagons = |number| counted(Language::Polish, "count.cars", number);
        assert_eq!(wagons(1), "1 pojazd");
        assert_eq!(wagons(3), "3 pojazdy");
        assert_eq!(wagons(0), "0 pojazdów");
        assert_eq!(wagons(12), "12 pojazdów");
        assert_eq!(wagons(22), "22 pojazdy");
        assert_eq!(wagons(112), "112 pojazdów");
        assert_eq!(counted(Language::English, "count.cars", 1), "1 vehicle");
        assert_eq!(counted(Language::English, "count.cars", 2), "2 vehicles");
    }

    #[test]
    fn values_are_put_in_as_they_are() {
        let text = filled(Language::English, "app.version", &[("version", "{version}")]);
        assert!(text.contains("{version}"), "{text}");
    }
}
