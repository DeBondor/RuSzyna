// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/worldsource.cpp, utilities/parser.cpp
//! Which package is read in place of which includes of a scenario.
//!
//! The text of the scenario says beforehand where a package can stand: its text has to be there. That is looked for first,
//! and an include directive of the package is put ahead of the directives it stands for. When the reader comes to it, the
//! rest is checked: the transformations there, and the files of the map. Then either the package is read and the directives
//! after it are left out, or it is the other way round.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::io;
use std::rc::Rc;

use rsz_core::glam::{DVec3, Vec3};
use rsz_text::{Diagnostics, FileBytes, Files, Include, IncludeAction, Location, Reader, Severity};

use super::hash::source_hash;
use super::package::{Header, Package};
use super::stored::{StoredFiles, with_plain_line_ends};
use super::{Listing, SOURCE, in_sceneries};
use crate::load::ROOT;
use crate::place::Place;

const INCLUDE: &[u8] = b"include";
const END: &[u8] = b"end";

/// When a package is read in place of the files of its map.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum When {
    /// Wherever the files of the map are as they were when it was made, and where none of them is there. What the original
    /// does with `world.source.read`. The files are compared by their size and time, and read whole when those differ.
    #[default]
    Current,
    /// Only where none of the files is there. A file which is there is always read itself, so there is nothing to compare.
    Gone,
}

/// Lets the packages beside a scenery be read.
#[derive(Clone, Copy)]
pub struct Packages<'a> {
    /// Tells what packages there are.
    pub listing: &'a dyn Listing,
    /// When to take them.
    pub when: When,
}

/// A package of a file the scenario includes.
struct Candidate {
    /// Its folder, from the folder of the game.
    folder: String,
    header: Header,
    /// Why the files of the map don't let it be read.
    sources: OnceCell<Result<(), Refusal>>,
}

/// Why a package isn't read.
#[derive(Clone)]
struct Refusal {
    severity: Severity,
    reason: String,
}

impl Refusal {
    fn new(severity: Severity, reason: impl Into<String>) -> Self {
        Self {
            severity,
            reason: reason.into(),
        }
    }
}

/// An include directive in the text of the scenario.
struct Directive {
    begin: usize,
    end: usize,
    /// The path of the file, in lower case.
    file: String,
    /// The same for directives with nothing between them.
    run: u32,
}

/// A place where a package can stand.
struct Standing {
    candidate: Rc<Candidate>,
    /// How many directives of the scenario it stands for.
    directives: usize,
}

/// What moves the statement which begins at a place of the scenario.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Around {
    pub place: Place,
    /// How many `origin` and `scale` blocks are open.
    pub open: (usize, usize),
}

/// The packages of a scenario, and where it is in reading them.
pub(crate) struct Plan<'a> {
    files: &'a StoredFiles<'a>,
    listing: &'a dyn Listing,
    when: When,
    /// The scenario.
    path: String,
    text: FileBytes,
    /// By the names their directives were given.
    places: HashMap<String, Standing>,
    /// How many directives are still to be left out.
    skip: Cell<usize>,
    refusal: RefCell<Option<Refusal>>,
}

impl<'a> Plan<'a> {
    /// Looks for the packages of the scenario.
    pub fn new(
        files: &'a StoredFiles<'a>,
        name: &str,
        packages: &Packages<'a>,
        diagnostics: &Diagnostics,
    ) -> io::Result<Self> {
        let path = format!("{ROOT}{name}").replace('\\', "/");
        let mut plan = Self {
            files,
            listing: packages.listing,
            when: packages.when,
            text: files.open(&path)?,
            path,
            places: HashMap::new(),
            skip: Cell::new(0),
            refusal: RefCell::default(),
        };
        if plan.listing.folders(SOURCE).is_empty() {
            return Ok(plan);
        }
        let text = plan.text.clone();
        let directives = directives(&text);
        let mut known: HashMap<&str, Vec<Rc<Candidate>>> = HashMap::new();
        let mut marked = Vec::new();
        let mut from = 0;
        for (first, directive) in directives.iter().enumerate() {
            let candidates = known
                .entry(&directive.file)
                .or_insert_with(|| candidates(plan.files, plan.listing, &directive.file, diagnostics));
            for candidate in candidates {
                let Some(count) = standing(text.as_slice(), &directives[first..], &candidate.header) else {
                    continue;
                };
                marked.extend(&text.as_slice()[from..directive.begin]);
                from = directive.begin;
                let name = plan.add(candidate, count);
                marked.extend(format!("include \"{name}\" end ").as_bytes());
            }
        }
        if !plan.places.is_empty() {
            marked.extend(&text.as_slice()[from..]);
            plan.text = FileBytes::new(marked);
        }
        Ok(plan)
    }

