// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/utilities.h (extract_value)
//! Reading the values of the `Security:` section of a vehicle definition.

use std::fmt;

/// A value of a definition which doesn't read. The one who read the file knows which file and line it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigFault {
    /// The key of the section.
    pub key: &'static str,
    /// What stands there.
    pub value: String,
    /// What was to stand there.
    pub expected: &'static str,
}

impl fmt::Display for ConfigFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}={}: expected {}", self.key, self.value, self.expected)
    }
}

impl std::error::Error for ConfigFault {}

/// The keys of a section, and the faults found in them.
pub(crate) struct Keys<'a, F: Fn(&str) -> Option<&'a str>> {
    lookup: F,
    pub faults: Vec<ConfigFault>,
}

impl<'a, F: Fn(&str) -> Option<&'a str>> Keys<'a, F> {
    pub fn new(lookup: F) -> Self {
        Self {
            lookup,
            faults: Vec::new(),
        }
    }

    pub fn text(&self, key: &str) -> &'a str {
        (self.lookup)(key).unwrap_or_default()
    }

    /// `yes` in any case; the default without the key.
    pub fn flag(&self, key: &str, default: bool) -> bool {
        match self.text(key) {
            "" => default,
            value => value.eq_ignore_ascii_case("yes"),
        }
    }

    /// A number as a C++ stream reads it, the text after it left out: with a fault, as is one which isn't a number, for which
    /// the default is kept.
    pub fn number(&mut self, key: &'static str, default: f64) -> f64 {
        let value = self.text(key);
        if value.is_empty() {
            return default;
        }
        let length = number_length(value);
        let read = value[..length]
            .parse()
            .ok()
            .filter(|number: &f64| number.is_finite());
        if read.is_none() || length < value.len() {
            self.faults.push(ConfigFault {
                key,
                value: value.to_owned(),
                expected: "a number",
            });
        }
        read.unwrap_or(default)
    }
}

/// How many bytes at the start of the text are a decimal number.
fn number_length(text: &str) -> usize {
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        bytes[from..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count()
    };
    let sign = |from: usize| usize::from(matches!(bytes.get(from), Some(b'+' | b'-')));
    let mut end = sign(0);
    let whole = digits(end);
    end += whole;
    let mut fraction = 0;
    if bytes.get(end) == Some(&b'.') {
        fraction = digits(end + 1);
        end += 1 + fraction;
    }
    if whole + fraction == 0 {
        return 0;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let from = end + 1 + sign(end + 1);
        let exponent = digits(from);
        if exponent > 0 {
            end = from + exponent;
        }
    }
    end
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn read(value: &str) -> (f64, usize) {
        let mut keys = Keys::new(|_| Some(value));
        let number = keys.number("AwareDelay", 7.0);
        (number, keys.faults.len())
    }

    #[test]
    fn numbers_as_a_stream_reads_them() {
        assert_eq!(read("2.5"), (2.5, 0));
        assert_eq!(read("-1e2"), (-100.0, 0));
        assert_eq!(read("5."), (5.0, 0));
        assert_eq!(read("60s"), (60.0, 1));
        assert_eq!(read("1e"), (1.0, 1));
        assert_eq!(read("2,5"), (2.0, 1));
        assert_eq!(read("abc"), (7.0, 1));
        assert_eq!(read("1e999"), (7.0, 1));
        assert_eq!(read(""), (7.0, 0));
    }

    proptest! {
        #[test]
        fn any_text_reads_as_a_finite_number(value in "\\PC*") {
            let (number, _) = read(&value);
            prop_assert!(number.is_finite());
        }

        #[test]
        fn text_like_a_number_reads_too(value in "[-+0-9.eE]{0,12}") {
            let (number, _) = read(&value);
            prop_assert!(number.is_finite());
        }
    }
}
