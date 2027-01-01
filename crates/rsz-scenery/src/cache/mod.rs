// SPDX-License-Identifier: MPL-2.0
//! A cache of sceneries: the second start of one is much shorter, and its ground can be read square by square.
//!
//! A cache is one file in a folder the caller names, never in the installation: a [`UserDir`] sees to that. It has all [`read_from`]
//! gives: the entries, the shapes, the faults. The shapes are packed chunk by chunk with a list of the squares they are in, so a
//! caller can take those near a place and leave the rest on the disk.
//!
//! **When it is used.** The name of the file has a hash of what was asked for: the name of the scenery, the [`Options`] and the version
//! of this crate. In the file is the list of all files the scenery was read from, with their sizes, their times and hashes of their content, and
//! of those which were looked for and not found. A cache counts while each of them has the size and the time it had. Where only
//! the time is another, as after an installation was copied, the content is read and its hash compared.
//!
//! Changed trainsets ([`Options::trainsets`]) don't make another cache: they are read from their texts and put in their places.
//!
//! ```no_run
//! use rsz_scenery::cache::Cache;
//! use rsz_scenery::near::squares_near;
//! use rsz_scenery::{Options, Sources};
//!
//! # fn show(vfs: rsz_vfs::Vfs, folder: rsz_vfs::UserDir, place: rsz_core::glam::DVec3) -> Result<(), Box<dyn std::error::Error>> {
//! let diagnostics = rsz_text::Diagnostics::default();
//! let cache = Cache::new(&folder, &vfs);
//! // reads the scenery and keeps it, unless that was done before
//! let stored = cache.make(&Sources::of_vfs(&vfs), "td.scn", &Options::default(), &diagnostics)?;
//! let mut entries = Vec::new();
//! stored.entries(&mut |entry| entries.push(entry))?;
//! for square in squares_near(place, 2_000.0) {
//!     let ground = stored.read_square(square)?;
//!     println!("{} chunks of triangles", ground.triangles.len());
//! }
//! # Ok(())
//! # }
//! ```
//!
//! A cache is checked as anything from outside is: whatever is in the file, nothing crashes and no memory is taken for what it
//! only claims. But its values are not judged again, so the folder should be one only the program writes to.

use std::collections::HashMap;
use std::io;
use std::ops::ControlFlow;
use std::time::Duration;

use rsz_text::Diagnostics;
use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};

use crate::geometry::{LineLook, Lines, Surface, Triangles};
use crate::load::TrainsetPlace;
use crate::near::Square;
use crate::scene::load_from;
use crate::sources::Sources;
use crate::world::{Listing, When};
use crate::{Error, Options, ShapesOf, Summary, Visitor, read_from};

mod entries;
mod names;
pub(crate) mod record;
mod shapes;
mod stored;
mod write;

use record::{Recorder, Source};
pub use stored::{StoredScenery, StoredShapes};

/// The first bytes of a cache.
const MAGIC: [u8; 4] = *b"RSZC";
/// To be raised with every change of what is in the file, and of what the reader makes of a text.
const VERSION: u32 = 6;
/// The magic, the version, and where the directory is: its place, its size, its size unpacked, its hash.
const HEADER: usize = 40;
/// What the names of the files end with.
const EXTENSION: &str = ".scenery";
/// No reading of a scenery takes so long: a cache still not whole after that will never be.
const LONGEST_READING: Duration = Duration::from_secs(60 * 60);

/// Where the cache of a scenery comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CacheUse {
    /// It was there and up to date: no file of the scenery was read.
    Current,
    /// The scenery was read from its files, and the cache made.
    Made,
    /// The scenery was read from its files, and the cache couldn't be written, for this reason.
    NotKept(String),
}

/// Why a cache can't be used.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CacheError {
    /// There is none.
    #[error("there is no cache of the scenery")]
    None,
    /// The files of the scenery have changed since. Which of them.
    #[error("{0} has changed since the cache was made")]
    Old(String),
    /// It is damaged, or something else.
    #[error("the cache is damaged: {0}")]
    Damaged(&'static str),
    /// It can't be read.
    #[error("the cache can't be read: {0}")]
    Read(#[from] io::Error),
    /// The scenery can't be read.
    #[error(transparent)]
    Scenery(#[from] Error),
    /// It couldn't be written.
    #[error("the cache can't be written: {0}")]
    Write(String),
}

/// A part of the file: where it is, its size there and unpacked, and its hash.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Part {
    pub(crate) offset: u64,
    pub(crate) size: u32,
    pub(crate) unpacked: u32,
    pub(crate) hash: u64,
}

/// A line of a file, by the number of its name.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Line {
    file: u32,
    line: u32,
}

/// A chunk of triangles or of lines.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Chunk {
    /// The number of its surface, or of the look of its lines.
    look: u32,
    of_lines: bool,
    square: Square,
    /// How many different vertices it has, and how many it is made of.
    vertices: u32,
    indices: u32,
    at: Line,
    part: Part,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Fault {
    severity: u8,
    at: Line,
    message: String,
    /// The number of its key among those the crates tell with, and its arguments.
    phrase: Option<(String, Vec<(String, String)>)>,
    way: Vec<Line>,
    count: u32,
}

