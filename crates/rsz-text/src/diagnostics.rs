// SPDX-License-Identifier: MPL-2.0
//! Faults found in the content, and where they are collected.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::message::{Message, Phrase};

/// How bad a fault is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    /// Nothing is wrong, but the author of the file may want to know.
    Info,
    /// The file says something odd; it was read the way the original reads it.
    Warning,
    /// Something is missing or left out because of the fault.
    Error,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Error => "error",
        })
    }
}

/// A line of a file.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Location {
    /// The name of the file as the reader opened it, its folder included.
    pub file: Arc<str>,
    /// Counted from 1. 0 stands for the file as a whole.
    pub line: u32,
}

impl Location {
    /// The line of the file.
    pub fn new(file: impl Into<Arc<str>>, line: u32) -> Self {
        Self {
            file: file.into(),
            line,
        }
    }
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line == 0 {
            f.write_str(&self.file)
        } else {
            write!(f, "{}:{}", self.file, self.line)
        }
    }
}

/// A fault of the content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// How bad it is.
    pub severity: Severity,
    /// The file and the line it is in.
    pub at: Location,
    /// What was found and what was expected, in English.
    pub message: String,
    /// What the message was made of, for those who show it in another language. Not every parser tells.
    pub phrase: Option<Phrase>,
    /// The include directives which led to the file, the nearest first. Those of the first occurrence, if there are more.
    pub included_from: Vec<Location>,
    /// How many times the same was reported: a fault of a template shows wherever the template is used.
    pub count: u32,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}: {}", self.at, self.severity, self.message)?;
        if let Some(from) = self.included_from.last() {
            write!(f, " (included from {from})")?;
        }
        if self.count > 1 {
            write!(f, " [{} times]", self.count)?;
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
struct Collected {
    list: Vec<Diagnostic>,
    // the place in the list, by the hash of severity, location and message
    known: HashMap<u64, usize>,
    left_out: u64,
    errors: u64,
}

/// Collects the faults the parsers find. It is shared by reference, by threads too, so a parser can report while it
/// still holds what it has read. The same fault reported again is only counted.
#[derive(Debug, Default)]
pub struct Diagnostics {
    collected: Mutex<Collected>,
}

impl Diagnostics {
    /// How many different faults are kept; what comes after is only counted, see [`Diagnostics::left_out`].
    pub const LIMIT: usize = 20_000;

    fn lock(&self) -> MutexGuard<'_, Collected> {
        // the data is whole even if a thread panicked with the lock held
        self.collected.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reports a fault at a line of a file.
    pub fn report(&self, severity: Severity, at: Location, message: impl Into<String>) {
        self.push(Diagnostic {
            severity,
            at,
            message: message.into(),
            phrase: None,
            included_from: Vec::new(),
            count: 1,
        });
    }

    /// The same with a message which can be shown in other languages.
    pub fn tell(&self, severity: Severity, at: Location, message: Message) {
        self.push(Diagnostic {
            severity,
            at,
            message: message.to_string(),
            phrase: Some(message.into_phrase()),
            included_from: Vec::new(),
            count: 1,
        });
    }

    /// Adds a finished diagnostic.
    pub fn push(&self, diagnostic: Diagnostic) {
        let mut hasher = DefaultHasher::new();
        (diagnostic.severity, &diagnostic.at, &diagnostic.message).hash(&mut hasher);
        let hash = hasher.finish();
        let mut collected = self.lock();
        if diagnostic.severity == Severity::Error {
            collected.errors += u64::from(diagnostic.count);
        }
        if let Some(&index) = collected.known.get(&hash)
            && let Some(known) = collected.list.get_mut(index)
        {
            known.count = known.count.saturating_add(diagnostic.count);
        } else if collected.list.len() < Self::LIMIT {
            let index = collected.list.len();
            collected.known.insert(hash, index);
            collected.list.push(diagnostic);
        } else {
            collected.left_out += u64::from(diagnostic.count);
        }
    }

    /// Moves everything another collector has to this one, for work split among threads whose results must come in a
    /// fixed order.
    pub fn merge(&self, other: &Diagnostics) {
        let other = std::mem::take(&mut *other.lock());
        for diagnostic in other.list {
            self.push(diagnostic);
        }
        self.lock().left_out += other.left_out;
    }

    /// Copies of the faults, in the order they were first reported in.
    pub fn list(&self) -> Vec<Diagnostic> {
        self.lock().list.clone()
    }

    /// Takes the faults out and leaves the collector empty.
    pub fn take(&self) -> Vec<Diagnostic> {
        std::mem::take(&mut *self.lock()).list
    }

    /// How many different faults there are.
    pub fn len(&self) -> usize {
        self.lock().list.len()
    }

    /// Nothing was reported.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Something of [`Severity::Error`] was reported.
    pub fn has_errors(&self) -> bool {
        self.lock().errors > 0
    }

    /// How many reports came after the list was full.
    pub fn left_out(&self) -> u64 {
        self.lock().left_out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_faults_are_counted_not_listed() {
        let diagnostics = Diagnostics::default();
        assert!(diagnostics.is_empty() && !diagnostics.has_errors());
        for _ in 0..3 {
            diagnostics.report(Severity::Warning, Location::new("a.inc", 4), "odd");
        }
        assert!(!diagnostics.has_errors());
        diagnostics.report(Severity::Error, Location::new("a.inc", 4), "odd");
        diagnostics.report(Severity::Warning, Location::new("a.inc", 0), "odd");
        let shown: Vec<String> = diagnostics.list().iter().map(ToString::to_string).collect();
        assert_eq!(
            shown,
            [
                "a.inc:4: warning: odd [3 times]",
                "a.inc:4: error: odd",
                "a.inc: warning: odd"
            ]
        );
        assert!(diagnostics.has_errors());
        let last = Message::new("t.odd", "{what}").with("what", "odd");
        diagnostics.tell(Severity::Info, Location::new("a.inc", 4), last.clone());
        let list = diagnostics.list();
        assert_eq!(list[3].message, "odd");
        assert_eq!(list[3].phrase.as_ref(), Some(last.phrase()));
        assert_eq!(list[0].phrase, None);
        assert_eq!(diagnostics.take().len(), 4);
        assert!(diagnostics.is_empty() && !diagnostics.has_errors());
    }

    #[test]
    fn list_does_not_grow_without_end() {
        let diagnostics = Diagnostics::default();
        for line in 0..Diagnostics::LIMIT as u32 + 5 {
            diagnostics.report(Severity::Info, Location::new("f", line), "x");
        }
        assert_eq!(
            (diagnostics.len(), diagnostics.left_out()),
            (Diagnostics::LIMIT, 5)
        );
    }

    #[test]
    fn merging_keeps_order_and_counts() {
        let (all, part) = (Diagnostics::default(), Diagnostics::default());
        all.report(Severity::Info, Location::new("f", 1), "x");
        part.report(Severity::Error, Location::new("f", 2), "y");
        part.report(Severity::Info, Location::new("f", 1), "x");
        all.merge(&part);
        let list = all.list();
        assert_eq!(
            list.iter().map(|d| (d.at.line, d.count)).collect::<Vec<_>>(),
            [(1, 2), (2, 1)]
        );
        assert!(all.has_errors());
    }
}
