// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/parser.cpp
//! One token out of the bytes of one file: separators, quotes, comments and the counting of lines.

const BREAK: u8 = 1;
const LINE: u8 = 2;
const QUOTE: u8 = 4;
/// Ends the mark a comment opens with, `//` or `/*`.
const MARK: u8 = 8;
const UPPER: u8 = 16;
/// Not ASCII: the token has to be decoded.
const HIGH: u8 = 32;
/// May open a parameter, `(p1)`.
const PARAMETER: u8 = 64;

/// The characters which separate tokens. Make those which are not here once, as constants: each holds a table.
#[derive(Clone)]
pub struct Breaks {
    classes: [u8; 256],
    /// Reads whole lines, where the include directive is a part of a line.
    lines: bool,
}

impl Breaks {
    /// Spaces, tabs, line ends and semicolons: what everything is read with unless something else is asked for.
    pub const WORDS: Breaks = Breaks::new(b"\n\r\t ;");
    /// The same and commas.
    pub const COMMAS: Breaks = Breaks::new(b"\n\r\t ,;");
    /// The same, commas and square brackets, for vectors.
    pub const VECTORS: Breaks = Breaks::new(b"\n\r\t ,;[]");
    /// Line ends only.
    pub const LINES: Breaks = Breaks::new(b"\n\r");

    /// The separators, which have to be ASCII; other bytes are ignored. With none, the rest of the text is one token.
    pub const fn new(separators: &[u8]) -> Self {
        let mut classes = [0; 256];
        let mut byte = 0;
        while byte < 256 {
            classes[byte] = match byte as u8 {
                b'\n' => LINE,
                b'"' => QUOTE,
                b'/' | b'*' => MARK,
                b'A'..=b'Z' => UPPER,
                b'(' => PARAMETER,
                0x80.. => HIGH,
                _ => 0,
            };
            byte += 1;
        }
        let mut index = 0;
        let (mut line_ends, mut others) = (0, 0);
        while index < separators.len() {
            let separator = separators[index];
            if separator.is_ascii() {
                if separator == b'\n' || separator == b'\r' {
                    line_ends |= separator;
                } else {
                    others += 1;
                }
                classes[separator as usize] |= BREAK;
            }
            index += 1;
        }
        Self {
            classes,
            lines: line_ends == b'\n' | b'\r' && others == 0,
        }
    }

    pub(crate) fn are_lines(&self) -> bool {
        self.lines
    }
}

impl std::fmt::Debug for Breaks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let separators: String = (0..128_u8)
            .filter(|&b| self.classes[usize::from(b)] & BREAK != 0)
            .map(char::from)
            .collect();
        write!(f, "Breaks({separators:?})")
    }
}

/// What happens to the letters of a token. Text in quotes always stays as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    /// The ASCII letters are made small, which is what keywords and most names are read with.
    Lower,
    /// As written.
    Kept,
}

/// Where the reading of a file got to, and where the last token began.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cursor {
    pub pos: usize,
    pub line: u32,
    pub begin: usize,
    pub begin_line: u32,
}

/// Where the text of the token is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Piece {
    /// There is no token.
    Nothing,
    /// In the bytes of the file, as it is.
    Source { start: usize, end: usize },
    /// Put together in the buffer.
    Buffer,
}

/// What ended the token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    Break,
    Comment,
    Data,
    /// The data ended inside of a comment.
    OpenComment {
        line: u32,
        block: bool,
    },
    /// The data ended inside of quotes.
    OpenQuote {
        line: u32,
    },
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Scan {
    pub piece: Piece,
    pub end: End,
    /// There are bytes outside of ASCII in it.
    pub high: bool,
    /// There is an opening bracket in it, so there may be parameters.
    pub parameter: bool,
    /// Some of it was in quotes.
    pub quoted: bool,
}

fn count_lines(bytes: &[u8]) -> u32 {
    bytes.iter().filter(|&&byte| byte == b'\n').count() as u32
}

/// The offset past a block comment, given the text after its opening mark.
fn block_end(text: &[u8]) -> Option<usize> {
    text.windows(2).position(|pair| pair == b"*/").map(|at| at + 2)
}

impl Cursor {
    pub fn new(pos: usize, line: u32) -> Self {
        Self {
            pos,
            line,
            begin: pos,
            begin_line: line,
        }
    }

    /// Passes over some bytes and counts the lines in them.
    pub fn skip(&mut self, data: &[u8], count: usize) {
        let end = self.pos.saturating_add(count).min(data.len());
        self.line = self
            .line
            .saturating_add(count_lines(data.get(self.pos..end).unwrap_or_default()));
        self.pos = end;
    }

    /// Reads the next token. A token comes out empty only at the end of the data.
    #[inline]
    pub fn scan(
        &mut self,
        data: &[u8],
        breaks: &Breaks,
        case: Case,
        comments: bool,
        buffer: &mut Vec<u8>,
    ) -> Scan {
        // nearly every token is a run of plain characters with a separator after it; whatever else there is, the full
        // reading begins anew
        let classes = &breaks.classes;
        let stop = if comments {
            BREAK | LINE | QUOTE | MARK
        } else {
            BREAK | LINE | QUOTE
        };
        let mut pos = self.pos;
        let mut line = self.line;
        while let Some(&byte) = data.get(pos)
            && classes[usize::from(byte)] & BREAK != 0
        {
            line = line.saturating_add(u32::from(byte == b'\n'));
            pos += 1;
        }
        let start = pos;
        let mut seen = 0;
        while let Some(&byte) = data.get(pos) {
            let class = classes[usize::from(byte)];
            if class & stop != 0 {
                if class & BREAK == 0 {
                    break;
                }
                *self = Cursor {
                    pos: pos + 1,
                    line: line.saturating_add(u32::from(byte == b'\n')),
                    begin: start,
                    begin_line: line,
                };
                let mut piece = Piece::Source { start, end: pos };
                if case == Case::Lower && seen & UPPER != 0 {
                    buffer.clear();
                    buffer.extend_from_slice(&data[start..pos]);
                    buffer.make_ascii_lowercase();
                    piece = Piece::Buffer;
                }
                let (high, parameter) = (seen & HIGH != 0, seen & PARAMETER != 0);
                return Scan {
                    piece,
                    end: End::Break,
                    high,
                    parameter,
                    quoted: false,
                };
            }
            seen |= class;
            pos += 1;
        }
        self.scan_all(data, breaks, case, comments, buffer)
    }