/// All there is in the file but the entries and the shapes.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Directory {
    sources: Vec<Source>,
    /// The folders which were looked through, with a hash of what was in them.
    folders: Vec<(String, u64)>,
    /// The names of the files of the entries, the shapes and the faults.
    files: Vec<String>,
    /// The ways to them: an include directive, and the number of the way before it, from 1; 0 for the main file.
    ways: Vec<(Line, u32)>,
    /// Batches of entries, in their order.
    entries: Vec<Part>,
    /// The trainsets of the main file.
    trainsets: Vec<TrainsetPlace>,
    surfaces: Vec<Surface>,
    looks: Vec<LineLook>,
    chunks: Vec<Chunk>,
    faults: Vec<Fault>,
    left_out: u64,
    summary: (u64, u64, u64),
}

/// Packs a part.
pub(crate) fn pack(content: &[u8]) -> Vec<u8> {
    lz4_flex::block::compress(content)
}

/// Unpacks a part of a known size. `None` if it is broken, or claims to be larger than its packed form can be.
pub(crate) fn unpack(packed: &[u8], part: &Part) -> Option<Vec<u8>> {
    /// A byte of the packed form stands for 255 at most.
    const MOST: u64 = 256;
    let fits = packed.len() == part.size as usize
        && u64::from(part.unpacked) <= u64::from(part.size) * MOST
        && hash(packed) == part.hash;
    let unpacked = fits.then(|| lz4_flex::block::decompress(packed, part.unpacked as usize));
    unpacked?
        .ok()
        .filter(|content| content.len() == part.unpacked as usize)
}

pub(crate) fn hash(content: &[u8]) -> u64 {
    twox_hash::XxHash3_64::oneshot(content)
}

/// The beginning of the name of a file for a scenery, of letters every system takes.
pub(crate) fn stem_of(name: &str) -> String {
    let plain = |c: char| {
        if c.is_ascii_alphanumeric() || c == '-' {
            c.to_ascii_lowercase()
        } else {
            '_'
        }
    };
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    stem.chars().map(plain).take(60).collect()
}

/// A cache in a folder of the program's own.
#[derive(Clone, Copy)]
pub struct Cache<'a> {
    folder: &'a UserDir,
    listing: &'a dyn Listing,
}

impl<'a> Cache<'a> {
    /// In this folder. The listing tells the sizes and the times of the files of the sceneries: the [`Vfs`](rsz_vfs::Vfs) they are read
    /// from.
    pub fn new(folder: &'a UserDir, listing: &'a dyn Listing) -> Self {
        Self { folder, listing }
    }

    /// The name of the file for a scenery read with these options.
    fn file_name(sources: &Sources<'_>, name: &str, options: &Options) -> String {
        let when = sources.packages.map(|packages| packages.when == When::Current);
        let sizes = [
            size_of::<crate::Entry>(),
            size_of::<crate::Track>(),
            size_of::<crate::Traction>(),
            size_of::<crate::Model>(),
            size_of::<crate::Vehicle>(),
            size_of::<crate::Event>(),
            size_of::<crate::Launcher>(),
        ];
        // what would be read another way, or is built another way
        let key = format!(
            "{VERSION} {} {sizes:?} {name} {} {} {} {:?} {when:?} {}",
            env!("CARGO_PKG_VERSION"),
            options.overhead_line,
            options.geometry,
            options.switch_trackbeds,
            options.binary_ground,
            sources.large.is_some(),
        );
        // one with only a part of the shapes is another one
        let key = match options.shapes {
            ShapesOf::All => key,
            shapes => format!("{key} {shapes:?}"),
        };
        let key = hash(key.to_lowercase().as_bytes());
        format!("{}-{key:016x}{EXTENSION}", stem_of(name))
    }

    /// Opens the cache of a scenery, if there is one and it is up to date. Nothing of it but its directory is read.
    pub fn open(
        &self,
        sources: &Sources<'_>,
        name: &str,
        options: &Options,
    ) -> Result<StoredScenery, CacheError> {
        let file = Self::file_name(sources, name, options);
        if !self.folder.exists(&file) {
            return Err(CacheError::None);
        }
        let mut stored = StoredScenery::open(self.folder, &file)?;
        stored.check(sources, self.listing)?;
        stored.replace_trainsets(sources, name, options)?;
        Ok(stored)
    }

    /// Opens the cache of a scenery, and makes it first if there is none, or an old one. Its faults go to the diagnostics.
    ///
    /// Little of the scenery is in memory at any time: this is the way for one of which a caller wants only a part.
    pub fn make(
        &self,
        sources: &Sources<'_>,
        name: &str,
        options: &Options,
        diagnostics: &Diagnostics,
    ) -> Result<StoredScenery, CacheError> {
        if let Ok(stored) = self.open(sources, name, options) {
            stored.report(diagnostics);
            return Ok(stored);
        }
        match self.read_and_keep(sources, name, options, diagnostics, &mut Nobody)? {
            (_, CacheUse::NotKept(why)) => Err(CacheError::Write(why)),
            _ => self.open(sources, name, options),
        }
    }

