// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/parser.h, utilities/datanumber.h
//! Values written as tokens.

/// What a token makes as a value of some type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parsed<T> {
    /// The whole token is the value.
    Exact(T),
    /// The value the original reads out of the token, though not all of it belongs to the value ("12abc", "1,5").
    Loose(T),
    /// There is no such value in it.
    Bad,
}

/// A value [`Reader::read`](crate::Reader::read) can read from one token. Implement it for enumerations of keywords.
pub trait FromToken: Sized {
    /// What is expected, for the message about a token which is something else: "a number".
    const EXPECTED: &'static str;

    /// Reads the token, which comes in lower case.
    fn from_token(text: &str) -> Parsed<Self>;
}

/// The number at the start of a text and what follows it. Blanks and a sign may come first. Only a point is a decimal
/// separator, as in the original, so "1,5" is 1 followed by ",5". Nothing if there is no number or it is out of range.
pub fn leading_f64(text: &str) -> Option<(f64, &str)> {
    let text = text.trim_start();
    let (number, rest) = text.split_at_checked(number_length(text.as_bytes()))?;
    let value: f64 = number.parse().ok()?;
    value.is_finite().then_some((value, rest))
}

/// The whole number at the start of a text and what follows it, as [`leading_f64`].
pub fn leading_i64(text: &str) -> Option<(i64, &str)> {
    let text = text.trim_start();
    let signed = usize::from(text.starts_with(['+', '-']));
    let digits = text.bytes().skip(signed).take_while(u8::is_ascii_digit).count();
    let (number, rest) = text.split_at_checked(if digits == 0 { 0 } else { signed + digits })?;
    Some((number.parse().ok()?, rest))
}

/// The length of the longest beginning which is a decimal number, 0 if none is.
fn number_length(text: &[u8]) -> usize {
    let digits = |from: usize| text.iter().skip(from).take_while(|b| b.is_ascii_digit()).count();
    let at = |index: usize| text.get(index).copied().unwrap_or_default();
    let mut length = usize::from(matches!(at(0), b'+' | b'-'));
    let whole = digits(length);
    length += whole;
    let mut fraction = 0;
    if at(length) == b'.' {
        fraction = digits(length + 1);
        if whole + fraction > 0 {
            length += 1 + fraction;
        }
    }
    if whole + fraction == 0 {
        return 0;
    }
    if matches!(at(length), b'e' | b'E') {
        let sign = usize::from(matches!(at(length + 1), b'+' | b'-'));
        let exponent = digits(length + 1 + sign);
        if exponent > 0 {
            length += 1 + sign + exponent;
        }
    }
    length
}

/// Starts as a number, so that the parser of Rust isn't asked about "inf" and "nan", which the original doesn't take.
fn starts_as_number(text: &str) -> bool {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    unsigned.starts_with(|c: char| c.is_ascii_digit() || c == '.')
}

/// Digits with a point among them, as nearly all numbers of the files are, read in half the time the general way takes.
/// The digits as a whole number and the power of ten are both exact, so the one division rounds as it should.
fn plain_decimal(text: &str) -> Option<f64> {
    const POWERS: [f64; 16] = [
        1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
    ];
    let (negative, digits) = match text.as_bytes() {
        [b'-', digits @ ..] => (true, digits),
        digits => (false, digits),
    };
    // 15 digits fit into the 53 bits of the mantissa
    if digits.len() > 16 {
        return None;
    }
    let mut number = 0_u64;
    let mut point = None;
    for (index, &byte) in digits.iter().enumerate() {
        match byte {
            b'0'..=b'9' => number = number * 10 + u64::from(byte - b'0'),
            b'.' if point.is_none() => point = Some(index),
            _ => return None,
        }
    }
    let fraction = point.map_or(0, |point| digits.len() - point - 1);
    if digits.len() - usize::from(point.is_some()) > 15 || digits.len() == usize::from(point.is_some()) {
        return None;
    }
    let value = number as f64 / POWERS.get(fraction)?;
    Some(if negative { -value } else { value })
}

impl FromToken for f64 {
    const EXPECTED: &'static str = "a number";

    fn from_token(text: &str) -> Parsed<Self> {
        if let Some(value) = plain_decimal(text) {
            return Parsed::Exact(value);
        }
        if !starts_as_number(text) && !text.starts_with(char::is_whitespace) {
            return Parsed::Bad;
        }
        if let Ok(value) = text.parse::<f64>()
            && value.is_finite()
        {
            return Parsed::Exact(value);
        }
        match leading_f64(text) {
            Some((value, "")) => Parsed::Exact(value),
            Some((value, _)) => Parsed::Loose(value),
            None => Parsed::Bad,
        }
    }
}

impl FromToken for f32 {
    const EXPECTED: &'static str = "a number";

    fn from_token(text: &str) -> Parsed<Self> {
        // parsed as what it is, for a number rounded to f64 and then to f32 can be off by one
        if starts_as_number(text)
            && let Ok(value) = text.parse::<f32>()
            && value.is_finite()
        {
            return Parsed::Exact(value);
        }
        match f64::from_token(text) {
            Parsed::Exact(value) if (value as f32).is_finite() => Parsed::Exact(value as f32),
            Parsed::Loose(value) if (value as f32).is_finite() => Parsed::Loose(value as f32),
            _ => Parsed::Bad,
        }
    }
}

