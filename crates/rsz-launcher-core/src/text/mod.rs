// SPDX-License-Identifier: MPL-2.0
//! The texts for the player, by keys, in Polish and English.
//!
//! A [`Message`] carries its key, for a program, and its text in both languages, for a person: whoever shows it takes the
//! language of the player and needs no table. The messages of the other crates come through the same type.

mod addons;
mod devices;
mod diagnosis;
mod find;
mod library;
mod play;
mod portraits;
mod profile;
mod program;
mod sessions;
mod settings;
mod show;
mod train;

use std::fmt;

use serde::{Deserialize, Serialize};

/// A language the texts are in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Language {
    /// Polish.
    #[default]
    #[serde(rename = "pl")]
    Polish,
    /// English.
    #[serde(rename = "en")]
    English,
}

impl Language {
    /// The language of a code as `pl` or `en_US`, and of the names MaSzyna uses. `None` for others.
    pub fn from_code(code: &str) -> Option<Self> {
        let code = code.trim().to_lowercase();
        match code.split(['-', '_', '.']).next().unwrap_or_default() {
            "pl" | "polski" | "polish" => Some(Self::Polish),
            "en" | "english" => Some(Self::English),
            _ => None,
        }
    }

    /// Its two letters.
    pub fn code(self) -> &'static str {
        match self {
            Self::Polish => "pl",
            Self::English => "en",
        }
    }
}

/// A text for the player.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// Which text it is. Doesn't change between versions, so that a program may go by it.
    pub key: String,
    /// The text in Polish.
    pub pl: String,
    /// The text in English.
    pub en: String,
}

impl Message {
    /// The text of a key with the values put into its places, as `{file}`. The macro `say!` is the shorter way.
    pub(crate) fn new(key: &str, values: &[(&str, Value)]) -> Self {
        let texts = find(key);
        debug_assert!(texts.is_some(), "no text for the key {key}");
        let (en, pl) = texts.unwrap_or(("", ""));
        let (en, pl) = if en.is_empty() { (key, key) } else { (en, pl) };
        Self {
            key: key.to_owned(),
            pl: fill(pl, values, Language::Polish),
            en: fill(en, values, Language::English),
        }
    }

    /// A text which is the same in every language: a name, or what the system said.
    pub fn plain(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            key: "plain".to_owned(),
            pl: text.clone(),
            en: text,
        }
    }

    /// The text in this language.
    pub fn text(&self, language: Language) -> &str {
        match language {
            Language::Polish => &self.pl,
            Language::English => &self.en,
        }
    }
}

/// In English, for logs.
impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.en)
    }
}

/// How much something matters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Good to know.
    #[default]
    Note,
    /// Something will be missing or go other than expected.
    Warning,
    /// It doesn't work.
    Fault,
}

/// Something the player should know.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    /// How much it matters.
    pub level: Level,
    /// What it is.
    pub message: Message,
}

/// What is put into a text.
#[derive(Clone, Debug)]
pub(crate) enum Value {
    /// As it is.
    Text(String),
    /// A number with so many digits after the point, which is a comma in Polish.
    Decimal(f64, usize),
    /// Another message, in the language of the outer one.
    Message(Message),
}

impl Value {
    fn text(&self, language: Language) -> String {
        match (self, language) {
            (Value::Text(text), _) => text.clone(),
            (Value::Decimal(number, digits), Language::English) => format!("{number:.digits$}"),
            (Value::Decimal(number, digits), Language::Polish) => {
                format!("{number:.digits$}").replace('.', ",")
            }
            (Value::Message(message), language) => message.text(language).to_owned(),
        }
    }
}

impl From<Message> for Value {
    fn from(message: Message) -> Self {
        Value::Message(message)
    }
}

macro_rules! as_text {
    ($($kind:ty),*) => {$(
        impl From<$kind> for Value {
            fn from(value: $kind) -> Self {
                Value::Text(value.to_string())
            }
        }
    )*};
}

