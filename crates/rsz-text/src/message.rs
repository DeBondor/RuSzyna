// SPDX-License-Identifier: MPL-2.0
//! Messages which can be shown in another language, for they remember what they were made of.

use std::fmt::{self, Display, Write};

/// How long an argument may get. It is shown to a person, and the content may have anything there.
const MAX_ARGUMENT: usize = 200;

/// What a message says, without the words: a key by which the words of another language are found, and what is put into them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Phrase {
    /// Which message it is, `text.include-open` for instance: the crate it comes from and the fault. It never changes, though the
    /// English text may.
    pub key: &'static str,
    /// The names of the places in the text, and what stands there.
    pub args: Vec<(&'static str, String)>,
}

impl Phrase {
    /// What stands in the place of the name.
    pub fn arg(&self, name: &str) -> Option<&str> {
        let found = self.args.iter().find(|(known, _)| *known == name);
        found.map(|(_, value)| value.as_str())
    }
}

/// A message with its [`Phrase`]. Its English text has places in braces, which [`Message::with`] fills:
///
/// ```
/// let message = rsz_text::Message::new("vehicle.unknown-key", "{section} {key} is unknown here")
///     .with("section", "Brake:")
///     .with("key", "BrakeType");
/// assert_eq!(message.to_string(), "Brake: BrakeType is unknown here");
/// assert_eq!(message.phrase().arg("key"), Some("BrakeType"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    english: &'static str,
    phrase: Phrase,
}

impl Message {
    /// A message by its key and its English text.
    pub fn new(key: &'static str, english: &'static str) -> Self {
        Self {
            english,
            phrase: Phrase {
                key,
                args: Vec::new(),
            },
        }
    }

    /// Puts the value into the place `{name}` of the text.
    pub fn with(mut self, name: &'static str, value: impl Display) -> Self {
        let mut value = value.to_string();
        if value.len() > MAX_ARGUMENT {
            let end = (0..=MAX_ARGUMENT)
                .rev()
                .find(|end| value.is_char_boundary(*end));
            value.truncate(end.unwrap_or_default());
            value.push_str("...");
        }
        self.phrase.args.push((name, value));
        self
    }

    /// The key and the arguments.
    pub fn phrase(&self) -> &Phrase {
        &self.phrase
    }

    /// The same, when the English text isn't needed any more.
    pub fn into_phrase(self) -> Phrase {
        self.phrase
    }
}

impl Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut rest = self.english;
        while let Some((before, after)) = rest.split_once('{') {
            f.write_str(before)?;
            match after.split_once('}') {
                Some((name, after)) if self.phrase.arg(name).is_some() => {
                    f.write_str(self.phrase.arg(name).unwrap_or_default())?;
                    rest = after;
                }
                // a brace of the text itself
                _ => {
                    f.write_char('{')?;
                    rest = after;
                }
            }
        }
        f.write_str(rest)
    }
}

impl From<Message> for String {
    fn from(message: Message) -> Self {
        message.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_go_to_their_places_and_nowhere_else() {
        let message = Message::new("t.a", "expected `{` or {what}, found \"{found}\" {odd}")
            .with("found", "{what}")
            .with("what", "a number");
        assert_eq!(
            message.to_string(),
            "expected `{` or a number, found \"{what}\" {odd}"
        );
        assert_eq!(message.phrase().key, "t.a");
        assert_eq!(message.phrase().arg("odd"), None);
        assert_eq!(Message::new("t.b", "ends with {").to_string(), "ends with {");
    }

    #[test]
    fn an_argument_is_cut_between_letters() {
        let message = Message::new("t.a", "{x}").with("x", "ł".repeat(300));
        assert_eq!(message.to_string(), format!("{}...", "ł".repeat(100)));
    }
}
