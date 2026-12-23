// SPDX-License-Identifier: MPL-2.0
//! Numbers as text and back, the same on every system: the C libraries differ in the digits of an exponent, in how they
//! round a half, and in which words they take for numbers.

/// A number as LuaJIT reads one: decimal, or hexadecimal with a point and an exponent of two, `inf`, `nan`; spaces around it.
pub fn parse(text: &[u8]) -> Option<f64> {
    let text = std::str::from_utf8(text).ok()?;
    let text = text.trim_matches(|c: char| c.is_ascii_whitespace() || c == '\x0b');
    let (is_negative, digits) = match text.as_bytes().first()? {
        b'-' => (true, &text[1..]),
        b'+' => (false, &text[1..]),
        _ => (false, text),
    };
    let value = if let Some(digits) = digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")) {
        hexadecimal(digits)?
    } else {
        match digits.to_ascii_lowercase().as_str() {
            "inf" | "infinity" => f64::INFINITY,
            "nan" => f64::NAN,
            _ if digits.starts_with(|c: char| c.is_ascii_digit() || c == '.') => digits.parse().ok()?,
            _ => return None,
        }
    };
    Some(if is_negative { -value } else { value })
}

fn hexadecimal(text: &str) -> Option<f64> {
    let (mantissa, exponent) = match text.find(['p', 'P']) {
        Some(at) => (
            &text[..at],
            text[at + 1..].parse::<i32>().ok()?.clamp(-5000, 5000),
        ),
        None => (text, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if whole.is_empty() && fraction.is_empty() {
        return None;
    }
    // the digits past these don't fit a number anyway
    let mut value = 0.0_f64;
    for digit in whole.chars() {
        value = value * 16.0 + f64::from(digit.to_digit(16)?);
    }
    let mut place = 1.0 / 16.0;
    for digit in fraction.chars() {
        value += f64::from(digit.to_digit(16)?) * place;
        place /= 16.0;
    }
    for _ in 0..exponent.unsigned_abs() {
        value = if exponent > 0 { value * 2.0 } else { value * 0.5 };
    }
    Some(value)
}

/// A whole number in a base of 2 to 36, as `tonumber` with a base reads it.
pub fn parse_in_base(text: &[u8], base: u32) -> Option<f64> {
    let text = std::str::from_utf8(text)
        .ok()?
        .trim_matches(|c: char| c.is_ascii_whitespace() || c == '\x0b');
    let (is_negative, digits) = match text.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, text),
    };
    let digits = if base == 16 {
        digits
            .strip_prefix("0x")
            .or_else(|| digits.strip_prefix("0X"))
            .unwrap_or(digits)
    } else {
        digits
    };
    if digits.is_empty() {
        return None;
    }
    let value = digits.chars().try_fold(0.0, |value, digit| {
        Some(value * f64::from(base) + f64::from(digit.to_digit(base)?))
    })?;
    Some(if is_negative { -value } else { value })
}

/// A number as `tostring` writes it: `%.14g`.
pub fn text_of(value: f64) -> String {
    Spec {
        precision: Some(14),
        ..Spec::default()
    }
    .shortest(value, false)
}

/// The flags, the width and the precision of a conversion of `string.format`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Spec {
    left: bool,
    plus: bool,
    space: bool,
    zero: bool,
    alternate: bool,
    width: usize,
    precision: Option<usize>,
}

