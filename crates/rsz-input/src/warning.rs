// SPDX-License-Identifier: MPL-2.0
//! What is wrong with a file, told without giving the rest of it up.

use std::fmt;

/// Something in a file which was left out or put right.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Warning {
    /// The line, starting with 1. Nothing for what concerns the whole file.
    pub line: Option<usize>,
    /// What is wrong and what was expected.
    pub text: String,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.text),
            None => f.write_str(&self.text),
        }
    }
}

/// No more warnings than this for one file, since a file full of rubbish would give a list larger than itself.
const MOST_WARNINGS: usize = 200;

/// The warnings of one file.
#[derive(Clone, Debug, Default)]
pub(crate) struct Warnings {
    list: Vec<Warning>,
}

impl Warnings {
    pub(crate) fn add(&mut self, line: impl Into<Option<usize>>, text: impl Into<String>) {
        if self.list.len() < MOST_WARNINGS {
            let line = line.into();
            let text = text.into();
            self.list.push(Warning { line, text });
        } else if self.list.len() == MOST_WARNINGS {
            let text = "there is more to complain about".to_owned();
            self.list.push(Warning { line: None, text });
        }
    }

    pub(crate) fn finish(self) -> Vec<Warning> {
        self.list
    }
}

/// The start of a text from a file, short enough for a message.
pub(crate) fn excerpt(text: &str) -> String {
    const LONGEST: usize = 40;
    if text.chars().nth(LONGEST).is_none() {
        return text.to_owned();
    }
    text.chars().take(LONGEST).chain("...".chars()).collect()
}

/// The largest file read. The real ones have a few KiB.
pub(crate) const LARGEST_FILE: usize = 1 << 20;

/// The text of a file, with whatever isn't UTF-8 replaced.
pub(crate) fn decode(bytes: &[u8], warnings: &mut Warnings) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    if bytes.len() > LARGEST_FILE {
        warnings.add(None, "the file is larger than 1 MiB, the rest was left out");
    }
    let bytes = bytes.get(..LARGEST_FILE).unwrap_or(bytes);
    String::from_utf8_lossy(bytes).into_owned()
}
