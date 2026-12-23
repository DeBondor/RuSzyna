// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/parser.cpp
//! The files being read, one inside of another, and the tokens which come out of them.

use std::borrow::Cow;
use std::sync::Arc;

use super::{Current, Reader};
use crate::diagnostics::{Location, Severity};
use crate::encoding::{decode, decode_marked};
use crate::files::FileBytes;
use crate::message::Message;
use crate::scan::{Breaks, Case, Cursor, End, Piece};

const BYTE_ORDER_MARK: &[u8] = b"\xEF\xBB\xBF";
/// How long a token may get by the parameters put into it.
const MAX_SUBSTITUTED: usize = 1 << 20;

/// A file or a text being read, and how it came to be.
pub(super) struct Frame {
    pub bytes: FileBytes,
    pub cursor: Cursor,
    pub name: Arc<str>,
    /// What the names of the files it includes are relative to.
    pub root: Arc<str>,
    pub parameters: Vec<String>,
    /// It has a byte order mark, or it is a text of the program.
    pub utf8: bool,
    pub template: bool,
    pub included_at: Option<Location>,
}

impl Frame {
    pub(super) fn new(root: Arc<str>, name: Arc<str>, bytes: FileBytes) -> Self {
        let marked = bytes.as_slice().starts_with(BYTE_ORDER_MARK);
        let start = if marked { BYTE_ORDER_MARK.len() } else { 0 };
        let template = is_template(&name);
        Self {
            bytes,
            cursor: Cursor::new(start, 1),
            name,
            root,
            parameters: Vec::new(),
            utf8: marked,
            template,
            included_at: None,
        }
    }

    pub(super) fn from_str(root: Arc<str>, name: Arc<str>, text: &str) -> Self {
        let mut frame = Self::new(root, name, FileBytes::new(text.as_bytes().to_vec()));
        frame.utf8 = true;
        frame
    }

    /// The part of the file which was read, from 0 to 1.
    pub(super) fn progress(&self) -> f64 {
        if self.bytes.is_empty() {
            1.0
        } else {
            self.cursor.pos as f64 / self.bytes.len() as f64
        }
    }
}

impl Reader<'_> {
    /// Reads the next token of the frame `base` and of those included in it.
    pub(super) fn read_token(&mut self, base: usize, breaks: &Breaks, case: Case) -> bool {
        // in a loop rather than by a call for each directive, so that a long run of includes giving nothing doesn't use up
        // the stack
        'next: loop {
            let top = self.frames.len() - 1;
            let frame = &mut self.frames[top];
            let data = frame.bytes.as_slice();
            let scan = frame
                .cursor
                .scan(data, breaks, case, self.skip_comments, &mut self.buffer);
            self.current = Current {
                piece: scan.piece,
                level: top,
                line: frame.cursor.begin_line,
                cased: case == Case::Kept && !scan.quoted,
            };
            if scan.end == End::Break && !scan.high && (!scan.parameter || self.with_parameters == 0) {
                // most tokens are done with here: only a letter can start the directive
                let first = match scan.piece {
                    Piece::Source { start, .. } => data.get(start),
                    _ => self.buffer.first(),
                };
                if first.is_some_and(|&byte| byte != b'i') {
                    return true;
                }
            }
            if scan.high {
                let raw = match scan.piece {
                    Piece::Source { start, end } => &data[start..end],
                    _ => &self.buffer,
                };
                let decoded = if frame.utf8 {
                    decode_marked(raw)
                } else {
                    decode(raw)
                };
                if let Cow::Owned(text) = decoded {
                    self.buffer = text.into_bytes();
                    self.current.piece = Piece::Buffer;
                }
            }
            match scan.end {
                End::OpenQuote { line } => {
                    let message = Message::new("text.quotes-open", "the quotes opened here are not closed");
                    self.tell_line(top, line, Severity::Error, message);
                }
                End::OpenComment { line, block: true } => {
                    let message = Message::new("text.comment-open", "the comment opened here is not closed");
                    self.tell_line(top, line, Severity::Warning, message);
                }
                _ => {}
            }
            if scan.piece == Piece::Nothing {
                if top > base {
                    self.pop_frame();
                    continue;
                }
                self.current.line = self.frames[top].cursor.line;
                return false;
            }

            if self.with_parameters == 0 || !scan.parameter {
                if self.follow_include(top, breaks, case) {
                    continue;
                }
                return true;
            }
            // each file on the way puts its parameters in, and may find a directive in what comes out
            for level in (base..=top).rev() {
                let changed = self.put_parameters_in(level, case);
                if (changed || level == top) && self.follow_include(level, breaks, case) {
                    continue 'next;
                }
            }
            return true;
        }
    }

    pub(super) fn pop_frame(&mut self) {
        if let Some(frame) = self.frames.pop() {
            self.with_parameters -= usize::from(!frame.parameters.is_empty());
        }
        // nothing may refer to the frame any more; the next read comes right after
        self.current.piece = Piece::Nothing;
        self.current.level = self.current.level.min(self.frames.len() - 1);
    }

    /// Replaces `(pN)` in the current token with the N-th parameter of the frame. True if there was something to replace.
    fn put_parameters_in(&mut self, level: usize, case: Case) -> bool {
        let parameters = &self.frames[level].parameters;
        if parameters.is_empty() {
            return false;
        }
        let token = self.current_bytes();
        let Some(mut at) = find(token, b"(p") else {
            return false;
        };
        let mut result = std::mem::take(&mut self.spare);
        result.clear();
        let token = self.current_bytes();
        let mut rest = token;
        let mut changed = false;
        let mut too_long = false;
        // a parameter without its bracket is no parameter
        while let Some(length) = rest[at..].iter().position(|&byte| byte == b')') {
            // what isn't a number is parameter 0, which there never is: "(part)" becomes "none"
            let number = leading_number(&rest[at + 2..at + length]);
            let value = number.checked_sub(1).and_then(|index| parameters.get(index));
            result.extend_from_slice(&rest[..at]);
            let inserted = result.len();
            result.extend_from_slice(value.map_or(b"none", |value| value.as_bytes()));
            if case == Case::Lower {
                result[inserted..].make_ascii_lowercase();
            }
            rest = &rest[at + length + 1..];
            changed = true;
            too_long = result.len() > MAX_SUBSTITUTED + token.len();
            match find(rest, b"(p") {
                Some(next) if !too_long => at = next,
                _ => break,
            }
        }
        if changed {
            result.extend_from_slice(rest);
            self.spare = std::mem::replace(&mut self.buffer, result);
            self.current.piece = Piece::Buffer;
        } else {
            self.spare = result;
        }
        if too_long {
            self.report(
                Severity::Error,
                "the parameters make the text too long, the rest are not put in",
            );
        }
        changed
    }
}

/// By the name: an `.inc` file, made to be placed many times.
pub(super) fn is_template(name: &str) -> bool {
    name.as_bytes()
        .last_chunk::<4>()
        .is_some_and(|end| end.eq_ignore_ascii_case(b".inc"))
}

fn find(text: &[u8], what: &[u8; 2]) -> Option<usize> {
    text.windows(2).position(|pair| pair == what)
}

/// The number the text starts with, as `atoi` reads it; 0 if none or if it is negative.
fn leading_number(text: &[u8]) -> usize {
    let text = text.trim_ascii_start();
    let text = text.strip_prefix(b"+").unwrap_or(text);
    let digits = text.iter().take_while(|byte| byte.is_ascii_digit());
    digits.fold(0_usize, |number, digit| {
        number
            .saturating_mul(10)
            .saturating_add(usize::from(digit - b'0'))
    })
}
