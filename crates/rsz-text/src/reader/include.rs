// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/parser.cpp
//! The include directive.

use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use super::Reader;
use super::frames::{Frame, is_template};
use crate::diagnostics::{Location, Severity};
use crate::files::{FileBytes, Files};
use crate::message::Message;
use crate::scan::{Breaks, Case};

/// How deep files may include each other. The original has no limit and runs out of stack.
const MAX_DEPTH: usize = 64;
/// How many times a file may be open at once, being included by itself on the way.
const MAX_SAME: usize = 8;
/// How many files one reader includes, so that a few files including each other cannot keep it busy for ever.
const MAX_INCLUDES: u32 = 20_000_000;
/// How many bytes they have together, for the same reason: a large file may be included as often as a small one.
pub const MAX_INCLUDED_BYTES: u64 = 1 << 35;
/// How many directives may be read inside of each other: `include include include`...
const MAX_NESTED_DIRECTIVES: usize = 16;
const MAX_PARAMETERS: usize = 1000;
const MAX_PARAMETER_BYTES: usize = 1 << 16;
/// Templates are kept up to this size together: sceneries include the same few hundreds of thousands of times.
const CACHED_BYTES: usize = 1 << 27;
const CACHED_FILES: usize = 100_000;

/// An include directive which is about to be followed.
#[derive(Clone, Copy, Debug)]
pub struct Include<'i> {
    /// The path the file will be opened by: the folder of the reader and the name.
    pub path: &'i str,
    /// The name as the directive has it, with `/` between the folders.
    pub name: &'i str,
    /// The parameters, as they are written.
    pub parameters: &'i [String],
    /// Where the directive is.
    pub at: &'i Location,
}

impl Include<'_> {
    /// The file belongs to the overhead line, by the rule of the original: there is `tr/` or `tra/` somewhere in its name,
    /// so any folder whose name ends that way counts.
    pub fn is_traction(&self) -> bool {
        self.name.contains("tr/") || self.name.contains("tra/")
    }

    /// The file is terrain, by the rule of the original: there is `_ter.scm` in its name.
    pub fn is_terrain(&self) -> bool {
        self.name.contains("_ter.scm")
    }
}

/// What to do with an include directive.
#[derive(Clone, Debug)]
pub enum IncludeAction {
    /// Read the file in its place.
    Read,
    /// Leave it out, with its parameters.
    Skip,
    /// Read these bytes as if they were the file.
    Replace(FileBytes),
}

/// The templates opened before, and the files which could not be opened, with the reason.
#[derive(Default)]
pub(super) struct FileCache {
    files: HashMap<Arc<str>, Result<FileBytes, String>>,
    bytes: usize,
}

impl FileCache {
    fn open(&mut self, files: &dyn Files, path: &str) -> (Arc<str>, Result<FileBytes, String>) {
        if let Some((name, known)) = self.files.get_key_value(path) {
            return (Arc::clone(name), known.clone());
        }
        let name: Arc<str> = path.into();
        let opened = files.open(path).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => "there is no such file".to_owned(),
            _ => error.to_string(),
        });
        let size = opened.as_ref().map_or(0, FileBytes::len);
        if (opened.is_err() || is_template(path))
            && self.bytes + size <= CACHED_BYTES
            && self.files.len() < CACHED_FILES
        {
            self.bytes += size;
            self.files.insert(Arc::clone(&name), opened.clone());
        }
        (name, opened)
    }
}