    /// Notes a place of the package, and gives the name of the directive to be put there. It is what messages will show as
    /// the file.
    fn add(&mut self, candidate: &Rc<Candidate>, directives: usize) -> String {
        let folder = candidate.folder.strip_prefix(ROOT).unwrap_or(&candidate.folder);
        let plain = |c: char| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' {
                c
            } else {
                '_'
            }
        };
        let mut name: String = format!("{folder}/package.eu07").chars().map(plain).collect();
        // the same package at two places stands for the same text, and so for as many directives
        let other = |place: &Standing| place.candidate.folder != candidate.folder;
        while self.places.get(&name.to_lowercase()).is_some_and(other) {
            name.push('_');
        }
        let place = Standing {
            candidate: Rc::clone(candidate),
            directives,
        };
        self.places.insert(name.to_lowercase(), place);
        name
    }

    /// Decides about an include directive of the scenario. `None` leaves it to the others. `around` is what moves the
    /// statement which begins there, if one does.
    pub fn take_include(
        &self,
        include: &Include<'_>,
        around: Option<&Around>,
        diagnostics: &Diagnostics,
    ) -> Option<IncludeAction> {
        if *include.at.file != *self.path {
            return None;
        }
        let Some(place) = self.places.get(&include.name.to_lowercase()) else {
            if self.skip.get() > 0 {
                self.skip.set(self.skip.get() - 1);
                return Some(IncludeAction::Skip);
            }
            if let Some(Refusal { severity, reason }) = self.refusal.take() {
                diagnostics.report(severity, include.at.clone(), reason);
            }
            return None;
        };
        if self.skip.get() > 0 {
            return Some(IncludeAction::Skip);
        }
        match self.read(place, around, include.at, diagnostics) {
            Ok(text) => {
                self.refusal.take();
                self.skip.set(place.directives);
                Some(IncludeAction::Replace(FileBytes::new(text)))
            }
            Err(Refusal { severity, reason }) => {
                let reason = format!("the package {} {reason}", place.candidate.folder);
                self.refusal.replace(Some(Refusal { severity, reason }));
                Some(IncludeAction::Skip)
            }
        }
    }

    /// The text of the package, if it may be read here.
    fn read(
        &self,
        place: &Standing,
        around: Option<&Around>,
        at: &Location,
        diagnostics: &Diagnostics,
    ) -> Result<Vec<u8>, Refusal> {
        let Candidate {
            folder,
            header,
            sources,
        } = &*place.candidate;
        let around = around.ok_or_else(|| {
            Refusal::new(
                Severity::Info,
                "can't be read in the middle of a statement, the includes are read from their files",
            )
        })?;
        check_transformations(header, around)?;
        sources.get_or_init(|| self.check_sources(header)).clone()?;
        let package = Package::read(self.files, folder).map_err(|fault| {
            let reason = format!("can't be read, the includes are read from their files: {fault}");
            Refusal::new(Severity::Error, reason)
        })?;
        for used in &package.templates {
            if !self.files.note(&used.file, used.definition) {
                let message = format!(
                    "the packages have different definitions of the template {}, the first one is used",
                    used.file
                );
                diagnostics.report(Severity::Warning, at.clone(), message);
            }
        }
        Ok(package.text())
    }

    fn check_sources(&self, header: &Header) -> Result<(), Refusal> {
        let info = |reason: String| {
            let reason = format!("{reason}, the includes are read from their files");
            Err(Refusal::new(Severity::Info, reason))
        };
        let state = |file: &str| self.listing.state(file);
        let same_settings = source_hash(&header.files, &header.stamps) == header.source;
        if !header.layers.is_empty() && header.layers.iter().all(|layer| state(layer).is_none()) {
            if same_settings {
                return Ok(());
            }
            let reason = "was made with other settings, and the files of its map aren't there";
            return Err(Refusal::new(Severity::Error, reason));
        }
        if self.when == When::Gone {
            return info("isn't needed as files of its map are there".to_owned());
        }
        if header.files.len() != header.stamps.len() {
            return info("has no stamps of its files".to_owned());
        }
        if !same_settings {
            return info("was made with other settings".to_owned());
        }
        for (file, stamp) in header.files.iter().zip(&header.stamps) {
            let same = file.is_empty()
                || match state(file) {
                    None => stamp.is_missing(),
                    Some(state) if state.size == stamp.size && state.time == Some(stamp.time) => true,
                    Some(_) => self
                        .files
                        .open(file)
                        .is_ok_and(|bytes| stamp.is_of(bytes.as_slice())),
                };
            if !same {
                return info(format!("is out of date, {file} changed"));
            }
        }
        Ok(())
    }
}