macro_rules! whole_numbers {
    ($($type:ty),*) => {$(
        impl FromToken for $type {
            const EXPECTED: &'static str = "a whole number";

            fn from_token(text: &str) -> Parsed<Self> {
                let fits = |(value, rest)| <$type>::try_from(value).ok().zip(Some(rest));
                let Some((value, rest)) = leading_i64(text).and_then(fits) else { return Parsed::Bad };
                // "3.0" is as good as "3"; "3.9" is 3 too, but hardly what the author meant
                match rest.strip_prefix('.').unwrap_or(rest).trim_start_matches('0') {
                    "" if rest.is_empty() || rest.starts_with('.') => Parsed::Exact(value),
                    _ => Parsed::Loose(value),
                }
            }
        }
    )*};
}

whole_numbers!(i64, i32, u32, u16, u8, usize);

impl FromToken for bool {
    const EXPECTED: &'static str = "yes or no";

    /// `true`, `yes` and `1` are true. Anything else is false in the original, but only the opposites of these are meant.
    fn from_token(text: &str) -> Parsed<Self> {
        let is = |words: [&str; 3]| words.iter().any(|word| text.eq_ignore_ascii_case(word));
        if is(["true", "yes", "1"]) {
            Parsed::Exact(true)
        } else if is(["false", "no", "0"]) {
            Parsed::Exact(false)
        } else {
            Parsed::Loose(false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Parsed::{Bad, Exact, Loose};
    use super::*;

    // the texts of tests/unit/test_data_number.cpp and what std::stod makes of them
    #[test]
    fn numbers_with_a_fraction() {
        for (text, expected) in [
            ("0", Exact(0.0)),
            ("-5", Exact(-5.0)),
            ("+3", Exact(3.0)),
            (" 7", Exact(7.0)),
            ("\t8", Exact(8.0)),
            ("007", Exact(7.0)),
            ("12abc", Loose(12.0)),
            ("0.5f", Loose(0.5)),
            ("-0.25", Exact(-0.25)),
            (".5", Exact(0.5)),
            ("7.", Exact(7.0)),
            ("1e3", Exact(1000.0)),
            ("-1.5e3", Exact(-1500.0)),
            ("1e-3", Exact(0.001)),
            ("2:", Loose(2.0)),
            ("1-2", Loose(1.0)),
            ("1,5", Loose(1.0)),
            ("1.2.3", Loose(1.2)),
            ("5e", Loose(5.0)),
            ("5e+", Loose(5.0)),
            ("0x10", Loose(0.0)),
            ("1e60", Exact(1e60)),
        ] {
            assert_eq!(f64::from_token(text), expected, "{text}");
        }
        for text in [
            "", " ", "-", "+", ".", "-.", "--1", "-+1", "abc", "x12", "1e400", "nan", "inf", "-inf", "ą",
        ] {
            assert_eq!(f64::from_token(text), Bad, "{text}");
        }
        assert_eq!(f32::from_token("0.1"), Exact(0.1_f32));
        assert_eq!(f32::from_token("0.5f"), Loose(0.5));
        assert_eq!(f32::from_token("1e60"), Bad);
    }

    #[test]
    fn plain_decimals_are_the_same_as_the_general_way_reads_them() {
        let mut rng = rsz_core::Rng::named(1, "decimals");
        let mut read = 0;
        for _ in 0..200_000 {
            let digits = rng.next_u64() % 10_u64.pow(1 + (rng.next_u64() % 16) as u32);
            let mut text = digits.to_string();
            text.insert(rng.next_u64() as usize % (text.len() + 1), '.');
            if rng.next_u64().is_multiple_of(2) {
                text.insert(0, '-');
            }
            if let Some(value) = plain_decimal(&text) {
                read += 1;
                assert_eq!(value.to_bits(), text.parse::<f64>().unwrap().to_bits(), "{text}");
            }
        }
        assert!(read > 150_000);
        assert_eq!(plain_decimal("-0").map(f64::to_bits), Some((-0.0_f64).to_bits()));
        for text in ["", "-", ".", "-.", "1.2.3", "+1", "1e3", "1234567890123456", "1x"] {
            assert_eq!(plain_decimal(text), None, "{text}");
        }
    }

    #[test]
    fn whole_numbers() {
        for (text, expected) in [
            ("12", Exact(12)),
            ("-5", Exact(-5)),
            ("+3", Exact(3)),
            ("12abc", Loose(12)),
            ("3.0", Exact(3)),
            ("3.", Exact(3)),
            ("3.9", Loose(3)),
            ("1-2", Loose(1)),
            ("2147483647", Exact(i32::MAX)),
            ("-2147483648", Exact(i32::MIN)),
            ("2147483648", Bad),
            ("99999999999999999999999", Bad),
            ("-", Bad),
            ("--1", Bad),
            ("abc", Bad),
            (".5", Bad),
            ("", Bad),
        ] {
            assert_eq!(i32::from_token(text), expected, "{text}");
        }
        assert_eq!(u8::from_token("-1"), Bad);
        assert_eq!(u8::from_token("255"), Exact(255));
        assert_eq!(leading_i64("12:x"), Some((12, ":x")));
    }

    #[test]
    fn flags() {
        for (text, expected) in [
            ("Yes", Exact(true)),
            ("true", Exact(true)),
            ("1", Exact(true)),
            ("no", Exact(false)),
            ("FALSE", Exact(false)),
            ("0", Exact(false)),
            ("maybe", Loose(false)),
            ("2", Loose(false)),
        ] {
            assert_eq!(bool::from_token(text), expected, "{text}");
        }
    }
}