impl Spec {
    fn sign(&self, is_negative: bool) -> &'static str {
        match () {
            () if is_negative => "-",
            () if self.plus => "+",
            () if self.space => " ",
            () => "",
        }
    }

    fn pad(&self, result: &mut Vec<u8>, sign: &str, body: &[u8], by_zeros: bool) {
        let missing = self.width.saturating_sub(sign.len() + body.len());
        let zeros = by_zeros && !self.left;
        if !zeros && !self.left {
            result.resize(result.len() + missing, b' ');
        }
        result.extend_from_slice(sign.as_bytes());
        if zeros {
            result.resize(result.len() + missing, b'0');
        }
        result.extend_from_slice(body);
        if self.left {
            result.resize(result.len() + missing, b' ');
        }
    }

    /// `%e`, without the sign.
    fn exponential(&self, value: f64) -> String {
        let text = format!("{:.*e}", self.precision.unwrap_or(6), value.abs());
        let (digits, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        let (sign, exponent) = match exponent.strip_prefix('-') {
            Some(exponent) => ('-', exponent),
            None => ('+', exponent),
        };
        let point = if self.alternate && !digits.contains('.') {
            "."
        } else {
            ""
        };
        format!("{digits}{point}e{sign}{exponent:0>2}")
    }

    fn fixed(&self, value: f64) -> String {
        let text = format!("{:.*}", self.precision.unwrap_or(6), value.abs());
        if self.alternate && !text.contains('.') {
            text + "."
        } else {
            text
        }
    }

    /// `%g`, with the sign when it isn't left to somebody else.
    fn shortest(&self, value: f64, unsigned: bool) -> String {
        let sign = if value.is_sign_negative() && !value.is_nan() && !unsigned {
            "-"
        } else {
            ""
        };
        if !value.is_finite() {
            return format!("{sign}{}", if value.is_nan() { "nan" } else { "inf" });
        }
        let precision = self.precision.unwrap_or(6).max(1);
        let rounded = format!("{:.*e}", precision - 1, value.abs());
        let exponent: i32 = rounded
            .split_once('e')
            .and_then(|(_, exponent)| exponent.parse().ok())
            .unwrap_or(0);
        let precision = i32::try_from(precision).unwrap_or(i32::MAX);
        let inner = Spec {
            precision: Some(
                usize::try_from(if exponent < -4 || exponent >= precision {
                    precision - 1
                } else {
                    precision - 1 - exponent
                })
                .unwrap_or(0),
            ),
            alternate: self.alternate,
            ..Spec::default()
        };
        let text = if exponent < -4 || exponent >= precision {
            inner.exponential(value)
        } else {
            inner.fixed(value)
        };
        if self.alternate {
            return format!("{sign}{text}");
        }
        let (digits, exponent) = match text.find('e') {
            Some(at) => text.split_at(at),
            None => (text.as_str(), ""),
        };
        let digits = if digits.contains('.') {
            digits.trim_end_matches('0').trim_end_matches('.')
        } else {
            digits
        };
        format!("{sign}{digits}{exponent}")
    }

    fn integer(&self, result: &mut Vec<u8>, sign: &str, digits: String, prefix: &str) {
        let digits = match self.precision {
            Some(0) if digits == "0" => String::new(),
            Some(precision) => format!("{digits:0>precision$}"),
            None => digits,
        };
        let sign = format!("{sign}{prefix}");
        self.pad(
            result,
            &sign,
            digits.as_bytes(),
            self.zero && self.precision.is_none(),
        );
    }
}

/// What a conversion of `string.format` is given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Argument<'a> {
    Number(f64),
    Text(&'a [u8]),
    /// Neither; the name of its type.
    Other(&'a str),
    Missing,
}

impl Argument<'_> {
    /// The name of its type.
    pub fn got(&self) -> &str {
        match self {
            Argument::Number(_) => "number",
            Argument::Text(_) => "string",
            Argument::Other(kind) => kind,
            Argument::Missing => "no value",
        }
    }

    fn number(&self) -> Option<f64> {
        match self {
            Argument::Number(value) => Some(*value),
            Argument::Text(text) => parse(text),
            _ => None,
        }
    }
}

/// Why `string.format` made nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The text of the error.
    Wrong(String),
    /// The argument of this number, from 1, is for `%s` and neither a text nor a number.
    NotText(usize),
}

impl From<String> for Problem {
    fn from(text: String) -> Self {
        Problem::Wrong(text)
    }
}