impl Files for Plan<'_> {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        if *path == *self.path {
            return Ok(self.text.clone());
        }
        self.files.open(path)
    }
}

/// The packages may only be read where the scenario is moved as it was when they were made: what is in them is written
/// relative to that.
fn check_transformations(header: &Header, around: &Around) -> Result<(), Refusal> {
    let refused = |what: &str, made: String, here: String| {
        let reason = format!(
            "was made with {what} {made} ahead of its includes, not {here}, so they are read from their files"
        );
        Err(Refusal::new(Severity::Info, reason))
    };
    let place = &around.place;
    let rotation = Vec3::from(header.rotation);
    if rotation != place.rotation() {
        return refused("the rotation", rotation.to_string(), place.rotation().to_string());
    }
    let shown = |value: Option<String>| value.unwrap_or_else(|| "none".to_owned());
    let (origins, scales) = around.open;
    let origin = (origins > 0).then(|| place.offset());
    let made = header.origin.map(DVec3::from);
    if made.map(|made| made.to_array().map(f64::to_bits))
        != origin.map(|here| here.to_array().map(f64::to_bits))
    {
        let [made, here] = [made, origin].map(|value| shown(value.map(|value| value.to_string())));
        return refused("the origin", made, here);
    }
    let scale = (scales > 0).then(|| place.scale());
    let made = header.scale.map(Vec3::from);
    if made.map(|made| made.to_array().map(f32::to_bits))
        != scale.map(|here| here.to_array().map(f32::to_bits))
    {
        let [made, here] = [made, scale].map(|value| shown(value.map(|value| value.to_string())));
        return refused("the scale", made, here);
    }
    Ok(())
}

/// The include directives of the text itself, one after another, up to one which has another inside.
fn directives(text: &FileBytes) -> Vec<Directive> {
    let nothing = Diagnostics::default();
    let mut found: Vec<Directive> = Vec::new();
    let mut run = 0;
    let only = Only(text);
    let Ok(reader) = Reader::open(&only, "", "", &nothing) else {
        return found;
    };
    let mut reader = reader.keep_includes();
    let text = text.as_slice();
    // where the word read last ends: the reader is right after it, or after the character which ended it
    let end_of = |reader: &Reader<'_>, word: &[u8]| {
        let end = text
            .len()
            .saturating_sub(reader.rest().map_or(0, |rest| rest.bytes.len()));
        [end, end.saturating_sub(1)].into_iter().find(|end| {
            let begin = end.checked_sub(word.len());
            begin.is_some_and(|begin| text[begin..*end].eq_ignore_ascii_case(word))
        })
    };
    while let Some(token) = reader.token() {
        if token.text != "include" {
            run += 1;
            continue;
        }
        let begin = end_of(&reader, INCLUDE).map(|end| end - INCLUDE.len());
        let Some(name) = reader.token_cased().map(|name| name.text.replace('\\', "/")) else {
            break;
        };
        let mut nested = name == "include";
        let mut closed = false;
        while !closed && let Some(token) = reader.token_cased() {
            closed = token.text == "end";
            nested |= token.text == "include";
        }
        if nested {
            // the files give the words of the directive then, and nobody knows from here where it ends
            break;
        }
        // a directive which isn't written plainly can be no part of a package, but has to be counted
        let end = end_of(&reader, END).filter(|_| closed);
        let (Some(begin), Some(end)) = (begin, end) else {
            run += 1;
            found.push(Directive {
                begin: begin.unwrap_or(0),
                end: 0,
                file: String::new(),
                run,
            });
            run += 1;
            continue;
        };
        found.push(Directive {
            begin,
            end,
            file: name.to_lowercase(),
            run,
        });
    }
    found
}

