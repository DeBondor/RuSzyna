// SPDX-License-Identifier: MPL-2.0
//! Texts of the content, which may be there in several languages.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::text::Language;

/// A text of a scenery. Under the key `""` it is as the file has it, in Polish as a rule, and under `en`, `cz` and so on as
/// its translations have it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LocalText(pub BTreeMap<String, String>);

impl LocalText {
    /// A text in no language in particular.
    pub fn plain(text: impl Into<String>) -> Self {
        Self(BTreeMap::from([(String::new(), text.into())]))
    }

    /// Whether there is nothing to read in any language.
    pub fn is_empty(&self) -> bool {
        self.0.values().all(|text| text.trim().is_empty())
    }

    /// The text for a player of this language: the translation, else the text of the file, else the one in English, else any.
    pub fn text(&self, language: Language) -> &str {
        let own = self.0.get(language.code()).or_else(|| self.0.get(""));
        own.or_else(|| self.0.get("en"))
            .or_else(|| self.0.values().next())
            .map_or("", String::as_str)
    }

    /// The same text with its keys translated: a text of `@key` stands in the files of translations of the scenery.
    pub(super) fn translated(text: &str, translations: &Translations) -> Self {
        let mut all = Self::plain(text);
        if let Some(key) = text.trim_start().strip_prefix('@') {
            let key = key.trim().to_lowercase();
            for (language, texts) in &translations.0 {
                if let Some(text) = texts.get(&key) {
                    all.0.insert(language.clone(), text.clone());
                }
            }
            // the key itself is of no use to anybody who has a translation
            if all.0.len() > 1 {
                all.0.remove("");
            }
        }
        all
    }
}

/// The files `scenery/i18n/<scenery>_<language>.json`: by the language, texts by keys in lower case.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Translations(pub BTreeMap<String, BTreeMap<String, String>>);

/// Reads one of them. Texts in objects have the names of these before their own, parted by dots.
pub(super) fn read_translation(bytes: &[u8]) -> BTreeMap<String, String> {
    fn flatten(prefix: &str, value: Value, texts: &mut BTreeMap<String, String>) {
        match value {
            Value::Object(entries) => {
                for (name, value) in entries {
                    let name = name.to_lowercase();
                    let key = if prefix.is_empty() {
                        name
                    } else {
                        format!("{prefix}.{name}")
                    };
                    flatten(&key, value, texts);
                }
            }
            Value::String(text) => {
                texts.insert(prefix.to_owned(), text);
            }
            Value::Number(number) => {
                texts.insert(prefix.to_owned(), number.to_string());
            }
            _ => {}
        }
    }
    let mut texts = BTreeMap::new();
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    // its own limit of nesting keeps this from going too deep
    if let Ok(value) = serde_json::from_slice(bytes) {
        flatten("", value, &mut texts);
    }
    texts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_looked_up_and_other_texts_left() {
        let mut translations = Translations::default();
        let english = br#"{ "Title": "A line", "trains": { "one": "First", "n": 3 }, "bad": [1] }"#;
        translations.0.insert("en".into(), read_translation(english));
        translations.0.insert(
            "pl".into(),
            read_translation(r#"{ "title": "Linia" }"#.as_bytes()),
        );
        let title = LocalText::translated("@title", &translations);
        assert_eq!(
            (title.text(Language::Polish), title.text(Language::English)),
            ("Linia", "A line")
        );
        let train = LocalText::translated("@trains.One", &translations);
        assert_eq!(
            (train.text(Language::Polish), train.text(Language::English)),
            ("First", "First")
        );
        assert_eq!(
            LocalText::translated("@nothing", &translations).text(Language::Polish),
            "@nothing"
        );
        assert_eq!(
            LocalText::translated("Plain", &translations),
            LocalText::plain("Plain")
        );
        assert!(read_translation(b"{ broken").is_empty());
        assert!(read_translation("[".repeat(100_000).as_bytes()).is_empty());
    }
}