    /// Reads the scenery as [`read_from`] does, from its cache if it is up to date. Otherwise from its files, and
    /// makes the cache on the way.
    pub fn read(
        &self,
        sources: &Sources<'_>,
        name: &str,
        options: &Options,
        diagnostics: &Diagnostics,
        visitor: &mut dyn Visitor,
    ) -> Result<(Summary, CacheUse), Error> {
        if let Ok(stored) = self.open(sources, name, options) {
            // a visitor can't take back what it was given, so everything is looked at before it gets the first of it
            if stored.verify().is_ok() {
                stored.report(diagnostics);
                return match stored.hand_over(visitor) {
                    Ok(()) => Ok((stored.summary(), CacheUse::Current)),
                    Err(CacheError::Scenery(error)) => Err(error),
                    Err(error) => Err(Error::Open {
                        file: name.to_owned(),
                        source: io::Error::other(error),
                    }),
                };
            }
        }
        self.read_and_keep(sources, name, options, diagnostics, visitor)
    }

    fn read_and_keep(
        &self,
        sources: &Sources<'_>,
        name: &str,
        options: &Options,
        diagnostics: &Diagnostics,
        visitor: &mut dyn Visitor,
    ) -> Result<(Summary, CacheUse), Error> {
        let file = Self::file_name(sources, name, options);
        let target = match self.folder.create(&file) {
            Ok(target) => target,
            Err(error) => {
                let summary = read_from(sources, name, options, diagnostics, visitor)?;
                return Ok((summary, CacheUse::NotKept(error.to_string())));
            }
        };
        let own = Diagnostics::default();
        let recorder = Recorder::new(sources, self.listing);
        // the trainsets as they are written, so that the cache is good for any change of them
        let written = Options {
            trainsets: HashMap::new(),
            ..options.clone()
        };
        let changed = !options.trainsets.is_empty();
        let mut writer = write::Writer::new(target, visitor, changed);
        let loaded = load_from(&recorder.sources(), name, &written, &own, &mut writer)?;
        let kept = writer.finish(recorder, &loaded, &own);
        let summary = loaded.summary;
        if !changed {
            diagnostics.merge(&own);
            return Ok((summary, kept.map_or_else(CacheUse::NotKept, |()| CacheUse::Made)));
        }
        // the caller got the shapes already; the entries come with the changed trainsets in them
        match kept {
            Ok(()) => {
                let gone = |error: CacheError| Error::Open {
                    file: name.to_owned(),
                    source: io::Error::other(error),
                };
                let stored = self.open(sources, name, options).map_err(gone)?;
                stored.report(diagnostics);
                stored.entries(&mut |entry| visitor.entry(entry)).map_err(gone)?;
                Ok((stored.summary(), CacheUse::Made))
            }
            Err(why) => {
                let entries_only = Options {
                    geometry: false,
                    ..options.clone()
                };
                let entries = read_from(sources, name, &entries_only, diagnostics, visitor)?;
                let summary = Summary {
                    entries: entries.entries,
                    ..summary
                };
                Ok((summary, CacheUse::NotKept(why)))
            }
        }
    }

    /// Removes the oldest caches until those left have no more bytes than that, and what is left of those which were never finished,
    /// as when the program was ended while it read. Returns how many files were removed.
    pub fn tidy(&self, most: u64) -> Result<usize, rsz_vfs::Error> {
        let mut files = self.folder.list("")?;
        files.retain(|file| !file.is_folder);
        // another program may be writing one now, so a new one stays
        let unfinished = files.iter().filter(|file| {
            let age = file.modified.and_then(|modified| modified.elapsed().ok());
            is_unfinished(&file.name) && age.is_some_and(|age| age > LONGEST_READING)
        });
        // one which can't be removed is no reason to keep the others
        let left_over = unfinished
            .filter(|file| self.folder.remove_file(&file.name).is_ok())
            .count();
        files.retain(|file| file.name.ends_with(EXTENSION));
        files.sort_by_key(|file| std::cmp::Reverse(file.modified));
        let (mut size, mut removed) = (0_u64, left_over);
        for file in files {
            size = size.saturating_add(file.size);
            if size > most {
                self.folder.remove_file(&file.name)?;
                removed += 1;
            }
        }
        Ok(removed)
    }
}

/// Whether the file is a cache as [`UserDir::create`] writes it before it's whole: with a number and `.tmp` behind its name.
fn is_unfinished(name: &str) -> bool {
    let number = name.strip_suffix(".tmp").and_then(|name| name.rsplit_once('.'));
    number.is_some_and(|(name, number)| name.ends_with(EXTENSION) && number.parse::<u16>().is_ok())
}

/// Wants nothing of it.
struct Nobody;

impl Visitor for Nobody {
    fn entry(&mut self, _: crate::Entry) {}

    fn triangles(&mut self, _: Triangles) {}

    fn lines(&mut self, _: Lines) {}

    fn progress(&mut self, _: f64) -> ControlFlow<()> {
        ControlFlow::Continue(())
    }
}
