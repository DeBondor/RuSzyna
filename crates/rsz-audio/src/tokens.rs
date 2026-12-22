// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/parser.cpp, utilities/datanumber.h
//! The tokens a sound definition is read from.

/// A text cut into tokens the way the MaSzyna parser does it. A reader of vehicle definitions or sceneries, which
/// also handles their `include`s and parameters, implements it so that a sound can be read in the middle of a file.
pub trait TokenSource {
    /// The next token, separated by any of the characters of `breaks`, in lower case if asked for (what stands in
    /// quotes is kept as it is). None at the end of the text.
    fn next_token(&mut self, lower: bool, breaks: &str) -> Option<String>;

    /// The file and the line the last token came from, for the warnings.
    fn place(&self) -> String;
}

/// [`TokenSource`] over a plain text.
#[derive(Clone, Debug)]
pub struct TextTokens<'a> {
    name: &'a str,
    text: &'a str,
    at: usize,
    line: usize,
}

impl<'a> TextTokens<'a> {
    /// Tokens of `text`; `name` stands in the warnings.
    pub fn new(name: &'a str, text: &'a str) -> Self {
        Self {
            name,
            text: text.strip_prefix('\u{feff}').unwrap_or(text),
            at: 0,
            line: 1,
        }
    }

    fn take(&mut self) -> Option<char> {
        let c = self.text[self.at..].chars().next()?;
        self.at += c.len_utf8();
        if c == '\n' {
            self.line += 1;
        }
        Some(c)
    }

    fn quoted(&mut self, token: &mut String) {
        while let Some(c) = self.take() {
            match c {
                '"' => return,
                '\\' => {
                    if let Some(escaped) = self.take() {
                        token.push(escaped);
                    }
                }
                _ => token.push(c),
            }
        }
    }

    fn skip_past(&mut self, mark: &str) {
        let rest = &self.text[self.at..];
        let length = rest.find(mark).map_or(rest.len(), |at| at + mark.len());
        self.line += rest[..length].matches('\n').count();
        self.at += length;
    }
}

impl TokenSource for TextTokens<'_> {
    fn next_token(&mut self, lower: bool, breaks: &str) -> Option<String> {
        let mut token = String::new();
        while let Some(c) = self.take() {
            if breaks.contains(c) {
                if token.is_empty() {
                    continue;
                }
                return Some(token);
            }
            if c == '"' {
                self.quoted(&mut token);
                continue;
            }
            token.push(if lower { c.to_ascii_lowercase() } else { c });
            for (mark, end) in [("//", "\n"), ("/*", "*/")] {
                if token.ends_with(mark) {
                    token.truncate(token.len() - mark.len());
                    self.skip_past(end);
                    if !token.is_empty() {
                        return Some(token);
                    }
                }
            }
        }
        (!token.is_empty()).then_some(token)
    }

    fn place(&self) -> String {
        format!("{} (line {})", self.name, self.line)
    }
}

/// The number at the start of a text, what follows it left out ("0.5f" is 0.5).
pub(crate) fn leading_number(text: &str) -> Option<f32> {
    let text = text.trim_start();
    let bytes = text.as_bytes();
    let digits = |from: usize| bytes[from..].iter().take_while(|b| b.is_ascii_digit()).count();
    let mut end = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let whole = digits(end);
    end += whole;
    let mut fraction = 0;
    if bytes.get(end) == Some(&b'.') {
        fraction = digits(end + 1);
        if whole + fraction > 0 {
            end += 1 + fraction;
        }
    }
    if whole + fraction == 0 {
        return None;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let exponent = digits((end + 1 + sign).min(bytes.len()));
        if exponent > 0 {
            end += 1 + sign + exponent;
        }
    }
    text[..end].parse().ok().filter(|v: &f32| v.is_finite())
}

/// The number of a numbered key: the run of digits and minus signs from the first of them on, read up to where it stops
/// being a number ("sound12:" is 12). The outer None is a key without any, the inner one a run which is no number.
pub(crate) fn numbered_key(key: &str) -> Option<Option<i32>> {
    let part = |c: char| c == '-' || c.is_ascii_digit();
    let start = key.find(part)?;
    let run = &key[start..];
    let run = &run[..run.find(|c| !part(c)).unwrap_or(run.len())];
    let sign = usize::from(run.starts_with('-'));
    let end = run[sign..].find('-').map_or(run.len(), |at| at + sign);
    Some(run[..end].parse().ok())
}

const BLOCK_BREAK: &str = "\n\r\t ,;";