/// `string.format`. A text longer than `limit` bytes isn't made.
pub fn format(format: &[u8], arguments: &[Argument], limit: usize) -> Result<Vec<u8>, Problem> {
    let mut result = Vec::with_capacity(format.len());
    let mut bytes = format.iter().copied().peekable();
    let mut index = 0;
    while let Some(byte) = bytes.next() {
        if result.len() > limit {
            return Err(too_long(limit).into());
        }
        if byte != b'%' {
            result.push(byte);
            continue;
        }
        if bytes.next_if_eq(&b'%').is_some() {
            result.push(b'%');
            continue;
        }
        let spec = spec(&mut bytes)?;
        let Some(conversion) = bytes.next() else {
            return Err("invalid conversion '%' to 'format'".to_owned().into());
        };
        index += 1;
        let argument = arguments.get(index - 1).copied().unwrap_or(Argument::Missing);
        let expected = |what: &str| {
            Err(format!(
                "bad argument #{} to 'format' ({what} expected, got {})",
                index + 1,
                argument.got()
            ))
            .map_err(Problem::Wrong)
        };
        match conversion {
            b's' | b'q' => {
                let written;
                let text = match argument {
                    Argument::Text(text) => text,
                    Argument::Number(value) => {
                        written = text_of(value);
                        written.as_bytes()
                    }
                    Argument::Other(_) if conversion == b's' => return Err(Problem::NotText(index)),
                    _ => return expected("string"),
                };
                if result.len().saturating_add(text.len()) > limit {
                    return Err(too_long(limit).into());
                }
                if conversion == b'q' {
                    quote(&mut result, text);
                } else {
                    let shown = spec.precision.map_or(text.len(), |most| most.min(text.len()));
                    spec.pad(&mut result, "", &text[..shown], false);
                }
            }
            _ if !b"cdiouxXeEfFgG".contains(&conversion) => {
                return Err(format!("invalid option '%{}' to 'format'", conversion.escape_ascii()).into());
            }
            _ => match argument.number() {
                Some(value) => spec.number(&mut result, conversion, value),
                None => return expected("number"),
            },
        }
    }
    if result.len() > limit {
        Err(too_long(limit).into())
    } else {
        Ok(result)
    }
}

fn too_long(limit: usize) -> String {
    format!("string.format: the result may be over the memory of a script ({limit} bytes)")
}

fn digits(bytes: &mut std::iter::Peekable<impl Iterator<Item = u8>>) -> Result<usize, String> {
    let mut value = 0;
    let mut count = 0;
    while let Some(digit) = bytes.next_if(u8::is_ascii_digit) {
        if count == 2 {
            return Err("invalid format (width or precision too long)".to_owned());
        }
        value = value * 10 + usize::from(digit - b'0');
        count += 1;
    }
    Ok(value)
}

fn spec(bytes: &mut std::iter::Peekable<impl Iterator<Item = u8>>) -> Result<Spec, String> {
    let mut spec = Spec::default();
    while let Some(flag) = bytes.next_if(|byte| b"-+ #0".contains(byte)) {
        match flag {
            b'-' => spec.left = true,
            b'+' => spec.plus = true,
            b' ' => spec.space = true,
            b'#' => spec.alternate = true,
            _ => spec.zero = true,
        }
    }
    spec.width = digits(bytes)?;
    if bytes.next_if_eq(&b'.').is_some() {
        spec.precision = Some(digits(bytes)?);
    }
    Ok(spec)
}

