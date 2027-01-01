// SPDX-License-Identifier: MPL-2.0
//! The reader of tokens with what every entry of a scenery needs on top of it.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_text::{Breaks, Case, FromToken, Location, Message, Parsed, Reader, Severity};

use crate::Name;

/// What a parameter reads as which an include doesn't give.
const ABSENT: &str = "none";
/// How many different names are kept to be shared. Beyond that each use of a name has its own copy.
const SHARED_NAMES: usize = 1 << 20;

/// Reads the values of an entry. A value which is missing or isn't what it should be is reported and becomes its default,
/// so an entry always reads to its end, as in the original.
pub(crate) struct Input<'a> {
    pub reader: Reader<'a>,
    /// The word read last, empty at the end of the text.
    pub word: String,
    /// The end of the text was reported: there is no use in saying so for each value which isn't there.
    ended: bool,
    names: HashSet<Name>,
    /// The files which give the place of their events once more within their origin: the first such event, and how many there are.
    origins_again: BTreeMap<Arc<str>, (Location, u32)>,
}

impl<'a> Input<'a> {
    pub fn new(reader: Reader<'a>) -> Self {
        Self {
            reader,
            word: String::new(),
            ended: false,
            names: HashSet::new(),
            origins_again: BTreeMap::new(),
        }
    }

    /// Reads the next word in lower case; false at the end of the text.
    pub fn next(&mut self) -> bool {
        self.next_with(&Breaks::WORDS, Case::Lower)
    }

    /// Reads the next word as it is written.
    pub fn next_cased(&mut self) -> bool {
        self.next_with(&Breaks::WORDS, Case::Kept)
    }

    pub fn next_with(&mut self, breaks: &Breaks, case: Case) -> bool {
        self.word.clear();
        match self.reader.token_with(breaks, case) {
            Some(token) => {
                self.word.push_str(token.text);
                true
            }
            None => false,
        }
    }

    /// The word read last is left for the next reading.
    pub fn put_back(&mut self) {
        self.reader.put_back();
    }

    /// Whether the word read last is this one.
    pub fn is(&self, word: &str) -> bool {
        self.word == word
    }

    pub fn error(&self, message: impl Into<String>) {
        self.reader.report(Severity::Error, message);
    }

    pub fn warning(&self, message: impl Into<String>) {
        self.reader.report(Severity::Warning, message);
    }

    pub fn info(&self, message: impl Into<String>) {
        self.reader.report(Severity::Info, message);
    }

    pub fn location(&self) -> Location {
        self.reader.location()
    }

    /// Counts an event which gives the place of its include once more.
    pub fn note_origin_again(&mut self) {
        let at = self.location();
        let (_, count) = self.origins_again.entry(Arc::clone(&at.file)).or_insert((at, 0));
        *count = count.saturating_add(1);
    }

    /// Tells of the files with such events, each once.
    pub fn report_origins_again(&mut self) {
        for (at, count) in std::mem::take(&mut self.origins_again).into_values() {
            self.reader.diagnostics().report(
                Severity::Warning,
                at,
                format!(
                    "the file gives the place of its include once more within its origin, instead of 0 0 0: {count} \"putvalues\" \
                     events are far from where they belong"
                ),
            );
        }
    }

    /// Says once that the text ended where something was expected.
    pub fn report_end(&mut self, expected: &str) {
        if !std::mem::replace(&mut self.ended, true) {
            self.error(format!("expected {expected}, but the text ends here"));
        }
    }

    /// One number, or another value of one word.
    #[inline]
    pub fn value<T: FromToken + Default>(&mut self, what: &str) -> T {
        self.value_or(what, T::default())
    }

    #[inline]
    pub fn value_or<T: FromToken>(&mut self, what: &str, default: T) -> T {
        if self.ended {
            return default;
        }
        let (loose, found) = match self.reader.token() {
            Some(token) => match T::from_token(token.text) {
                Parsed::Exact(value) => return value,
                Parsed::Loose(value) => (Some(value), shown(token.text)),
                Parsed::Bad => (None, shown(token.text)),
            },
            None => {
                self.report_end(&format!("{} for {what}", T::EXPECTED));
                return default;
            }
        };
        self.tell_doubtful(loose.is_some(), T::EXPECTED, what, &found);
        loose.unwrap_or(default)
    }

