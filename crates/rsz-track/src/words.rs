// SPDX-License-Identifier: MPL-2.0
//! The words of a node the scenery reader hands over unread, and numbers written as the original writes them.

use rsz_core::glam::DVec3;
use rsz_scenery::{Entry, Item, Name, Stretch};
use rsz_text::{Diagnostics, Location, Severity, leading_f64, leading_i64};

/// The most of a word told in a message, characters.
const SHOWN: usize = 60;

/// Something a scenery describes, with its name and its place in the text.
#[derive(Clone, Debug, PartialEq)]
pub struct Described<T> {
    /// Its name, in lower case.
    pub name: Option<Name>,
    /// Where the scenery describes it.
    pub at: Option<Location>,
    /// What it is.
    pub what: T,
}

impl<T> Described<T> {
    /// One with a name, not of a scenery.
    pub fn new(name: &str, what: T) -> Self {
        Self {
            name: (!name.is_empty()).then(|| name.into()),
            at: None,
            what,
        }
    }

    /// Its name, or nothing.
    pub fn name(&self) -> &str {
        self.name.as_deref().unwrap_or_default()
    }

    /// Tells of a fault of it.
    pub(crate) fn report(&self, kind: &str, message: &str, diagnostics: &Diagnostics) {
        let at = self.at.clone().unwrap_or_else(|| Location::new("", 0));
        let name = self.name.as_deref().unwrap_or("none");
        diagnostics.report(Severity::Error, at, format!("{kind} \"{name}\": {message}"));
    }
}

/// Reads an entry the scenery hands over word by word, if it is of a kind `read` knows. What can't be read is told, and the
/// rest is taken.
pub(crate) fn describe<T>(
    entry: &Entry,
    diagnostics: &Diagnostics,
    read: impl FnOnce(&str, &mut Words<'_>, DVec3) -> Option<T>,
) -> Option<Described<T>> {
    let Item::Other {
        kind,
        node,
        place,
        words,
    } = &entry.item
    else {
        return None;
    };
    let mut words = Words::new(words);
    let what = read(kind, &mut words, place.offset())?;
    let described = Described {
        name: (node.name.clone()).filter(|name| !name.is_empty() && &**name != "none"),
        at: Some(entry.at.clone()),
        what,
    };
    for problem in words.finish() {
        described.report(kind, &problem, diagnostics);
    }
    Some(described)
}

/// The words of an entry, read one after another.
pub(crate) struct Words<'a> {
    words: std::slice::Iter<'a, String>,
    problems: Vec<String>,
    short: bool,
}

impl<'a> Words<'a> {
    pub fn new(words: &'a [String]) -> Self {
        Self {
            words: words.iter(),
            problems: Vec::new(),
            short: false,
        }
    }

    /// What couldn't be read.
    pub fn finish(self) -> Vec<String> {
        self.problems
    }

    pub fn problem(&mut self, problem: impl Into<String>) {
        /// A broken entry of a million words says so often enough.
        const MOST: usize = 100;
        if self.problems.len() < MOST {
            self.problems.push(problem.into());
        }
    }