impl Spec {
    fn number(&self, result: &mut Vec<u8>, conversion: u8, value: f64) {
        match conversion {
            b'c' => self.pad(result, "", &[value as i64 as u8], false),
            b'd' | b'i' => {
                let whole = value as i64;
                let sign = self.sign(whole < 0);
                self.integer(result, sign, whole.unsigned_abs().to_string(), "");
            }
            b'u' | b'o' | b'x' | b'X' => {
                // a negative number shows its bits
                let bits = if value < 0.0 {
                    value as i64 as u64
                } else {
                    value as u64
                };
                let (digits, prefix) = match conversion {
                    b'o' => (format!("{bits:o}"), "0"),
                    b'x' => (format!("{bits:x}"), "0x"),
                    b'X' => (format!("{bits:X}"), "0X"),
                    _ => (bits.to_string(), ""),
                };
                let prefix = if self.alternate && bits != 0 { prefix } else { "" };
                self.integer(result, "", digits, prefix);
            }
            _ => {
                let sign = self.sign(value.is_sign_negative() && !value.is_nan());
                let text = match conversion.to_ascii_lowercase() {
                    _ if !value.is_finite() => if value.is_nan() { "nan" } else { "inf" }.to_owned(),
                    b'e' => self.exponential(value),
                    b'f' => self.fixed(value),
                    _ => self.shortest(value, true),
                };
                let text = if conversion.is_ascii_uppercase() {
                    text.to_ascii_uppercase()
                } else {
                    text
                };
                self.pad(result, sign, text.as_bytes(), self.zero && value.is_finite());
            }
        }
    }
}