as_text!(
    &str,
    String,
    &String,
    usize,
    u8,
    u16,
    u32,
    u64,
    i32,
    i64,
    std::path::Display<'_>,
    std::io::Error,
    &std::io::Error
);

/// The message of a key: `say!("find.no_folder", path = path.display())`.
macro_rules! say {
    ($key:expr $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::text::Message::new($key, &[$((stringify!($name), $crate::text::Value::from($value))),*])
    };
}
pub(crate) use say;

type Table = &'static [(&'static str, &'static str, &'static str)];

/// Key, English, Polish.
const TABLES: [Table; 13] = [
    addons::TEXTS,
    devices::TEXTS,
    diagnosis::TEXTS,
    find::TEXTS,
    library::TEXTS,
    play::TEXTS,
    portraits::TEXTS,
    profile::TEXTS,
    program::TEXTS,
    sessions::TEXTS,
    settings::TEXTS,
    show::TEXTS,
    train::TEXTS,
];

/// The English and the Polish text of a key.
fn find(key: &str) -> Option<(&'static str, &'static str)> {
    let mut texts = TABLES.iter().flat_map(|table| table.iter());
    texts
        .find(|(known, _, _)| *known == key)
        .map(|(_, en, pl)| (*en, *pl))
}

/// A text to search in or for: in lower case, and with the plain letters in the place of those with marks.
pub fn plain(text: &str) -> String {
    let simple = |letter| match letter {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ą' => 'a',
        'ć' | 'č' | 'ç' => 'c',
        'ď' => 'd',
        'é' | 'è' | 'ê' | 'ë' | 'ę' | 'ě' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ł' | 'ĺ' | 'ľ' => 'l',
        'ń' | 'ň' | 'ñ' => 'n',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ő' | 'ø' => 'o',
        'ŕ' | 'ř' => 'r',
        'ś' | 'š' => 's',
        'ť' => 't',
        'ú' | 'ù' | 'û' | 'ü' | 'ů' | 'ű' => 'u',
        'ý' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        letter => letter,
    };
    text.to_lowercase().chars().map(simple).collect()
}

/// Every text of this crate with its places unfilled, for a window which wants to name things itself.
pub fn all() -> impl Iterator<Item = Message> {
    TABLES
        .iter()
        .flat_map(|table| table.iter())
        .map(|(key, en, pl)| Message {
            key: (*key).to_owned(),
            pl: (*pl).to_owned(),
            en: (*en).to_owned(),
        })
}

/// Piece by piece, so that braces in a value aren't taken for places of others.
fn fill(template: &str, values: &[(&str, Value)], language: Language) -> String {
    let mut text = String::with_capacity(template.len() + 32);
    let mut rest = template;
    while let Some((before, after)) = rest.split_once('{') {
        text.push_str(before);
        let Some((name, after)) = after.split_once('}') else {
            return text;
        };
        if let Some((_, value)) = values.iter().find(|(known, _)| *known == name) {
            text.push_str(&value.text(language));
        }
        rest = after;
    }
    text.push_str(rest);
    text
}

impl From<rsz_addon::Message> for Message {
    fn from(message: rsz_addon::Message) -> Self {
        Self {
            key: message.key.to_owned(),
            pl: message.text(rsz_addon::Language::Polish),
            en: message.text(rsz_addon::Language::English),
        }
    }
}

impl From<rsz_net::Sentence> for Message {
    fn from(sentence: rsz_net::Sentence) -> Self {
        Self {
            key: sentence.key.to_string(),
            pl: sentence.render(rsz_net::Language::Polish),
            en: sentence.render(rsz_net::Language::English),
        }
    }
}

/// Why something couldn't be done, for the player.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    /// What went wrong, and what can be done about it if anything.
    pub message: Message,
}

/// A result whose error can be shown to the player.
pub type Result<T, E = Failure> = std::result::Result<T, E>;

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.message.fmt(f)
    }
}

impl std::error::Error for Failure {}

impl From<Message> for Failure {
    fn from(message: Message) -> Self {
        Self { message }
    }
}