/// Takes the block which comes next, from its `{` to the matching `}`, as text which gives the same tokens when read
/// again. None if the next token (which is taken) isn't `{`. A block cut off by the end of the text is closed.
pub(crate) fn capture_block(input: &mut dyn TokenSource) -> Option<String> {
    if input.next_token(true, BLOCK_BREAK)? != "{" {
        return None;
    }
    let mut block = String::from("{");
    let mut depth = 1_usize;
    while depth > 0 {
        let Some(token) = input.next_token(true, BLOCK_BREAK) else {
            block.push_str(" }");
            break;
        };
        match token.as_str() {
            "{" => depth += 1,
            "}" => depth -= 1,
            _ => {}
        }
        block.push(' ');
        let needs_quotes = token
            .chars()
            .any(|c| c.is_ascii_whitespace() || c.is_ascii_uppercase() || ",;\"\\".contains(c))
            || token.contains("//")
            || token.contains("/*");
        if needs_quotes {
            block.push('"');
            for c in token.chars() {
                if matches!(c, '"' | '\\') {
                    block.push('\\');
                }
                block.push(c);
            }
            block.push('"');
        } else {
            block.push_str(&token);
        }
    }
    Some(block)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capture(text: &str) -> (Option<String>, Option<String>) {
        let mut tokens = TextTokens::new("test", text);
        let block = capture_block(&mut tokens);
        (block, tokens.next_token(true, BLOCK_BREAK))
    }

    fn keys(text: &str) -> Vec<String> {
        let mut tokens = TextTokens::new("test", text);
        std::iter::from_fn(|| tokens.next_token(true, "\n\r\t  ,;[]")).collect()
    }

    #[test]
    fn blocks_are_taken_to_their_end() {
        let (block, next) = capture("{ soundmain: engine_cab.wav } range: 50");
        assert_eq!(block.as_deref(), Some("{ soundmain: engine_cab.wav }"));
        assert_eq!(next.as_deref(), Some("range:"));
        let (block, next) = capture("{ a: { b: c } d: e } f:");
        assert_eq!(block.as_deref(), Some("{ a: { b: c } d: e }"));
        assert_eq!(next.as_deref(), Some("f:"));
        let (block, next) = capture("engine_cab.wav range: 50");
        assert_eq!((block, next.as_deref()), (None, Some("range:")));
        let (block, next) = capture("{ soundmain: engine_cab.wav");
        assert_eq!(block.as_deref(), Some("{ soundmain: engine_cab.wav }"));
        assert_eq!(next, None);
    }

    #[test]
    fn a_captured_block_gives_the_same_tokens() {
        let text = "{\n soundmain: [ engine_cab_a.wav, engine_cab_b.wav ]\n soundproofing: [1.0,0.8;0.5 0.1 0.1 0.1]\n \
                    // a comment\n sound0: idle.wav sound50: half.wav sound100: full.wav\n pitch50: 1.1 crossfade: 25\n}";
        let whole = format!("{text} next:");
        let (block, next) = capture(&whole);
        assert_eq!(keys(&block.unwrap()), keys(text));
        assert_eq!(next.as_deref(), Some("next:"));
    }

    #[test]
    fn quoted_names_keep_their_case() {
        let (block, _) = capture(r#"{ soundmain: "Cab Engine.wav" soundend: Stop.WAV }"#);
        assert_eq!(
            block.as_deref(),
            Some(r#"{ soundmain: "Cab Engine.wav" soundend: stop.wav }"#)
        );
    }

    #[test]
    fn numbers_are_read_as_far_as_they_go() {
        assert_eq!(leading_number("0.5f"), Some(0.5));
        assert_eq!(leading_number("-12abc"), Some(-12.0));
        assert_eq!(leading_number(".25"), Some(0.25));
        assert_eq!(leading_number("1e2x"), Some(100.0));
        assert_eq!(leading_number("1e"), Some(1.0));
        assert_eq!(leading_number("abc"), None);
        assert_eq!(leading_number("-"), None);
        assert_eq!(leading_number("9e99"), None);
        assert_eq!(numbered_key("sound12:"), Some(Some(12)));
        assert_eq!(numbered_key("sound-5:"), Some(Some(-5)));
        assert_eq!(numbered_key("sound-:"), Some(None));
        assert_eq!(numbered_key("sound3-4:"), Some(Some(3)));
        assert_eq!(numbered_key("soundx:"), None);
    }

    #[test]
    fn comments_and_lines() {
        let mut t = TextTokens::new("f.mmd", "a//b\n/* c\n */ d");
        assert_eq!(t.next_token(true, " \n").as_deref(), Some("a"));
        assert_eq!(t.next_token(true, " \n").as_deref(), Some("d"));
        assert_eq!(t.place(), "f.mmd (line 3)");
    }
}