/// `%q`: a text Lua reads back as it is.
fn quote(result: &mut Vec<u8>, text: &[u8]) {
    result.push(b'"');
    for &byte in text {
        match byte {
            b'"' | b'\\' | b'\n' => result.extend([b'\\', byte]),
            b'\r' => result.extend(b"\\r"),
            0 => result.extend(b"\\000"),
            _ => result.push(byte),
        }
    }
    result.push(b'"');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn formatted(text: &str, arguments: &[Argument]) -> String {
        match format(text.as_bytes(), arguments, 1000) {
            Ok(result) => String::from_utf8(result).unwrap(),
            Err(Problem::Wrong(problem)) => format!("error: {problem}"),
            Err(Problem::NotText(index)) => format!("not a text: {index}"),
        }
    }

    #[test]
    fn numbers_are_read_as_luajit_reads_them() {
        for (text, expected) in [
            ("12", Some(12.0)),
            (" -1.5e3\n", Some(-1500.0)),
            (".5", Some(0.5)),
            ("5.", Some(5.0)),
            ("+7", Some(7.0)),
            ("0x10", Some(16.0)),
            ("-0XfF.8", Some(-255.5)),
            ("0x1p-2", Some(0.25)),
            ("0xffffffffffff", Some(281_474_976_710_655.0)),
            ("inf", Some(f64::INFINITY)),
            ("-Infinity", Some(f64::NEG_INFINITY)),
            ("", None),
            ("  ", None),
            ("1 2", None),
            ("1e", None),
            ("0x", None),
            ("0x.", None),
            ("0xg", None),
            ("--1", None),
            ("-+1", None),
            ("infinite", None),
            ("1_000", None),
            ("e5", None),
        ] {
            assert_eq!(parse(text.as_bytes()), expected, "{text:?}");
        }
        assert!(parse(b"nan").unwrap().is_nan());
        assert_eq!(parse(b"\xff"), None);
        for (text, base, expected) in [
            ("ff", 16, Some(255.0)),
            ("0xFF", 16, Some(255.0)),
            ("-101", 2, Some(-5.0)),
            ("z", 36, Some(35.0)),
            ("8", 8, None),
            ("", 10, None),
            ("1.5", 10, None),
        ] {
            assert_eq!(parse_in_base(text.as_bytes(), base), expected, "{text:?}");
        }
    }

    #[test]
    fn numbers_are_written_with_fourteen_digits() {
        for (value, expected) in [
            (0.0, "0"),
            (-0.0, "-0"),
            (1.0, "1"),
            (0.1, "0.1"),
            (1.0 / 3.0, "0.33333333333333"),
            (100_000_000_000_000.0, "1e+14"),
            (99_999_999_999_999.0, "99999999999999"),
            (1e100, "1e+100"),
            (1.5e-7, "1.5e-07"),
            (0.0001, "0.0001"),
            (123_456.789, "123456.789"),
            (f64::INFINITY, "inf"),
            (f64::NEG_INFINITY, "-inf"),
            (f64::NAN, "nan"),
            (-f64::NAN, "nan"),
        ] {
            assert_eq!(text_of(value), expected);
        }
    }

    #[test]
    fn a_format_is_that_of_c() {
        use Argument::{Missing, Number, Other, Text};
        for (text, argument, expected) in [
            ("%d", Number(7.9), "7"),
            ("[%5d]", Number(-42.0), "[  -42]"),
            ("[%-5d]", Number(42.0), "[42   ]"),
            ("[%05d]", Number(-42.0), "[-0042]"),
            ("[%+d]", Number(3.0), "[+3]"),
            ("[% d]", Number(3.0), "[ 3]"),
            ("[%5.3d]", Number(7.0), "[  007]"),
            ("%i", Text(b"12"), "12"),
            ("%x", Number(255.0), "ff"),
            ("%#X", Number(255.0), "0XFF"),
            ("%x", Number(-1.0), "ffffffffffffffff"),
            ("%o", Number(8.0), "10"),
            ("%c", Number(65.0), "A"),
            ("%.2f", Number(2.0 / 3.0), "0.67"),
            // a half goes to the even digit, as in the libraries of Linux
            ("%.0f", Number(0.5), "0"),
            ("%.0f", Number(1.5), "2"),
            ("%8.3f", Number(-3.1417), "  -3.142"),
            ("%08.3f", Number(-3.1417), "-003.142"),
            ("%f", Number(1e15), "1000000000000000.000000"),
            ("%e", Number(12345.678), "1.234568e+04"),
            ("%.0e", Number(0.0), "0e+00"),
            ("%E", Number(1e-10), "1.000000E-10"),
            ("%g", Number(1e20), "1e+20"),
            ("%g", Number(0.00001234), "1.234e-05"),
            ("%.3g", Number(1234.0), "1.23e+03"),
            ("%#.3g", Number(1.0), "1.00"),
            ("%G", Number(f64::NAN), "NAN"),
            ("[%06.1f]", Number(f64::INFINITY), "[   inf]"),
            ("[%5s]", Text(b"ab"), "[   ab]"),
            ("[%-5.1s]", Text(b"ab"), "[a    ]"),
            ("%s", Number(0.5), "0.5"),
            ("%q", Text(b"a\"b\\\n\0"), "\"a\\\"b\\\\\\\n\\000\""),
            ("100%%", Missing, "100%"),
            (
                "%d",
                Text(b"x"),
                "error: bad argument #2 to 'format' (number expected, got string)",
            ),
            (
                "%s",
                Missing,
                "error: bad argument #2 to 'format' (string expected, got no value)",
            ),
            ("%s", Other("nil"), "not a text: 1"),
            (
                "%q",
                Other("nil"),
                "error: bad argument #2 to 'format' (string expected, got nil)",
            ),
            ("%y", Number(1.0), "error: invalid option '%y' to 'format'"),
            ("%", Number(1.0), "error: invalid conversion '%' to 'format'"),
            (
                "%100d",
                Number(1.0),
                "error: invalid format (width or precision too long)",
            ),
        ] {
            assert_eq!(formatted(text, &[argument]), expected, "{text}");
        }
        let long = [b'x'; 600];
        assert!(formatted("%s%s", &[Text(&long), Text(&long)]).starts_with("error: string.format"));
    }

    proptest::proptest! {
        #[test]
        fn what_is_written_is_read_back(value: f64) {
            let text = text_of(value);
            let back = parse(text.as_bytes()).unwrap();
            proptest::prop_assert!(back == value || value.is_nan() || ((back - value) / value).abs() < 1e-13);
        }

        #[test]
        fn garbage_is_no_harm(text: Vec<u8>, value: f64) {
            let _ = format(&text, &[Argument::Number(value), Argument::Text(&text)], 100);
            parse(&text);
            parse_in_base(&text, 36);
        }
    }
}
