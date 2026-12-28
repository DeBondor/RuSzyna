// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/parser.cpp, utilities/utilities.cpp
//! The reader: tokens of a file with the included files in place of their directives.

use std::fmt;
use std::io;
use std::sync::Arc;

use rsz_core::glam::DVec3;

use crate::diagnostics::{Diagnostic, Diagnostics, Location, Severity};
use crate::files::{FileBytes, Files};
use crate::message::{Message, Phrase};
use crate::scan::{Breaks, Case, Cursor, Piece};
use crate::value::{FromToken, Parsed};

mod frames;
mod include;
mod sets;

use frames::Frame;
use include::FileCache;
pub use include::{Include, IncludeAction, MAX_INCLUDED_BYTES};
pub use sets::RandomSource;

/// A token and where it was read.
#[derive(Clone, Copy, Debug)]
pub struct Token<'t> {
    /// The text, without the quotes it may have been in. Never empty.
    pub text: &'t str,
    /// The name of the file it is in, its folder included.
    pub file: &'t Arc<str>,
    /// The line it begins in, counted from 1.
    pub line: u32,
}

impl Token<'_> {
    /// The place of the token, to be kept for later messages.
    pub fn location(&self) -> Location {
        Location {
            file: Arc::clone(self.file),
            line: self.line,
        }
    }
}

impl fmt::Display for Token<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.text)
    }
}

/// A use of a template: an `.inc` file included from a file which isn't one. All that comes from it, the templates it
/// includes itself too, belongs together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Template<'t> {
    /// Different for every use, counted from 1 in the order the reader meets them.
    pub number: u32,
    /// The name of the file, its folder included.
    pub file: &'t str,
}

/// Where something began, kept for a fault which shows only later. See [`Reader::place`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The file and the line.
    pub at: Location,
    /// The include directives which led to the file, the nearest first.
    pub included_from: Vec<Location>,
}

/// What follows the last token in the file being read, for those who take the text apart on their own.
#[derive(Clone, Debug)]
pub struct Rest {
    /// The bytes up to the end of the file.
    pub bytes: FileBytes,
    /// The name of the file.
    pub file: Arc<str>,
    /// The line the bytes begin in.
    pub line: u32,
    utf8: bool,
}

impl Rest {
    /// Cuts the text in two, to be read by two readers. The place has to be between two tokens, and outside of a comment.
    pub fn split_at(self, offset: usize) -> (Rest, Rest) {
        let (length, mut cursor) = (self.bytes.len(), Cursor::new(0, self.line));
        cursor.skip(self.bytes.as_slice(), offset);
        let first = Rest {
            bytes: self.bytes.slice(0..offset),
            file: Arc::clone(&self.file),
            ..self
        };
        let second = Rest {
            bytes: self.bytes.slice(offset..length),
            line: cursor.line,
            ..self
        };
        (first, second)
    }
}

/// The token read last.
#[derive(Clone, Copy)]
struct Current {
    piece: Piece,
    /// The frame it was read from.
    level: usize,
    line: u32,
    /// It can still be put in lower case: it was read as written, and none of it was in quotes.
    cased: bool,
}

type IncludeHook<'a> = Box<dyn FnMut(&Include<'_>) -> IncludeAction + 'a>;