/// One file, whatever the name.
struct Only<'t>(&'t FileBytes);

impl Files for Only<'_> {
    fn open(&self, _path: &str) -> io::Result<FileBytes> {
        Ok(self.0.clone())
    }
}

/// How many of the directives the package stands for, if the text begins with what it stands for.
fn standing(text: &[u8], directives: &[Directive], header: &Header) -> Option<usize> {
    let first = directives.first()?;
    let end = first.begin + prefix_length(text.get(first.begin..)?, &header.stands_for)?;
    let of_run = directives
        .iter()
        .take_while(|directive| directive.run == first.run);
    let last = of_run
        .take_while(|directive| directive.end <= end)
        .enumerate()
        .last();
    last.filter(|(_, last)| last.end == end)
        .map(|(index, _)| index + 1)
}

/// How much of the text the prefix takes, whichever line ends either of them has.
fn prefix_length(text: &[u8], prefix: &[u8]) -> Option<usize> {
    let (mut at, mut done) = (0, 0);
    while done < prefix.len() {
        let (rest, wanted) = (&text[at..], &prefix[done..]);
        if rest.first() == wanted.first() {
            at += 1;
            done += 1;
        } else if wanted[0] == b'\n' && rest.starts_with(b"\r\n") {
            at += 1;
        } else if rest.first() == Some(&b'\n') && wanted.starts_with(b"\r\n") {
            done += 1;
        } else {
            return None;
        }
    }
    Some(at)
}

/// The packages of maps which begin with the file, those which stand for the most text first. Of other scenarios too: they
/// include the map with other directives.
fn candidates(
    files: &dyn Files,
    listing: &dyn Listing,
    file: &str,
    diagnostics: &Diagnostics,
) -> Vec<Rc<Candidate>> {
    let Some(file) = in_sceneries(&format!("{ROOT}{file}")) else {
        return Vec::new();
    };
    let (parent, name) = file
        .rsplit_once('/')
        .map_or(("", &*file), |(parent, name)| (parent, name));
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let parent = match parent {
        "" => SOURCE.trim_end_matches('/').to_owned(),
        _ => format!("{SOURCE}{parent}"),
    };
    let mut folders = listing.folders(&parent);
    folders.retain(|folder| is_package_of(&folder.to_lowercase(), stem));
    // the packages of the first days have no tag, and come last
    folders.sort_by_key(|folder| (folder.len() == stem.len() + ".eu07".len(), folder.clone()));
    let mut found: Vec<(usize, Rc<Candidate>)> = Vec::new();
    for folder in folders {
        let folder = format!("{parent}/{folder}");
        let header = match Header::read(files, &folder) {
            Ok(header) => header,
            // a folder with that name, but no package
            Err(fault) if fault.is_missing() => continue,
            Err(fault) => {
                let at = Location::new(folder, 0);
                diagnostics.report(Severity::Error, at, format!("the package can't be read: {fault}"));
                continue;
            }
        };
        if header.stands_for.is_empty() {
            continue;
        }
        let size = with_plain_line_ends(&header.stands_for).len();
        let candidate = Candidate {
            folder,
            header,
            sources: OnceCell::new(),
        };
        found.push((size, Rc::new(candidate)));
    }
    found.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
    found.into_iter().map(|(_, candidate)| candidate).collect()
}

/// Whether the folder is named after the map: `<stem>.eu07`, or `<stem>.<8 hexadecimal digits>.eu07`.
fn is_package_of(folder: &str, stem: &str) -> bool {
    let name = folder
        .strip_suffix(".eu07")
        .and_then(|name| name.strip_prefix(stem));
    name.is_some_and(|tag| {
        let digits = tag.strip_prefix('.').unwrap_or_default();
        tag.is_empty() || (digits.len() == 8 && digits.bytes().all(|digit| digit.is_ascii_hexdigit()))
    })
}
