// SPDX-License-Identifier: MPL-2.0
//! Entries as they lie in a cache: batches, each of which can be read on its own.

use std::collections::HashMap;
use std::sync::Arc;

use rsz_text::Location;
use serde::{Deserialize, Serialize};

use super::Line;
use crate::includes::Includes;
use crate::{Entry, Item};

/// The most steps of a way. The reader goes 64 files deep.
const MOST_STEPS: u32 = 256;
/// How many entries are packed together.
pub(super) const BATCH: usize = 4096;

/// What an entry has besides its item.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Head {
    at: Line,
    /// The number of its way, from 1; 0 for the main file.
    way: u32,
    template: Option<u32>,
    group: Option<u32>,
}

/// The names of the files and the ways to them, by their numbers.
#[derive(Default)]
pub(super) struct Numbers {
    pub files: Vec<String>,
    by_file: HashMap<Arc<str>, u32>,
    pub ways: Vec<(Line, u32)>,
    by_way: HashMap<(u32, u32, u32), u32>,
    /// The way numbered last, for the next entry has the same one as a rule.
    last: Option<(usize, Includes, u32)>,
}

impl Numbers {
    pub fn line(&mut self, at: &Location) -> Line {
        let file = match self.by_file.get(&at.file) {
            Some(file) => *file,
            None => {
                let file = self.files.len() as u32;
                self.files.push(at.file.to_string());
                self.by_file.insert(Arc::clone(&at.file), file);
                file
            }
        };
        Line { file, line: at.line }
    }

    pub fn way(&mut self, from: &Includes) -> u32 {
        if let Some((address, _, number)) = &self.last
            && *address == from.address()
        {
            return *number;
        }
        let steps: Vec<Location> = from.iter().cloned().collect();
        let mut before = 0;
        for at in steps.iter().rev() {
            let at = self.line(at);
            let next = self.ways.len() as u32 + 1;
            let number = *self.by_way.entry((at.file, at.line, before)).or_insert(next);
            if number == next {
                self.ways.push((at, before));
            }
            before = number;
        }
        // it is kept, so its address stays its own
        self.last = Some((from.address(), from.clone(), before));
        before
    }
}

/// The files and the ways of a cache, made ready for its entries.
#[derive(Clone, Default)]
pub(super) struct Places {
    files: Vec<Arc<str>>,
    ways: Vec<Includes>,
}

impl Places {
    /// `None` if a number is one of nothing.
    pub fn new(files: &[String], ways: &[(Line, u32)]) -> Option<Self> {
        let mut places = Self {
            files: files.iter().map(|file| file.as_str().into()).collect(),
            ways: Vec::with_capacity(ways.len()),
        };
        let mut lengths = Vec::with_capacity(ways.len());
        for (at, before) in ways {
            // only a way before this one, so they never go in a circle
            let index = (*before as usize).checked_sub(1);
            let length = index.map_or(Some(1), |index| Some(lengths.get(index)? + 1))?;
            if length > MOST_STEPS {
                return None;
            }
            lengths.push(length);
            let before = places.way(*before)?;
            let way = before.then(places.location(*at)?);
            places.ways.push(way);
        }
        Some(places)
    }

    pub fn location(&self, line: Line) -> Option<Location> {
        Some(Location {
            file: Arc::clone(self.files.get(line.file as usize)?),
            line: line.line,
        })
    }

    pub fn way(&self, number: u32) -> Option<Includes> {
        match number.checked_sub(1) {
            None => Some(Includes::default()),
            Some(index) => self.ways.get(index as usize).cloned(),
        }
    }
}

/// Packs a batch.
pub(super) fn write(entries: &[Entry], numbers: &mut Numbers) -> Result<Vec<u8>, postcard::Error> {
    let mut bytes = postcard::to_stdvec(&(entries.len() as u32))?;
    for entry in entries {
        let head = Head {
            at: numbers.line(&entry.at),
            way: numbers.way(&entry.from),
            template: entry.template,
            group: entry.group,
        };
        bytes = postcard::to_extend(&(head, &entry.item), bytes)?;
    }
    Ok(bytes)
}

/// Reads a batch.
pub(super) fn read(bytes: &[u8], places: &Places) -> Option<Vec<Entry>> {
    let (count, mut rest) = postcard::take_from_bytes::<u32>(bytes).ok()?;
    let mut entries = Vec::with_capacity((count as usize).min(BATCH));
    for _ in 0..count {
        let ((head, item), after) = postcard::take_from_bytes::<(Head, Item)>(rest).ok()?;
        rest = after;
        entries.push(Entry {
            at: places.location(head.at)?,
            from: places.way(head.way)?,
            template: head.template,
            group: head.group,
            item,
        });
    }
    rest.is_empty().then_some(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ways_have_numbers_and_come_back() {
        let at = |line| Location::new("a.scm", line);
        let first = Includes::default().then(at(1)).then(at(2));
        let second = Includes::default().then(at(1)).then(at(3));
        let mut numbers = Numbers::default();
        let found = [&first, &second, &Includes::default(), &first].map(|way| numbers.way(way));
        assert_eq!(found, [2, 3, 0, 2]);
        let places = Places::new(&numbers.files, &numbers.ways).unwrap();
        assert_eq!(places.way(3), Some(second));
        assert_eq!((places.way(0), places.way(4)), (Some(Includes::default()), None));
    }

    #[test]
    fn ways_which_can_not_be_are_refused() {
        let files = ["a".to_owned()];
        let line = Line { file: 0, line: 1 };
        // one after itself, one in a file which isn't there, and one without end
        assert!(Places::new(&files, &[(line, 1)]).is_none());
        assert!(Places::new(&files, &[(Line { file: 1, line: 1 }, 0)]).is_none());
        let long: Vec<_> = (0..1_000_000).map(|before| (line, before)).collect();
        assert!(Places::new(&files, &long).is_none());
        assert!(Places::new(&files, &long[..200]).is_some());
    }
}
