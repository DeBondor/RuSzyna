// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/parser.cpp, simulation/simulationstateserializer.cpp
//! What becomes of the files a scenery includes: some go to other threads, some are left out.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::sync::Arc;

use rsz_text::{Diagnostics, FileBytes, Include, IncludeAction, Location, MAX_INCLUDED_BYTES, Severity};

use super::{Give, Output, ReadPackage};
use crate::ground::TerrainFile;
use crate::place::Place;
use crate::scene::Options;
use crate::sources::Sources;
use crate::terrain::{Taken, Wish, add_ground};
use crate::world::Around;

/// The extension of the texts of terrain the `terrain` directive names, and of the binary files the original makes of them.
pub(super) const TERRAIN_TEXT: &str = ".txtf";
pub(super) const TERRAIN_BINARY: &str = ".btf";
/// A larger file is read in parts.
const LARGE: u64 = 4 * 1024 * 1024;

/// Where the reading is, for the includes met on the way.
#[derive(Default)]
pub(super) struct Position {
    /// The next word begins a statement, so a whole file of statements may come in its place.
    pub statement: Cell<bool>,
    pub around: Cell<Around>,
    /// The package read last.
    pub package: RefCell<Option<ReadPackage>>,
    /// The files being read, one inside of another, each with the place it is included at.
    files: RefCell<Vec<(String, Location)>>,
    /// An `.sbt` file gives the shapes, so those of the text are passed over.
    pub binary: Cell<bool>,
    /// That happened to one.
    pub skipped: Cell<bool>,
    /// A shape was read from the text.
    pub read: Cell<bool>,
}

impl Position {
    /// The includes which lead to the file of the directive, the nearest first.
    pub fn way_to(&self, include: &Include<'_>) -> Arc<[Location]> {
        self.enter(include.path, include.at);
        self.files
            .borrow()
            .iter()
            .rev()
            .map(|(_, at)| at.clone())
            .collect()
    }

    /// The file is read from here on, up to its end.
    pub fn enter(&self, path: &str, at: &Location) {
        let mut files = self.files.borrow_mut();
        let known = files.iter().rposition(|(path, _)| **path == *at.file);
        files.truncate(known.map_or(0, |index| index + 1));
        files.push((path.to_owned(), at.clone()));
    }

    /// Notes that a shape comes in the text, and tells whether it is to be passed over.
    pub fn pass_over_shape(&self) -> bool {
        let passed = self.binary.get();
        if passed { &self.skipped } else { &self.read }.set(true);
        passed
    }
}

/// Decides about the include directives.
pub(super) struct Includer<'a, 'v, 'd> {
    pub sources: &'a Sources<'a>,
    pub options: &'a Options,
    pub diagnostics: &'a Diagnostics,
    pub position: &'a Position,
    pub output: &'a RefCell<Output<'v, 'd>>,
    /// The files known to have more than shapes in them.
    pub mixed: HashSet<String>,
    /// How many bytes the files read here, and not by the reader, may still have together: as many as those the reader includes.
    pub bytes_left: u64,
}