impl From<rsz_addon::Error> for Failure {
    fn from(error: rsz_addon::Error) -> Self {
        Self {
            message: error.message().into(),
        }
    }
}

impl From<rsz_vfs::Error> for Failure {
    fn from(error: rsz_vfs::Error) -> Self {
        Self {
            message: say!("error.files", reason = error.to_string()),
        }
    }
}

/// The failure of something the system refused at a path.
pub(crate) fn io_failure(path: &std::path::Path) -> impl FnOnce(std::io::Error) -> Failure {
    move |error| say!("error.io", path = path.display(), reason = error).into()
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap};
    use std::path::Path;

    use super::*;

    fn places(text: &str) -> BTreeSet<&str> {
        text.split('{')
            .skip(1)
            .filter_map(|rest| rest.split_once('}'))
            .map(|(name, _)| name)
            .collect()
    }

    #[test]
    fn every_key_has_both_languages() {
        let mut seen = HashMap::new();
        for (key, en, pl) in TABLES.iter().flat_map(|table| table.iter()) {
            assert!(!en.trim().is_empty(), "{key} has no English text");
            assert!(!pl.trim().is_empty(), "{key} has no Polish text");
            assert_eq!(places(en), places(pl), "{key} has other places in the languages");
            assert!(seen.insert(key, ()).is_none(), "{key} is there twice");
            for text in [en, pl] {
                assert!(
                    !text.trim().contains("  ") && text.trim_end() == *text,
                    "spaces in {key}: {text:?}"
                );
            }
        }
        assert!(seen.len() > 100);
    }

    /// Reads the sources: every key which is written there has a text, and every text is used somewhere.
    #[test]
    fn keys_in_the_code_and_in_the_tables_agree() {
        let mut code = String::new();
        let mut tables = String::new();
        read_sources(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut code,
            &mut tables,
        );
        let known: BTreeSet<&str> = TABLES
            .iter()
            .flat_map(|table| table.iter())
            .map(|text| text.0)
            .collect();
        let mut used = BTreeSet::new();
        for piece in code.split(concat!("say!", "(")).skip(1) {
            if let Some(key) = piece
                .trim_start()
                .strip_prefix('"')
                .and_then(|rest| rest.split('"').next())
            {
                assert!(known.contains(key), "the key {key} has no text");
                used.insert(key);
            }
        }
        for key in &known {
            assert!(
                used.contains(key)
                    || code.contains(&format!("\"{key}\""))
                    || MADE.iter().any(|made| key.starts_with(made)),
                "nothing says {key}"
            );
        }
    }

    /// The beginnings of the keys which are put together from pieces. Tests of their own see to it that all are there.
    const MADE: &[&str] = &["setting."];

    fn read_sources(folder: &Path, code: &mut String, tables: &mut String) {
        for entry in std::fs::read_dir(folder).expect("the sources are there") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                read_sources(&path, code, tables);
            } else {
                let text = std::fs::read_to_string(&path).expect("a source is a text");
                let is_table = folder.ends_with("text") && !path.ends_with("mod.rs");
                if is_table { &mut *tables } else { &mut *code }.push_str(&text);
            }
        }
    }

    #[test]
    fn values_are_put_in_as_they_are() {
        let message = say!("error.io", path = "{reason}", reason = "x");
        assert_eq!(message.en, "{reason}: x");
        assert_eq!(
            fill("{a} t", &[("a", Value::Decimal(1.25, 1))], Language::Polish),
            "1,2 t"
        );
        assert_eq!(
            fill("{a} t", &[("a", Value::Decimal(1.25, 1))], Language::English),
            "1.2 t"
        );
        assert_eq!(fill("open {", &[], Language::English), "open ");
    }

    #[test]
    fn codes_of_languages() {
        assert_eq!(Language::from_code("pl_PL.UTF-8"), Some(Language::Polish));
        assert_eq!(Language::from_code("EN"), Some(Language::English));
        assert_eq!(Language::from_code("cz"), None);
        assert_eq!(serde_json::to_string(&Language::English).unwrap(), "\"en\"");
    }
}