/// Reads a file, or a text, token by token.
///
/// - Tokens are separated by [`Breaks`]. Comments, `//` to the end of the line and `/* */`, are left out and end the token
///   they touch.
/// - Text in quotes is a part of the token it touches, with its separators and case. In it `\` takes the next character
///   as it is. Empty quotes give no token at all, as in the original, so the token after them is read in their place.
/// - `include file p1 p2 end` puts the tokens of the file in place of the directive. `(p1)`, `(p2)`... in the file become
///   the parameters, or `none` when there are fewer. A file included without any gets those of the file which includes it.
/// - Text is decoded to UTF-8 token by token, see [`decode`](crate::decode).
///
/// A fault never stops the reader: it goes to the [`Diagnostics`] and the reading goes on.
pub struct Reader<'a> {
    files: &'a dyn Files,
    diagnostics: &'a Diagnostics,
    random: Option<&'a mut dyn RandomSource>,
    hook: Option<IncludeHook<'a>>,
    random_includes: bool,
    expand_includes: bool,
    skip_comments: bool,
    /// The file the reader was made for, and those being included. Never empty.
    frames: Vec<Frame>,
    /// How many of the frames have parameters.
    with_parameters: usize,
    /// The number of the last template used by a file which isn't one.
    templates: u32,
    includes: u32,
    /// How many bytes the files still to be included may have together.
    bytes_left: u64,
    /// How many include directives are being read inside of each other.
    directives: usize,
    current: Current,
    /// The current token was put back.
    pending: bool,
    buffer: Vec<u8>,
    spare: Vec<u8>,
    cache: FileCache,
}

impl<'a> Reader<'a> {
    fn with_frame(files: &'a dyn Files, frame: Frame, diagnostics: &'a Diagnostics) -> Self {
        Self {
            files,
            diagnostics,
            random: None,
            hook: None,
            random_includes: false,
            expand_includes: true,
            skip_comments: true,
            templates: u32::from(frame.template),
            current: Current {
                piece: Piece::Nothing,
                level: 0,
                line: frame.cursor.line,
                cased: false,
            },
            frames: vec![frame],
            with_parameters: 0,
            includes: 0,
            bytes_left: MAX_INCLUDED_BYTES,
            directives: 0,
            pending: false,
            buffer: Vec::new(),
            spare: Vec::new(),
            cache: FileCache::default(),
        }
    }

    /// Opens the file `name` in the folder `root`, which is empty or ends with `/`. The files it includes, and those they
    /// include, are named from `root` as well, not from the folder of the file with the directive.
    pub fn open(
        files: &'a dyn Files,
        root: &str,
        name: &str,
        diagnostics: &'a Diagnostics,
    ) -> io::Result<Self> {
        let path = format!("{root}{name}").replace('\\', "/");
        let bytes = files.open(&path)?;
        Ok(Self::with_frame(
            files,
            Frame::new(root.into(), path.into(), bytes),
            diagnostics,
        ))
    }

    /// Reads a text made by the program. `name` stands for a file in the messages.
    pub fn from_text(
        files: &'a dyn Files,
        root: &str,
        name: &str,
        text: &str,
        diagnostics: &'a Diagnostics,
    ) -> Self {
        Self::with_frame(
            files,
            Frame::from_str(root.into(), name.into(), text),
            diagnostics,
        )
    }

    /// Reads a part of a file, as [`Reader::rest`] gives it, so that a large file can be split among threads.
    pub fn from_rest(files: &'a dyn Files, root: &str, rest: Rest, diagnostics: &'a Diagnostics) -> Self {
        let mut frame = Frame::new(root.into(), rest.file, rest.bytes);
        frame.cursor.line = rest.line;
        frame.utf8 |= rest.utf8;
        Self::with_frame(files, frame, diagnostics)
    }

    /// Makes the random choices with the source. Without one the first name of a set is always taken.
    pub fn with_random(mut self, random: &'a mut dyn RandomSource) -> Self {
        self.random = Some(random);
        self
    }

    /// Lets an include name a set of files in brackets to pick one of, as the `.mmd` files do: `include [ a.inc b.inc ] end`.
    pub fn with_random_includes(mut self) -> Self {
        self.random_includes = true;
        self
    }

    /// Gives the file parameters, as if it were included with them.
    pub fn with_parameters(mut self, parameters: Vec<String>) -> Self {
        if let Some(frame) = self.frames.first_mut() {
            self.with_parameters += usize::from(!parameters.is_empty());
            self.with_parameters -= usize::from(!frame.parameters.is_empty());
            frame.parameters = parameters;
        }
        self
    }