    /// Tells of a word in the place of a value: a part of it is one, or nothing.
    #[cold]
    fn tell_doubtful(&self, partly: bool, expected: &str, what: &str, found: &str) {
        let (key, english) = if partly {
            (
                "text.partly",
                "expected {expected} for {what}, only a part of \"{found}\" is one",
            )
        } else {
            (
                "text.not-a-value",
                "expected {expected} for {what}, found \"{found}\"",
            )
        };
        // a parameter which wasn't given reads as "none", and what is meant by it is 0
        let severity = if found.eq_ignore_ascii_case(ABSENT) {
            Severity::Info
        } else {
            Severity::Warning
        };
        let message = Message::new(key, english)
            .with("expected", expected)
            .with("what", what)
            .with("found", found);
        self.reader.tell(severity, message);
    }

    /// A number of a memory cell. A `*` stands for 0 there, as sceneries write where any number will do.
    pub fn number_or_star(&mut self, what: &str) -> f64 {
        if self.reader.peek().is_some_and(|token| token.text == "*") {
            self.next();
            let message = Message::new("scenery.star", "\"*\" stands for 0 as {what}").with("what", what);
            self.reader.tell(Severity::Info, message);
            return 0.0;
        }
        self.value(what)
    }

    /// The value of the word read last.
    pub fn value_of_word<T: FromToken + Default>(&mut self, what: &str) -> T {
        if self.word.is_empty() {
            self.report_end(&format!("{} for {what}", T::EXPECTED));
            return T::default();
        }
        let lower = self.word.to_ascii_lowercase();
        let loose = match T::from_token(&lower) {
            Parsed::Exact(value) => return value,
            Parsed::Loose(value) => Some(value),
            Parsed::Bad => None,
        };
        self.tell_doubtful(loose.is_some(), T::EXPECTED, what, &shown(&self.word));
        loose.unwrap_or_default()
    }

    pub fn point(&mut self, what: &str) -> DVec3 {
        let [x, y, z] = [(); 3].map(|()| self.value::<f64>(what));
        DVec3::new(x, y, z)
    }

    pub fn floats(&mut self, what: &str) -> [f32; 3] {
        [(); 3].map(|()| self.value::<f32>(what))
    }

    /// A name in lower case, as names are compared.
    pub fn name(&mut self, what: &str) -> Name {
        self.name_in(what, Case::Lower)
    }

    /// A name as it is written.
    pub fn cased_name(&mut self, what: &str) -> Name {
        self.name_in(what, Case::Kept)
    }

    pub fn name_in(&mut self, what: &str, case: Case) -> Name {
        self.next_with(&Breaks::WORDS, case);
        self.name_of_word(what)
    }

    /// The end of the text was reached and reported.
    pub fn at_end(&self) -> bool {
        self.ended
    }

    /// A name of a file, with `/` between the folders.
    pub fn file_name(&mut self, what: &str, case: Case) -> Name {
        self.next_with(&Breaks::WORDS, case);
        if self.word.contains('\\') {
            self.word = self.word.replace('\\', "/");
        }
        self.name_of_word(what)
    }

    /// The word read last as a name.
    pub fn name_of_word(&mut self, what: &str) -> Name {
        if self.word.is_empty() {
            self.report_end(what);
        }
        if let Some(known) = self.names.get(self.word.as_str()) {
            return Arc::clone(known);
        }
        let name: Name = self.word.as_str().into();
        if self.names.len() < SHARED_NAMES {
            self.names.insert(Arc::clone(&name));
        }
        name
    }

    /// Everything up to the closing word, which is taken as well. Its absence is an error.
    pub fn words_until(&mut self, end: &str, case: Case) -> Vec<String> {
        let start = self.location();
        let mut words = Vec::new();
        while self.next_with(&Breaks::WORDS, case) {
            if self.word.eq_ignore_ascii_case(end) {
                return words;
            }
            words.push(self.word.clone());
        }
        self.missing_end(start, end);
        words
    }

    /// Passes over everything up to the closing word and over it.
    pub fn skip_past(&mut self, end: &str) {
        if !self.reader.skip_until(end) {
            self.ended = true;
        }
    }

    /// Reports that an entry which begins at the place isn't closed.
    pub fn missing_end(&mut self, start: Location, end: &str) {
        if !std::mem::replace(&mut self.ended, true) {
            self.reader.diagnostics().report(
                Severity::Error,
                start,
                format!("the text ends before the \"{end}\" which belongs here"),
            );
        }
    }
}

/// A word as a message shows it: a broken file can have words of any length.
pub(crate) fn shown(word: &str) -> String {
    const LONGEST: usize = 60;
    match word.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}...", word.get(..end).unwrap_or_default()),
        None => word.to_owned(),
    }
}

/// `none` stands for no name.
pub(crate) fn some_name(name: Name) -> Option<Name> {
    (!name.eq_ignore_ascii_case("none") && !name.is_empty()).then_some(name)
}
