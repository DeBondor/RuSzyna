// SPDX-License-Identifier: MPL-2.0
//! What the readers of all the sections share: single tokens and the words nobody knows.

use rsz_text::{Breaks, Case, Message, Reader, Severity};

/// Tells about the words which mean nothing in a section, once for each run of them.
#[derive(Debug, Default)]
pub(crate) struct Stray {
    running: bool,
}

impl Stray {
    /// The word was known.
    pub fn end(&mut self) {
        self.running = false;
    }

    /// What follows is passed over without a word.
    pub fn quiet(&mut self) {
        self.running = true;
    }

    /// The word means nothing in `place`.
    pub fn pass(&mut self, reader: &Reader, word: &str, place: &str) {
        if !std::mem::replace(&mut self.running, true) {
            let message = Message::new("vehicle.stray", "`{word}` means nothing in {place}; passed over")
                .with("word", word)
                .with("place", place);
            reader.tell(Severity::Warning, message);
        }
    }
}

/// The text ended inside of a section.
pub(crate) fn ends_before(reader: &Reader, mark: &str) {
    let message =
        Message::new("vehicle.ends-before", "expected `{mark}`, but the text ends here").with("mark", mark);
    reader.tell(Severity::Warning, message);
}

/// The next token in lower case.
pub(crate) fn word(reader: &mut Reader) -> Option<String> {
    reader.token().map(|token| token.text.to_owned())
}

/// The next token in lower case as the value of a key, or an empty one with a fault.
pub(crate) fn value(reader: &mut Reader, what: &str) -> String {
    let value = word(reader);
    value.unwrap_or_else(|| {
        let message = Message::new(
            "vehicle.ends-for-value",
            "expected {what}, but the text ends here",
        )
        .with("what", what);
        reader.tell(Severity::Error, message);
        String::new()
    })
}

/// The same with its case kept.
pub(crate) fn value_cased(reader: &mut Reader, what: &str) -> String {
    reader.text(what).unwrap_or_default()
}

/// The name of a file in the folder of the vehicle: in lower case, with `/` between the folders and none before them.
pub(crate) fn file(reader: &mut Reader, what: &str) -> String {
    value(reader, what)
        .replace('\\', "/")
        .trim_start_matches('/')
        .to_owned()
}

/// The next number, 0 with a fault if it is something else.
pub(crate) fn number<T: rsz_text::FromToken + Default>(reader: &mut Reader, what: &str) -> T {
    reader.read(what).unwrap_or_default()
}

/// A key of a block in braces, whose values may be lists in brackets.
pub(crate) fn key(reader: &mut Reader) -> Option<String> {
    reader
        .token_with(&Breaks::VECTORS, Case::Lower)
        .map(|token| token.text.to_owned())
}