impl Reader<'_> {
    /// Opens the file the include directive the current token starts names. False if the token is no directive. Otherwise the
    /// next token is to be read in its place, whether the file could be opened or not.
    #[inline]
    pub(super) fn follow_include(&mut self, level: usize, breaks: &Breaks, case: Case) -> bool {
        // no other letter can start the directive; most tokens are done with here
        let token = self.current_bytes();
        if token.first() != Some(&b'i') || !self.expand_includes || !token.starts_with(b"include") {
            return false;
        }
        let whole = token.len() == b"include".len();
        // NOTE: read line by line, every line which begins with these letters is taken for the directive, even "included",
        // as in the original
        if !whole && !breaks.are_lines() {
            return false;
        }
        if self.directives >= MAX_NESTED_DIRECTIVES {
            let english = "too many include directives inside of each other";
            self.tell(Severity::Error, Message::new("text.include-nested", english));
            return false;
        }
        self.directives += 1;
        self.read_directive(level, whole, case);
        self.directives -= 1;
        true
    }

    fn read_directive(&mut self, level: usize, whole: bool, case: Case) {
        let at = self.location();
        // the rest of the line, or of the file, holds the name and the parameters
        let base = if whole {
            level
        } else {
            let text = self
                .current_text()
                .get(b"include".len()..)
                .unwrap_or_default()
                .to_owned();
            let frame = &self.frames[level];
            let mut line = Frame::from_str(Arc::clone(&frame.root), Arc::clone(&at.file), &text);
            line.cursor.line = at.line;
            line.template = false;
            line.included_at = frame.included_at.clone();
            self.frames.push(line);
            self.frames.len() - 1
        };
        let name = if self.random_includes {
            self.pick_at(base, &Breaks::WORDS)
        } else {
            let found = self.read_token(base, &Breaks::WORDS, case);
            found.then(|| self.current_text().replace('\\', "/"))
        };
        let (parameters, ended) = self.read_parameters(level, base, &at);
        if !(ended || (!whole && self.has_end_on_next_line(level))) {
            // the file is read all the same, with whatever stood there as its parameters
            let message = Message::new("text.include-open", "the include has no \"end\"");
            self.tell_line(level, at.line, Severity::Warning, message);
        }
        // whatever was still open inside of the frame ends with the directive
        while self.frames.len() > level + 1 {
            self.pop_frame();
        }
        let Some(name) = name else {
            let message = Message::new("text.include-nameless", "the include names no file");
            self.tell_line(level, at.line, Severity::Error, message);
            return;
        };
        if let Err(reason) = self.open_include(level, &name, parameters, &at) {
            let message = Message::new("text.include-failed", "cannot include \"{name}\": {reason}")
                .with("name", &name)
                .with("reason", reason);
            self.tell_line(level, at.line, Severity::Error, message);
        }
    }

    /// Read line by line, a directive ends with its line, so an `end` on the next one closes it only for the eye. It stays in
    /// the text, as in the original.
    fn has_end_on_next_line(&self, level: usize) -> bool {
        let Some(frame) = self.frames.get(level) else {
            return false;
        };
        let rest = frame.bytes.as_slice().get(frame.cursor.pos..).unwrap_or_default();
        let next = rest.trim_ascii_start();
        next.strip_prefix(b"end").is_some_and(|after| {
            let line = after.split(|byte| matches!(byte, b'\n' | b'\r')).next();
            let line = line.unwrap_or_default().trim_ascii();
            line.is_empty() || line.starts_with(b"//")
        })
    }

    /// The tokens up to `end`, as they are written, and whether it came before the text ended.
    fn read_parameters(&mut self, level: usize, base: usize, at: &Location) -> (Vec<String>, bool) {
        let mut parameters = Vec::new();
        let mut bytes = 0;
        let mut left_out = false;
        loop {
            if !self.read_token(base, &Breaks::WORDS, Case::Kept) {
                return (parameters, false);
            }
            let parameter = self.current_text();
            if parameter == "end" {
                return (parameters, true);
            }
            bytes += parameter.len();
            if parameters.len() < MAX_PARAMETERS && bytes <= MAX_PARAMETER_BYTES {
                parameters.push(parameter.to_owned());
            } else if !left_out {
                left_out = true;
                let english = "the include has too many parameters, probably it lacks its \"end\"";
                let message = Message::new("text.include-too-long", english);
                self.tell_line(level, at.line, Severity::Error, message);
            }
        }
    }

    fn open_include(
        &mut self,
        level: usize,
        name: &str,
        parameters: Vec<String>,
        at: &Location,
    ) -> Result<(), String> {
        let root = Arc::clone(&self.frames[level].root);
        let path = format!("{root}{name}");
        let action = match &mut self.hook {
            Some(hook) => hook(&Include {
                path: &path,
                name,
                parameters: &parameters,
                at,
            }),
            None => IncludeAction::Read,
        };
        if matches!(action, IncludeAction::Skip) {
            return Ok(());
        }
        if self.frames.len() > MAX_DEPTH {
            return Err(format!("files include each other more than {MAX_DEPTH} deep"));
        }
        if self.frames.iter().filter(|frame| *frame.name == *path).count() >= MAX_SAME {
            return Err("the file includes itself".to_owned());
        }
        if self.includes >= MAX_INCLUDES {
            return Err(format!("more than {MAX_INCLUDES} files are included"));
        }
        self.includes += 1;
        let (path, bytes) = match action {
            IncludeAction::Replace(bytes) => (path.into(), bytes),
            _ => {
                let (path, opened) = self.cache.open(self.files, &path);
                (path, opened?)
            }
        };
        if bytes.is_empty() {
            return Ok(());
        }
        let left = self.bytes_left.checked_sub(bytes.len() as u64);
        self.bytes_left = left.ok_or_else(|| {
            format!("the included files have more than {MAX_INCLUDED_BYTES} bytes together")
        })?;
        let mut frame = Frame::new(root, path, bytes);
        frame.included_at = Some(at.clone());
        if frame.template && !self.frames.iter().any(|frame| frame.template) {
            self.templates = self.templates.saturating_add(1);
        }
        self.with_parameters += usize::from(!parameters.is_empty());
        frame.parameters = parameters;
        self.frames.push(frame);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{Diagnostics, MemoryFiles, Reader};

    #[test]
    fn the_included_files_have_a_limit_together() {
        let mut files = MemoryFiles::default();
        files.insert(
            "main",
            "include a end 1 include a end 2 include a end 3 include b end 4",
        );
        files.insert("a", format!("in{}", " ".repeat(98)));
        files.insert("b", "b");
        let diagnostics = Diagnostics::default();
        let mut reader = Reader::open(&files, "", "main", &diagnostics).unwrap();
        reader.bytes_left = 250;
        let mut found = Vec::new();
        while let Some(token) = reader.token() {
            found.push(token.text.to_owned());
        }
        assert_eq!(found.join(" "), "in 1 in 2 3 b 4");
        let faults: Vec<_> = diagnostics.list().iter().map(ToString::to_string).collect();
        assert_eq!(faults.len(), 1, "{faults:?}");
        assert!(faults[0].contains("bytes together"), "{faults:?}");
    }
}