impl Includer<'_, '_, '_> {
    /// The overhead line may be unwanted, the ground may come from another file, and files of terrain go to other threads.
    pub fn take(&mut self, include: &Include<'_>) -> IncludeAction {
        if !self.options.overhead_line && include.is_traction() {
            return IncludeAction::Skip;
        }
        if include.is_terrain() && self.position.binary.get() {
            self.position.skipped.set(true);
            return IncludeAction::Skip;
        }
        let included_from = self.position.way_to(include);
        let whole = self.position.statement.get()
            && include.parameters.is_empty()
            && !include.name.ends_with(".inc")
            && !self.mixed.contains(include.path);
        if !whole {
            return self.take_template(include).unwrap_or(IncludeAction::Read);
        }
        let wish = Wish {
            place: self.position.around.get().place,
            trackbeds: self.options.switch_trackbeds,
            included_from,
            wanted: self.options.geometry
                && self.options.shapes.takes(include.path)
                && !self.position.binary.get(),
        };
        if self.options.parallel
            && let Some(action) = self.take_large(include.path, &wish)
        {
            return action;
        }
        let bytes = match self.sources.files.open(include.path) {
            Ok(bytes) => bytes,
            // the reader says what is wrong with the file when it comes to it
            Err(_) => return self.take_binary(include, &wish).unwrap_or(IncludeAction::Read),
        };
        if self.options.parallel {
            let Ok(mut output) = self.output.try_borrow_mut() else {
                return IncludeAction::Read;
            };
            let output = &mut *output;
            if self.bytes_left < bytes.len() as u64 {
                self.fault(&wish, Severity::Error, too_much(include.path));
                return IncludeAction::Skip;
            }
            if output.terrain.take(include.path, &bytes, &wish) {
                self.bytes_left -= bytes.len() as u64;
                output
                    .terrain
                    .collect(false, &mut output.collector, &mut Give(output.visitor));
                self.position.pass_over_shape();
                return IncludeAction::Skip;
            }
            self.mixed.insert(include.path.to_owned());
        }
        IncludeAction::Replace(bytes)
    }

    /// Gives the text of a template without the shapes which were read at an earlier use of it.
    fn take_template(&mut self, include: &Include<'_>) -> Option<IncludeAction> {
        let is_inc = include
            .path
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("inc"));
        if !self.position.statement.get() || !is_inc {
            return None;
        }
        let mut output = self.output.try_borrow_mut().ok()?;
        let (text, size) = output
            .templates
            .take(self.sources.files, include.path, include.parameters)?;
        // the shapes take as much of the limit as if they had been read again
        self.bytes_left = self.bytes_left.checked_sub(size)?;
        Some(IncludeAction::Replace(text))
    }

    /// Reads a large file in parts. `None` leaves it to be read whole.
    fn take_large(&mut self, path: &str, wish: &Wish) -> Option<IncludeAction> {
        let mut file = self.sources.large?.open_large(path).ok()?;
        if file.size() < LARGE {
            return None;
        }
        let mut output = self.output.try_borrow_mut().ok()?;
        let output = &mut *output;
        let Some(left) = self.bytes_left.checked_sub(file.size()) else {
            self.fault(wish, Severity::Error, too_much(path));
            return Some(IncludeAction::Skip);
        };
        self.bytes_left = left;
        let (collector, mut give) = (&mut output.collector, Give(output.visitor));
        let taken = output
            .terrain
            .take_parts(path, &mut *file, wish, collector, &mut give);
        match taken {
            Ok(Taken::All) => {
                self.position.pass_over_shape();
                Some(IncludeAction::Skip)
            }
            Ok(Taken::Up(bytes)) => Some(IncludeAction::Replace(bytes)),
            Err(error) => {
                let message = format!("{path} can't be read to its end: {error}");
                self.fault(wish, Severity::Error, message);
                Some(IncludeAction::Skip)
            }
        }
    }

    /// Reads the binary file which stands for a text of terrain, where the text is gone.
    fn take_binary(&mut self, include: &Include<'_>, wish: &Wish) -> Option<IncludeAction> {
        let stem = include.path.strip_suffix(TERRAIN_TEXT)?;
        let path = format!("{stem}{TERRAIN_BINARY}");
        let mut file = match TerrainFile::open(self.sources.large?, &path) {
            Ok(file) => file,
            Err(crate::ground::GroundError::Read(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                return None;
            }
            Err(error) => {
                self.fault(wish, Severity::Error, format!("{path}: {error}"));
                return Some(IncludeAction::Skip);
            }
        };
        if wish.place != Place::default() {
            let message = format!("{path} can't be moved or turned, that takes the text it was made from");
            self.fault(wish, Severity::Error, message);
            return Some(IncludeAction::Skip);
        }
        let squares = file.squares().to_vec();
        let size = squares.iter().map(|square| u64::from(square.size())).sum();
        let Some(left) = self.bytes_left.checked_sub(size) else {
            self.fault(wish, Severity::Error, too_much(&path));
            return Some(IncludeAction::Skip);
        };
        self.bytes_left = left;
        self.position.pass_over_shape();
        for square in squares.iter().filter(|_| wish.wanted) {
            let mut output = self.output.try_borrow_mut().ok()?;
            let output = &mut *output;
            match file.read(square) {
                Ok(shapes) => {
                    let mut give = Give(output.visitor);
                    add_ground(&path, &shapes, &mut output.collector, &mut give);
                }
                Err(error) => self.fault(wish, Severity::Error, format!("{path}: {error}")),
            }
        }
        // what an editor keeps in the text besides
        match file.extra() {
            Ok(text) => Some(IncludeAction::Replace(FileBytes::new(text))),
            Err(error) => {
                self.fault(wish, Severity::Error, format!("{path}: {error}"));
                Some(IncludeAction::Skip)
            }
        }
    }

    fn fault(&self, wish: &Wish, severity: Severity, message: String) {
        let mut from = wish.included_from.iter().cloned();
        let Some(at) = from.next() else { return };
        self.diagnostics.push(rsz_text::Diagnostic {
            severity,
            at,
            message,
            phrase: None,
            included_from: from.collect(),
            count: 1,
        });
    }
}

fn too_much(path: &str) -> String {
    format!("{path} is left out, the files of terrain have more than {MAX_INCLUDED_BYTES} bytes together")
}
