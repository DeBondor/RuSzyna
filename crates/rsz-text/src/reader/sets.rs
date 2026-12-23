// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/utilities.cpp
//! Sets of names in brackets, and the random choice of one of them.

use super::Reader;
use crate::diagnostics::Severity;
use crate::message::Message;
use crate::scan::{Breaks, Case};

/// How many names a set in brackets may have.
const MAX_SET: usize = 10_000;
/// How deep sets in brackets may be nested.
const MAX_SET_DEPTH: usize = 16;

/// Makes the random choices. [`rsz_core::Rng`] is one, seeded for the session.
pub trait RandomSource {
    /// A number from 0 to `count - 1`, each as likely as the others. `count` is at least 2.
    fn below(&mut self, count: usize) -> usize;
}

impl RandomSource for rsz_core::Rng {
    fn below(&mut self, count: usize) -> usize {
        ((u128::from(self.next_u64()) * count as u128) >> 64) as usize
    }
}

impl Reader<'_> {
    /// One name, or several in square brackets which stand apart from them: `[ a b c ]`. In lower case and with `/`
    /// between the folders. A set inside of the set gives one of its names.
    pub fn names(&mut self, breaks: &Breaks) -> Vec<String> {
        match self.name(0, breaks) {
            None => Vec::new(),
            Some(name) if name == "[" => self.set(0, breaks, 0),
            Some(name) => vec![name],
        }
    }

    /// Like [`Reader::names`], but picks one of them at random. `None` if there is nothing to pick from.
    pub fn pick_name(&mut self, breaks: &Breaks) -> Option<String> {
        self.pick_at(0, breaks)
    }

    pub(super) fn pick_at(&mut self, base: usize, breaks: &Breaks) -> Option<String> {
        match self.name(base, breaks)? {
            name if name == "[" => {
                let set = self.set(base, breaks, 0);
                self.pick(set)
            }
            name => Some(name),
        }
    }

    fn name(&mut self, base: usize, breaks: &Breaks) -> Option<String> {
        let found = if base == 0 {
            self.advance(breaks, Case::Lower)
        } else {
            self.read_token(base, breaks, Case::Lower)
        };
        found.then(|| self.current_text().replace('\\', "/"))
    }

    fn pick(&mut self, mut set: Vec<String>) -> Option<String> {
        let index = match (&mut self.random, set.len()) {
            (Some(random), 2..) => random.below(set.len()),
            _ => 0,
        };
        (index < set.len()).then(|| set.swap_remove(index))
    }

    /// The names up to the closing bracket.
    fn set(&mut self, base: usize, breaks: &Breaks, depth: usize) -> Vec<String> {
        let start = self.place();
        let mut names = Vec::new();
        let mut left_out = false;
        loop {
            let name = match self.name(base, breaks) {
                None => {
                    let message = Message::new("text.set-open", "the set has no closing \"]\"");
                    self.tell_at(&start, Severity::Error, message);
                    break;
                }
                Some(name) if name == "]" => break,
                Some(name) if name == "[" && depth < MAX_SET_DEPTH => {
                    let inner = self.set(base, breaks, depth + 1);
                    // NOTE: an empty set inside of a set ended the outer one in the original, by mistake
                    match self.pick(inner) {
                        Some(name) => name,
                        None => continue,
                    }
                }
                Some(name) => name,
            };
            if names.len() < MAX_SET {
                names.push(name);
            } else if !left_out {
                left_out = true;
                let message = Message::new("text.set-too-long", "the set has more than {most} names")
                    .with("most", MAX_SET);
                self.tell(Severity::Error, message);
            }
        }
        names
    }
}