    /// Asks about every include directive before its file is opened, those of the included files too.
    pub fn on_include(mut self, hook: impl FnMut(&Include<'_>) -> IncludeAction + 'a) -> Self {
        self.hook = Some(Box::new(hook));
        self
    }

    /// Gives the include directives as tokens instead of following them.
    pub fn keep_includes(mut self) -> Self {
        self.expand_includes = false;
        self
    }

    /// Takes comments for a part of the text.
    pub fn keep_comments(mut self) -> Self {
        self.skip_comments = false;
        self
    }

    /// The next token, in lower case. `None` at the end of the text.
    #[inline]
    pub fn token(&mut self) -> Option<Token<'_>> {
        self.token_with(&Breaks::WORDS, Case::Lower)
    }

    /// The next token as it is written.
    #[inline]
    pub fn token_cased(&mut self) -> Option<Token<'_>> {
        self.token_with(&Breaks::WORDS, Case::Kept)
    }

    /// The next line which isn't empty, as it is written and without the comments. A line which begins with `include` is the
    /// directive.
    pub fn line(&mut self) -> Option<Token<'_>> {
        self.token_with(&Breaks::LINES, Case::Kept)
    }

    /// The next token, separated and cased as asked.
    #[inline]
    pub fn token_with(&mut self, breaks: &Breaks, case: Case) -> Option<Token<'_>> {
        self.advance(breaks, case);
        self.current_token()
    }

    /// The next token in lower case, without taking it. If its case may matter to the next read, use
    /// [`Reader::token_cased`] and [`Reader::put_back`].
    pub fn peek(&mut self) -> Option<Token<'_>> {
        self.advance(&Breaks::WORDS, Case::Lower);
        self.put_back();
        self.current_token()
    }

    /// Puts the last token back, so that the next read gives it again: in lower case if it asks for that, but otherwise with the
    /// separators it was read with.
    pub fn put_back(&mut self) {
        self.pending = self.current.piece != Piece::Nothing;
    }

    /// The next token as a value. `what` names it for the message: "the range of the lamp".
    ///
    /// `None` if the text has ended or the token is something else; it is reported and the token is taken, so the caller
    /// puts its default there and goes on, as the original does. A token which only begins with the value gives the value and
    /// a warning.
    pub fn read<T: FromToken>(&mut self, what: &str) -> Option<T> {
        self.read_with(&Breaks::WORDS, what)
    }

    /// The same with other separators.
    pub fn read_with<T: FromToken>(&mut self, breaks: &Breaks, what: &str) -> Option<T> {
        let Some(token) = self.token_with(breaks, Case::Lower) else {
            self.report_end(T::EXPECTED, what);
            return None;
        };
        match T::from_token(token.text) {
            Parsed::Exact(value) => Some(value),
            Parsed::Loose(value) => {
                let found = shown(token.text);
                let english = "expected {expected} for {what}, only a part of \"{found}\" is one";
                let message = Message::new("text.partly", english)
                    .with("expected", T::EXPECTED)
                    .with("what", what)
                    .with("found", found);
                self.tell(Severity::Warning, message);
                Some(value)
            }
            Parsed::Bad => {
                let found = shown(token.text);
                let english = "expected {expected} for {what}, found \"{found}\"";
                let message = Message::new("text.not-a-value", english)
                    .with("expected", T::EXPECTED)
                    .with("what", what)
                    .with("found", found);
                // the original takes a 0 there without a word
                self.tell(Severity::Warning, message);
                None
            }
        }
    }

    /// Three numbers, which commas and square brackets may separate too. All three tokens are taken even if one is wrong. The
    /// bracket after them, if there is one, is left as in the original.
    pub fn vec3(&mut self, what: &str) -> Option<DVec3> {
        let [x, y, z] = [(); 3].map(|()| self.read_with::<f64>(&Breaks::VECTORS, what));
        Some(DVec3::new(x?, y?, z?))
    }

    /// The next token as it is written, for names and texts. Reports the end of the text.
    pub fn text(&mut self, what: &str) -> Option<String> {
        let text = self.token_cased().map(|token| token.text.to_owned());
        if text.is_none() {
            self.report_end("text", what);
        }
        text
    }

    /// Reads the token which has to come now. Another one is taken and reported. Tells whether it was right.
    pub fn expect(&mut self, expected: &str) -> bool {
        match self
            .token()
            .map(|token| (token.text == expected, shown(token.text)))
        {
            Some((true, _)) => return true,
            Some((false, found)) => {
                let message = Message::new("text.other-word", "expected \"{expected}\", found \"{found}\"")
                    .with("expected", expected)
                    .with("found", found);
                self.tell(Severity::Error, message);
            }
            None => {
                let english = "expected \"{expected}\", but the text ends here";
                let message = Message::new("text.ends-for-word", english).with("expected", expected);
                self.tell(Severity::Error, message);
            }
        }
        false
    }

    /// Passes over everything up to the token `mark`, and over it. If the text ends first, that is reported at the place the
    /// skipping began, and the answer is false.
    pub fn skip_until(&mut self, mark: &str) -> bool {
        let start = self.place();
        while self.advance(&Breaks::WORDS, Case::Lower) {
            if self.current_bytes() == mark.as_bytes() {
                return true;
            }
        }
        let english = "the text ends before the \"{mark}\" which belongs here";
        self.tell_at(
            &start,
            Severity::Error,
            Message::new("text.ends-before", english).with("mark", mark),
        );
        false
    }

    /// Puts a text in front of what is still to be read. Of several, the one given last is read first. `name` stands for a
    /// file in the messages, and the files it includes are named from `root`. A token which was put back comes before it.
    pub fn insert_text(&mut self, root: &str, name: &str, text: &str) {
        let mut frame = Frame::from_str(root.into(), name.into(), text);
        frame.included_at = Some(self.location());
        self.frames.push(frame);
    }

    /// The bytes which follow the last token in its file, for a reader which takes entries of a known kind straight from the
    /// text. `None` where the tokens are not what the text says: a token was put back, there are parameters to put in, or the
    /// comments are kept. Decoding, quotes, comments and includes are up to the caller.
    pub fn rest(&self) -> Option<Rest> {
        let frame = self.frames.last()?;
        if self.pending || self.with_parameters > 0 || !self.skip_comments {
            return None;
        }
        let bytes = frame.bytes.slice(frame.cursor.pos..frame.bytes.len());
        if bytes.is_empty() {
            return None;
        }
        Some(Rest {
            bytes,
            file: Arc::clone(&frame.name),
            line: frame.cursor.line,
            utf8: frame.utf8,
        })
    }

    /// Passes over that many bytes of what [`Reader::rest`] gives.
    pub fn skip_bytes(&mut self, count: usize) {
        if let Some(frame) = self.frames.last_mut() {
            frame.cursor.skip(frame.bytes.as_slice(), count);
        }
    }

    /// Where the last token was read, or where the text ended.
    pub fn location(&self) -> Location {
        Location {
            file: Arc::clone(&self.current_frame().name),
            line: self.current.line,
        }
    }

    /// How many files deep the last token was: 0 in the file the reader was made for, 1 in one it includes.
    pub fn depth(&self) -> usize {
        self.current.level
    }

    /// The use of a template the last token comes from.
    pub fn template(&self) -> Option<Template<'_>> {
        let frame = self
            .frames
            .iter()
            .take(self.current.level + 1)
            .find(|frame| frame.template)?;
        Some(Template {
            number: self.templates,
            file: &frame.name,
        })
    }

    /// How much was read, from 0 to 1, by the bytes of the files.
    pub fn progress(&self) -> f64 {
        self.frames
            .iter()
            .fold(0.0, |done, frame| done + (1.0 - done) * frame.progress())
    }

    /// Where the faults go.
    pub fn diagnostics(&self) -> &'a Diagnostics {
        self.diagnostics
    }

    /// The place of the last token along with the includes which led there, for a fault which may show later.
    pub fn place(&self) -> Place {
        self.place_of(self.current.level, self.current.line)
    }

    fn place_of(&self, level: usize, line: u32) -> Place {
        let frames = self.frames.get(..=level).unwrap_or(&self.frames);
        let file = frames
            .last()
            .map_or_else(|| "".into(), |frame| Arc::clone(&frame.name));
        let includes = frames.iter().rev();
        Place {
            at: Location { file, line },
            included_from: includes.filter_map(|frame| frame.included_at.clone()).collect(),
        }
    }

    /// Reports a fault at the last token, along with the includes which led there.
    pub fn report(&self, severity: Severity, message: impl Into<String>) {
        self.report_at(&self.place(), severity, message);
    }

    /// Reports a fault at a place met before.
    pub fn report_at(&self, place: &Place, severity: Severity, message: impl Into<String>) {
        self.push(place.clone(), severity, message.into(), None);
    }

    /// Reports a fault at the last token by a message which can be shown in other languages.
    pub fn tell(&self, severity: Severity, message: Message) {
        self.tell_at(&self.place(), severity, message);
    }

    /// The same at a place met before.
    pub fn tell_at(&self, place: &Place, severity: Severity, message: Message) {
        let text = message.to_string();
        self.push(place.clone(), severity, text, Some(message.into_phrase()));
    }

    fn tell_line(&self, level: usize, line: u32, severity: Severity, message: Message) {
        self.tell_at(&self.place_of(level, line), severity, message);
    }

    fn push(&self, place: Place, severity: Severity, message: String, phrase: Option<Phrase>) {
        self.diagnostics.push(Diagnostic {
            severity,
            at: place.at,
            message,
            phrase,
            included_from: place.included_from,
            count: 1,
        });
    }

    fn report_end(&self, expected: &str, what: &str) {
        let english = "expected {expected} for {what}, but the text ends here";
        let message = Message::new("text.ends-for-value", english)
            .with("expected", expected)
            .with("what", what);
        self.tell(Severity::Error, message);
    }

    fn current_frame(&self) -> &Frame {
        &self.frames[self.current.level]
    }

    fn current_bytes(&self) -> &[u8] {
        match self.current.piece {
            Piece::Nothing => &[],
            Piece::Source { start, end } => self
                .current_frame()
                .bytes
                .as_slice()
                .get(start..end)
                .unwrap_or_default(),
            Piece::Buffer => &self.buffer,
        }
    }

    fn current_text(&self) -> &str {
        // what isn't UTF-8 was decoded into the buffer
        std::str::from_utf8(self.current_bytes()).unwrap_or_default()
    }

    #[inline]
    fn current_token(&self) -> Option<Token<'_>> {
        if self.current.piece == Piece::Nothing {
            return None;
        }
        Some(Token {
            text: self.current_text(),
            file: &self.current_frame().name,
            line: self.current.line,
        })
    }

    /// Makes the next token the current one; false at the end.
    #[inline]
    fn advance(&mut self, breaks: &Breaks, case: Case) -> bool {
        if self.pending {
            self.pending = false;
            if case == Case::Lower && self.current.cased {
                self.current.cased = false;
                let lower = self.current_bytes().to_ascii_lowercase();
                if self.current.piece != Piece::Nothing {
                    self.buffer = lower;
                    self.current.piece = Piece::Buffer;
                }
            }
            return self.current.piece != Piece::Nothing;
        }
        self.read_token(0, breaks, case)
    }
}

/// The text cut to what is fit for a message.
fn shown(text: &str) -> String {
    let mut shown: String = text
        .chars()
        .take(80)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if shown.len() < text.len() {
        shown.push_str("...");
    }
    shown
}
