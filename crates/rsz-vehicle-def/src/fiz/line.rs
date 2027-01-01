// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/utilities.h, physics/components/fizvalues.h
//! The `Key=value` pairs of one line of a .fiz.

use std::cell::RefCell;

use rsz_text::{Diagnostics, Location, Message, Severity, leading_f64};

use crate::macros::Words;

/// Where faults go, and the line they are at.
#[derive(Clone)]
pub(crate) struct At<'a> {
    pub place: Location,
    pub diagnostics: &'a Diagnostics,
}

impl At<'_> {
    /// Reports a fault which can be told in other languages too.
    pub fn tell(&self, severity: Severity, message: Message) {
        self.diagnostics.tell(severity, self.place.clone(), message);
    }

    pub fn info(&self, message: impl Into<String>) {
        self.diagnostics
            .report(Severity::Info, self.place.clone(), message);
    }

    pub fn warning(&self, message: impl Into<String>) {
        self.diagnostics
            .report(Severity::Warning, self.place.clone(), message);
    }

    pub fn error(&self, message: impl Into<String>) {
        self.diagnostics
            .report(Severity::Error, self.place.clone(), message);
    }
}

/// A line of a section. Remembers which keys were asked for, so that the others can be told as unknown.
pub(crate) struct Line<'a> {
    /// The line with a blank in front, so that every key has one before it.
    text: String,
    /// The words the section is named by, `Brake:`.
    section: &'static str,
    at: At<'a>,
    asked: RefCell<Vec<String>>,
}

/// A type the value of a key is read as.
pub(crate) trait Value: Sized {
    /// What a fault says was expected.
    const EXPECTED: &'static str;

    /// What the text says, by the rules of the streams of C++: a text with no number at its start is 0, what follows the
    /// number is left out. The flag tells whether all of the text was understood.
    fn read(text: &str) -> (Self, bool);
}

impl Value for f64 {
    const EXPECTED: &'static str = "a number; what stands before the fault is taken, or 0";

    fn read(text: &str) -> (Self, bool) {
        match leading_f64(text) {
            // a stream takes the "e" as the beginning of an exponent, and fails without one
            Some((_, rest)) if rest.starts_with(['e', 'E']) => (0.0, false),
            Some((value, rest)) => (value, rest.is_empty()),
            None => (0.0, false),
        }
    }
}

impl Value for f32 {
    const EXPECTED: &'static str = "a number; what stands before the fault is taken, or 0";

    fn read(text: &str) -> (Self, bool) {
        let (wide, whole) = f64::read(text);
        // straight from the digits where they are all there is: through f64 it could be rounded twice
        let value = text.parse::<f32>().ok().filter(|_| whole).unwrap_or(wide as f32);
        (value.clamp(f32::MIN, f32::MAX), whole)
    }
}

impl Value for i32 {
    const EXPECTED: &'static str = "a whole number; what stands before the fault is taken, or 0";

    fn read(text: &str) -> (Self, bool) {
        let sign = usize::from(text.starts_with(['+', '-']));
        let digits = text.bytes().skip(sign).take_while(u8::is_ascii_digit).count();
        let Some((number, rest)) = text.split_at_checked(sign + digits) else {
            return (0, false);
        };
        if digits == 0 {
            return (0, false);
        }
        match number.parse() {
            Ok(value) => (value, rest.is_empty()),
            Err(_) if number.starts_with('-') => (i32::MIN, false),
            Err(_) => (i32::MAX, false),
        }
    }
}

impl Value for bool {
    const EXPECTED: &'static str = "yes or no; taken as no";

    fn read(text: &str) -> (Self, bool) {
        let yes = text.eq_ignore_ascii_case("yes");
        // the numbers are not what the original takes, but there is no doubt what "0" was meant to be
        (yes, yes || text.eq_ignore_ascii_case("no") || text == "0")
    }
}

impl Value for String {
    const EXPECTED: &'static str = "a word";

    fn read(text: &str) -> (Self, bool) {
        (text.to_owned(), true)
    }
}

impl<'a> Line<'a> {
    pub fn new(section: &'static str, text: &str, at: At<'a>) -> Self {
        Self {
            text: format!(" {text}"),
            section,
            at,
            asked: RefCell::default(),
        }
    }