    fn scan_all(
        &mut self,
        data: &[u8],
        breaks: &Breaks,
        case: Case,
        comments: bool,
        buffer: &mut Vec<u8>,
    ) -> Scan {
        let classes = &breaks.classes;
        let stop = if comments {
            BREAK | LINE | QUOTE | MARK
        } else {
            BREAK | LINE | QUOTE
        };
        let lower = case == Case::Lower;
        let mut pos = self.pos;
        let mut line = self.line;
        // the token is data[start..end] until something has to be left out of it, then it is in the buffer
        let (mut start, mut end) = (pos, pos);
        let mut buffered = false;
        let mut seen = 0;
        let mut quoted = false;

        let ended_by = loop {
            if if buffered { buffer.is_empty() } else { start == end } {
                while let Some(&byte) = data.get(pos)
                    && classes[usize::from(byte)] & BREAK != 0
                {
                    line = line.saturating_add(u32::from(byte == b'\n'));
                    pos += 1;
                }
                if pos < data.len() {
                    self.begin = pos;
                    self.begin_line = line;
                }
                (start, end, buffered, seen, quoted) = (pos, pos, false, 0, false);
            }

            // the run of characters which only have to be added
            let run = pos;
            let mut special = None;
            for &byte in data.get(pos..).unwrap_or_default() {
                let class = classes[usize::from(byte)];
                if class & stop != 0 {
                    special = Some((byte, class));
                    break;
                }
                seen |= class;
                pos += 1;
            }
            if buffered {
                let old = buffer.len();
                buffer.extend_from_slice(&data[run..pos]);
                if lower {
                    buffer[old..].make_ascii_lowercase();
                }
            } else {
                end = pos;
            }

            let Some((byte, class)) = special else {
                break End::Data;
            };
            pos += 1;
            line = line.saturating_add(u32::from(byte == b'\n'));
            if class & BREAK != 0 {
                break End::Break;
            }

            if class & QUOTE != 0 {
                if !buffered {
                    buffer.clear();
                    buffer.extend_from_slice(&data[start..end]);
                    if lower {
                        buffer.make_ascii_lowercase();
                    }
                    buffered = true;
                }
                quoted = true;
                let opened = line;
                // a backslash takes the next character as it is, and is left out itself
                let mut escaped = false;
                let mut closed = false;
                for &byte in data.get(pos..).unwrap_or_default() {
                    pos += 1;
                    if escaped {
                        escaped = false;
                    } else if byte == b'\\' {
                        escaped = true;
                        continue;
                    } else if byte == b'"' {
                        closed = true;
                        break;
                    }
                    line = line.saturating_add(u32::from(byte == b'\n'));
                    seen |= classes[usize::from(byte)] & (HIGH | PARAMETER);
                    buffer.push(byte);
                }
                if !closed {
                    break End::OpenQuote { line: opened };
                }
                continue;
            }

            if buffered {
                buffer.push(byte);
            } else {
                end = pos;
            }
            if comments && class & MARK != 0 {
                let token = if buffered {
                    buffer.as_slice()
                } else {
                    &data[start..end]
                };
                let block = token.ends_with(b"/*");
                if !block && !token.ends_with(b"//") {
                    continue;
                }
                // the mark can be put together from what was in quotes and what follows, as in the original
                if buffered {
                    buffer.truncate(buffer.len() - 2);
                } else {
                    end -= 2;
                }
                let opened = line;
                let rest = data.get(pos..).unwrap_or_default();
                let length = if block {
                    block_end(rest)
                } else {
                    rest.iter().position(|&byte| byte == b'\n').map(|at| at + 1)
                };
                let comment = &rest[..length.unwrap_or(rest.len())];
                pos += comment.len();
                line = line.saturating_add(count_lines(comment));
                if length.is_none() {
                    break End::OpenComment { line: opened, block };
                }
                // a comment ends the token it touches
                if if buffered { !buffer.is_empty() } else { start < end } {
                    break End::Comment;
                }
            }
        };

        self.pos = pos;
        self.line = line;
        let piece = if buffered {
            if buffer.is_empty() {
                Piece::Nothing
            } else {
                Piece::Buffer
            }
        } else if start == end {
            Piece::Nothing
        } else if lower && seen & UPPER != 0 {
            buffer.clear();
            buffer.extend_from_slice(&data[start..end]);
            buffer.make_ascii_lowercase();
            Piece::Buffer
        } else {
            Piece::Source { start, end }
        };
        Scan {
            piece,
            end: ended_by,
            high: seen & HIGH != 0,
            parameter: seen & PARAMETER != 0,
            quoted,
        }
    }
}

#[cfg(test)]
#[path = "scan_tests.rs"]
mod tests;
