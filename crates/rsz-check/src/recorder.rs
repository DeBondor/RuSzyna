// SPDX-License-Identifier: MPL-2.0
//! Remembers which files a parser opened, to tell afterwards in which line a name stands: what the parsers give doesn't
//! say where each name was.

use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex};

use rsz_text::{FileBytes, Files, Location, decode};
use rsz_vfs::Vfs;

use crate::report::lock;

/// Files longer than that aren't searched.
const LONGEST: usize = 8 << 20;

/// The files of the game, which remembers those it was asked for.
pub(crate) struct Recorder<'v> {
    vfs: &'v Vfs,
    opened: Mutex<Vec<(Arc<str>, FileBytes)>>,
    texts: Mutex<BTreeMap<Arc<str>, Arc<str>>>,
}

impl Files for Recorder<'_> {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        let bytes = Files::open(self.vfs, path)?;
        let mut opened = lock(&self.opened);
        if !opened.iter().any(|(known, _)| **known == *path) {
            opened.push((path.into(), bytes.clone()));
        }
        Ok(bytes)
    }
}

fn is_part_of_name(letter: Option<char>) -> bool {
    letter.is_some_and(|letter| letter.is_alphanumeric() || letter == '_')
}

/// How well a line fits a name which is looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    /// The name is a part of another one.
    Part,
    /// It is a key, as in `horn: horn.wav`.
    Key,
    /// It is a word of its own.
    Word,
}

/// Where the name fits the text best, and the line, from 1.
fn line_of(text: &str, name: &str) -> Option<(Fit, u32)> {
    let mut best: Option<(Fit, usize)> = None;
    for (at, _) in text.match_indices(name) {
        let after = text[at + name.len()..].chars().next();
        let fit = if is_part_of_name(text[..at].chars().next_back()) || is_part_of_name(after) {
            Fit::Part
        } else if after == Some(':') {
            Fit::Key
        } else {
            Fit::Word
        };
        if best.is_none_or(|(known, _)| fit > known) {
            best = Some((fit, at));
        }
        if fit == Fit::Word {
            break;
        }
    }
    let (fit, at) = best?;
    let line = 1 + text[..at].bytes().filter(|byte| *byte == b'\n').count();
    Some((fit, u32::try_from(line).unwrap_or(u32::MAX)))
}

impl<'v> Recorder<'v> {
    pub fn new(vfs: &'v Vfs) -> Self {
        Self {
            vfs,
            opened: Mutex::default(),
            texts: Mutex::default(),
        }
    }

    /// The paths of the files, as they were opened.
    pub fn opened(&self) -> Vec<Arc<str>> {
        lock(&self.opened).iter().map(|(path, _)| path.clone()).collect()
    }

    /// Any of the files has this text, given in lower case.
    pub fn has_text(&self, text: &str) -> bool {
        self.texts().iter().any(|(_, content)| content.contains(text))
    }

    fn texts(&self) -> Vec<(Arc<str>, Arc<str>)> {
        let opened = lock(&self.opened).clone();
        let mut texts = lock(&self.texts);
        opened
            .into_iter()
            .map(|(path, bytes)| {
                let text = texts.entry(path.clone()).or_insert_with(|| {
                    let bytes = bytes.as_slice();
                    let bytes = if bytes.len() > LONGEST { &[] } else { bytes };
                    decode(bytes).to_lowercase().replace('\\', "/").into()
                });
                (path, text.clone())
            })
            .collect()
    }

    /// The first line which has the name, else the first file which was opened. `None` when no file was.
    pub fn locate(&self, name: &str) -> Option<Location> {
        let name = name.to_lowercase().replace('\\', "/");
        let texts = self.texts();
        let mut best: Option<(Fit, Location)> = None;
        if !name.is_empty() {
            for (path, text) in &texts {
                if let Some((fit, line)) = line_of(text, &name)
                    && best.as_ref().is_none_or(|(known, _)| fit > *known)
                {
                    best = Some((fit, Location::new(path.clone(), line)));
                }
            }
        }
        let best = best.map(|(_, at)| at);
        best.or_else(|| texts.first().map(|(path, _)| Location::new(path.clone(), 0)))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::testing::Game;

    #[test]
    fn a_name_is_found_as_a_word_first() {
        let game = Game::new(&[
            ("a.mmd", "horn_low x\nhorn: 1\nHORN.wav\n"),
            ("b.inc", "sub\\bell\n"),
        ]);
        let vfs = game.vfs();
        let files = Recorder::new(&vfs);
        assert_eq!(files.locate("horn"), None);
        for file in ["a.mmd", "b.inc", "a.mmd"] {
            Files::open(&files, file).unwrap();
        }
        assert!(Files::open(&files, "c.inc").is_err());
        assert_eq!(files.opened().len(), 2);
        assert_eq!(files.locate("Horn"), Some(Location::new("a.mmd", 3)));
        assert_eq!(files.locate("rn_lo"), Some(Location::new("a.mmd", 1)));
        assert_eq!(files.locate("sub/bell"), Some(Location::new("b.inc", 1)));
        assert_eq!(files.locate("whistle"), Some(Location::new("a.mmd", 0)));
        assert!(files.has_text("bell") && !files.has_text("whistle"));
    }

    proptest! {
        #[test]
        fn any_text_can_be_searched(text in "\\PC{0,60}", name in "\\PC{1,4}") {
            let found = line_of(&text, &name);
            prop_assert_eq!(found.is_some(), text.contains(&name));
        }
    }
}