    pub fn at(&self) -> &At<'a> {
        &self.at
    }

    /// Reports a fault of the key.
    fn tell(&self, severity: Severity, key: &str, message: Message) {
        self.at
            .tell(severity, message.with("section", self.section).with("key", key));
    }

    /// The text after `Key=` up to the next blank; blanks may stand between the two. Keys are told apart by blanks only.
    fn find(&self, key: &str) -> Option<&str> {
        let start = self.text.match_indices(key).find_map(|(at, _)| {
            let before = self.text.get(..at)?.ends_with(' ');
            let value = self.text.get(at + key.len()..)?.strip_prefix('=')?;
            before.then_some(value)
        })?;
        let value = start.trim_start_matches(' ');
        let value = value.split(' ').next().unwrap_or_default();
        (!value.is_empty()).then_some(value)
    }

    /// The text of the key.
    pub fn text(&self, key: &str) -> Option<&str> {
        let mut asked = self.asked.borrow_mut();
        if !asked.iter().any(|known| known == key) {
            asked.push(key.to_owned());
        }
        self.find(key)
    }

    /// The value of the key, nothing if it isn't given.
    pub fn get<T: Value>(&self, key: &str) -> Option<T> {
        let text = self.text(key)?;
        // a stream stops at any blank, a tabulator too
        let text = text
            .split(['\t', '\r', '\x0b', '\x0c'])
            .next()
            .unwrap_or_default();
        let (value, whole) = T::read(text);
        if !whole {
            let message = Message::new("vehicle.bad-value", "{section} {key}={text}: expected {expected}")
                .with("text", text)
                .with("expected", T::EXPECTED);
            self.tell(Severity::Warning, key, message);
        }
        Some(value)
    }

    /// Puts the value of the key to its place, which stays as it is without the key. Tells whether the key is there.
    pub fn set<T: Value>(&self, target: &mut T, key: &str) -> bool {
        match self.get(key) {
            Some(value) => {
                *target = value;
                true
            }
            None => false,
        }
    }

    /// The value of the key, or the default.
    pub fn or<T: Value>(&self, key: &str, default: T) -> T {
        self.get(key).unwrap_or(default)
    }

    /// The meaning of the word of the key; nothing without the key, and with a warning for an unknown word.
    pub fn word<T: Words>(&self, key: &str) -> Option<T> {
        let text = self.text(key)?;
        let value = T::from_word(text);
        if value.is_none() {
            let known: Vec<&str> = T::WORDS.iter().map(|(word, _)| *word).collect();
            let english = "{section} {key}={text}: expected one of {words}; taken as if it wasn't given";
            let message = Message::new("vehicle.bad-word", english)
                .with("text", text)
                .with("words", known.join(", "));
            self.tell(Severity::Warning, key, message);
        }
        value
    }

    fn limited(&self, target: &mut f64, key: &str, allowed: impl Fn(f64) -> bool, expected: &str) {
        if let Some(value) = self.get::<f64>(key) {
            if allowed(value) {
                *target = value;
            } else {
                let english = "{section} {key}={text} ignored: it has to be {expected}, {kept} kept";
                let message = Message::new("vehicle.out-of-range", english)
                    .with("text", value)
                    .with("expected", expected)
                    .with("kept", *target);
                self.tell(Severity::Warning, key, message);
            }
        }
    }

    /// A value the physics divides by: over 0, or it is ignored with a warning.
    pub fn positive(&self, target: &mut f64, key: &str) {
        self.limited(target, key, |value| value > 0.0, "over 0");
    }

    /// A size or a position of a table: kept within it, and told when it is cut (`size_within`, MaSzyna #1347).
    pub fn size_within(&self, target: &mut i32, key: &str, (least, most): (i32, i32)) {
        if !self.set(target, key) {
            return;
        }
        let taken = (*target).clamp(least, most);
        if taken != *target {
            self.at.error(format!(
                "{} {key}={target}: outside of its table, which has {least} to {most}; {taken} taken",
                self.section
            ));
            *target = taken;
        }
    }

    /// A time, a gain or a power: not under 0, or it is ignored with a warning.
    pub fn not_negative(&self, target: &mut f64, key: &str) {
        self.limited(target, key, |value| value >= 0.0, "at least 0");
    }

    /// A share of a whole, from 0 to 1 (`strict`: under 1), or it is ignored with a warning.
    pub fn share(&self, target: &mut f64, key: &str, strict: bool) {
        self.limited(
            target,
            key,
            |value| value >= 0.0 && (value < 1.0 || (!strict && value == 1.0)),
            if strict {
                "from 0 to under 1"
            } else {
                "from 0 to at most 1"
            },
        );
    }

    /// The parts of the text of the key between the separators; none without the key.
    pub fn list(&self, key: &str, separator: char) -> Vec<&str> {
        self.text(key)
            .map(|text| text.split(separator).collect())
            .unwrap_or_default()
    }

    /// Keys this section has, but only under a condition which isn't met here.
    pub fn unused(&self, keys: &[&str], because: &str) {
        for key in keys {
            if self.text(key).is_some() {
                let message = Message::new("vehicle.unused", "{section} {key} isn't used: {because}")
                    .with("because", because);
                self.tell(Severity::Info, key, message);
            }
        }
    }

    /// Tells the keys nobody asked for, and what isn't a key at all.
    pub fn finish(self) {
        let mut seen: Vec<&str> = Vec::new();
        let mut value_expected = false;
        let asked = self.asked.borrow();
        for (index, word) in self.text.split(' ').filter(|word| !word.is_empty()).enumerate() {
            // the first word is the name of the section
            let word = if index == 0 {
                match word.get(self.section.len()..) {
                    Some(rest) if !rest.is_empty() => rest,
                    _ => continue,
                }
            } else {
                word
            };
            match word.split_once('=') {
                Some((key, value)) if !key.is_empty() => {
                    value_expected = value.is_empty();
                    if seen.contains(&key) {
                        let english = "{section} {key} is given twice; the first one counts";
                        self.tell(
                            Severity::Warning,
                            key,
                            Message::new("vehicle.given-twice", english),
                        );
                    } else if !asked.iter().any(|known| known == key) {
                        let similar = asked.iter().find(|known| known.eq_ignore_ascii_case(key));
                        let message = match similar {
                            Some(known) => {
                                let english = "{section} {key} is unknown here; is it {known}?";
                                Message::new("vehicle.unknown-key-similar", english).with("known", known)
                            }
                            None => Message::new("vehicle.unknown-key", "{section} {key} is unknown here"),
                        };
                        self.tell(Severity::Warning, key, message);
                    }
                    seen.push(key);
                }
                _ if value_expected => value_expected = false,
                _ => {
                    let message = Message::new("vehicle.no-pair", "{section} `{word}` is no Key=value")
                        .with("section", self.section)
                        .with("word", word);
                    self.at.tell(Severity::Warning, message);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line<'a>(text: &str, diagnostics: &'a Diagnostics) -> Line<'a> {
        let place = Location::new("test.fiz", 3);
        Line::new("Brake:", text, At { place, diagnostics })
    }

    #[test]
    fn a_key_is_found_after_a_blank_only() {
        let faults = Diagnostics::default();
        let line = line("Brake: MaxBP=3.8 BP=4\tX=1 Y=  7 Z=", &faults);
        assert_eq!(line.get::<f64>("BP"), Some(4.0));
        assert_eq!(line.get::<f64>("MaxBP"), Some(3.8));
        assert_eq!(line.get::<f64>("X"), None);
        assert_eq!(line.get::<i32>("Y"), Some(7));
        assert_eq!(line.get::<i32>("Z"), None);
        assert_eq!(line.get::<i32>("maxbp"), None);
    }

    #[test]
    fn numbers_are_read_like_the_streams_read_them() {
        assert_eq!(i32::read("3.5"), (3, false));
        assert_eq!(i32::read("99999999999"), (i32::MAX, false));
        assert_eq!(i32::read("x"), (0, false));
        assert_eq!(f64::read("1,5"), (1.0, false));
        assert_eq!(f64::read("5e"), (0.0, false));
        assert_eq!(f64::read("-.5"), (-0.5, true));
        assert_eq!(f64::read("nan"), (0.0, false));
        assert_eq!(f32::read("0.96"), (0.96, true));
        assert_eq!(bool::read("YES"), (true, true));
        assert_eq!(bool::read("true"), (false, false));
    }

    #[test]
    fn faults_name_the_line_and_the_key() {
        let faults = Diagnostics::default();
        let read = line("Brake: MaxBP=abc Foo=1 maxcp=2 junk BCN=1 BCN=2", &faults);
        assert_eq!(read.get::<f64>("MaxBP"), Some(0.0));
        read.get::<f64>("MaxCP");
        read.get::<i32>("BCN");
        read.finish();
        let list = faults.list();
        let messages: Vec<String> = list.iter().map(ToString::to_string).collect();
        assert_eq!(messages.len(), 5, "{messages:#?}");
        assert!(messages[0].starts_with("test.fiz:3: warning: Brake: MaxBP=abc"));
        assert!(messages[1].contains("Foo is unknown"));
        assert!(messages[2].contains("is it MaxCP?"));
        assert!(messages[3].contains("`junk`"));
        assert!(messages[4].contains("BCN is given twice"));
    }

    #[test]
    fn values_out_of_their_range_are_ignored() {
        let faults = Diagnostics::default();
        let line = line("Brake: A=0 B=-1 C=0 D=1 E=1", &faults);
        let mut values = [5.0; 5];
        line.positive(&mut values[0], "A");
        line.not_negative(&mut values[1], "B");
        line.not_negative(&mut values[2], "C");
        line.share(&mut values[3], "D", true);
        line.share(&mut values[4], "E", false);
        assert_eq!(values, [5.0, 5.0, 0.0, 5.0, 1.0]);
        assert_eq!(faults.len(), 3);
    }
}