    /// The next word, as it is written.
    pub fn next_kept(&mut self) -> Option<&'a str> {
        self.words.next().map(String::as_str)
    }

    /// The next word in lower case.
    pub fn next(&mut self) -> Option<String> {
        self.next_kept().map(str::to_ascii_lowercase)
    }

    /// The word of a property, in lower case. Nothing, and it is told, where the entry ended.
    pub fn word(&mut self, what: &str) -> String {
        self.next().unwrap_or_else(|| {
            self.ended(what);
            String::new()
        })
    }

    /// A name of a file, with `/` between the folders.
    pub fn file(&mut self, what: &str) -> String {
        self.word(what).replace('\\', "/")
    }

    /// A name; nothing for `none`.
    pub fn name(&mut self, what: &str) -> Option<String> {
        Some(self.word(what)).filter(|name| !name.is_empty() && name != "none")
    }

    fn ended(&mut self, what: &str) {
        if !std::mem::replace(&mut self.short, true) {
            self.problem(format!("expected {what}, but the entry ends"));
        }
    }

    /// A number: 0, and it is told, for what isn't one.
    pub fn number(&mut self, what: &str) -> f64 {
        let Some(word) = self.next_kept() else {
            self.ended(what);
            return 0.0;
        };
        match leading_f64(word) {
            Some((value, rest)) => {
                if !rest.is_empty() {
                    self.problem(format!("expected a number for {what}, found \"{}\"", shown(word)));
                }
                value
            }
            None => {
                self.problem(format!("expected a number for {what}, found \"{}\"", shown(word)));
                0.0
            }
        }
    }

    /// A number of single precision.
    pub fn float(&mut self, what: &str) -> f32 {
        let value = self.number(what) as f32;
        if value.is_finite() { value } else { 0.0 }
    }

    /// Two numbers of single precision.
    pub fn pair(&mut self, what: &str) -> [f32; 2] {
        [(); 2].map(|()| self.float(what))
    }

    /// A whole number.
    pub fn whole(&mut self, what: &str) -> i32 {
        // held within the range, as casts are
        self.number(what) as i32
    }

    pub fn point(&mut self, what: &str) -> DVec3 {
        let [x, y, z] = [(); 3].map(|()| self.number(what));
        DVec3::new(x, y, z)
    }

    /// A path as those of the tracks are written, moved by the offset of its place.
    pub fn stretch(&mut self, offset: DVec3) -> Stretch {
        let start = self.point("the start of the axis") + offset;
        let first = self.float("the cant at the start of the axis");
        let control1 = self.point("a control point of the axis");
        let control2 = self.point("a control point of the axis");
        let end = self.point("the end of the axis") + offset;
        let second = self.float("the cant at the end of the axis");
        Stretch {
            start,
            control1,
            control2,
            end,
            roll: [first, second],
            radius: self.float("the radius of the axis"),
        }
    }
}

/// The start of a word, for a message.
pub(crate) fn shown(word: &str) -> String {
    word.chars().take(SHOWN).collect()
}

/// `atof`: the number a text begins with, 0 for none.
pub(crate) fn atof(text: &str) -> f64 {
    leading_f64(text).map_or(0.0, |(value, _)| value)
}

/// `atoi`: the whole number a text begins with, 0 for none, held within the range.
pub(crate) fn atoi(text: &str) -> i32 {
    leading_i64(text).map_or(0, |(value, _)| {
        value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    })
}

/// `{:g}`: six digits at most, without zeros at the end.
pub(crate) fn general(value: f64) -> String {
    if value == 0.0 || !value.is_finite() {
        return format!("{value}");
    }
    let digits = format!("{value:.5e}");
    let Some((mantissa, exponent)) = digits.split_once('e') else {
        return digits;
    };
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let bare = |text: &str| match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.').to_owned(),
        false => text.to_owned(),
    };
    if (-4..6).contains(&exponent) {
        bare(&format!("{value:.*}", (5 - exponent) as usize))
    } else {
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{}e{sign}{:02}", bare(mantissa), exponent.abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_the_original_writes_them() {
        for (value, text) in [
            (0.0, "0"),
            (40.0, "40"),
            (0.5, "0.5"),
            (1234.5, "1234.5"),
            (123_456.7, "123457"),
            (1e6, "1e+06"),
            (999_999.7, "1e+06"),
            (0.000_123_456_7, "0.000123457"),
            (0.000_012_5, "1.25e-05"),
            (-7.25, "-7.25"),
        ] {
            assert_eq!(general(value), text);
        }
    }

    #[test]
    fn words_which_are_not_numbers_are_told() {
        let words = ["1.5", "x", "7m"].map(str::to_owned);
        let mut words = Words::new(&words);
        assert_eq!(
            [(); 5].map(|()| words.number("the width")),
            [1.5, 0.0, 7.0, 0.0, 0.0]
        );
        // and the end only once
        assert_eq!(words.finish().len(), 3);
        assert_eq!((atof("12abc"), atof("abc")), (12.0, 0.0));
        assert_eq!((atoi("-3.9"), atoi(""), atoi("99999999999")), (-3, 0, i32::MAX));
    }
}
