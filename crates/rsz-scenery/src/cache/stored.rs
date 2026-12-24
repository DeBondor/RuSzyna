// SPDX-License-Identifier: MPL-2.0
//! Reading from a cache.

use std::collections::BTreeMap;
use std::io;
use std::sync::{Mutex, PoisonError};

use rayon::prelude::*;
use rsz_text::{Diagnostic, Diagnostics, Location, Phrase, Severity};
use rsz_vfs::{UserDir, VfsReader};

use super::entries::{self, Places};
use super::names::Shared;
use super::{CacheError, Chunk, Directory, HEADER, MAGIC, Part, VERSION, hash, record, shapes, unpack};
use crate::geometry::{Lines, Surface, Triangles, origin_of};
use crate::load::{self, ROOT};
use crate::near::Square;
use crate::sources::Sources;
use crate::world::Listing;
use crate::{Entry, Error, Options, Summary, Visitor};

/// How much is read from the disk at once when all of it is wanted.
const AT_ONCE: u64 = 16 * 1024 * 1024;
/// How many batches of entries are read at once.
const BATCHES: usize = 16;

/// The shapes of a square.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoredShapes {
    /// Its triangles.
    pub triangles: Vec<Triangles>,
    /// Its lines.
    pub lines: Vec<Lines>,
}

/// A scenery in a cache. Only the list of what is in it lies in memory, so a caller takes what it needs when it needs it. Many
/// threads can read from it.
pub struct StoredScenery {
    file: Mutex<VfsReader>,
    size: u64,
    directory: Directory,
    places: Places,
    squares: BTreeMap<Square, Vec<u32>>,
    /// The entries which stand in the place of trainsets which were changed, with the numbers of those left out: the first one, and
    /// the first one after them.
    changed: Vec<((u64, u64), Vec<Entry>)>,
}

const DAMAGED: CacheError = CacheError::Damaged("a part of it isn't whole");

impl StoredScenery {
    pub(super) fn open(folder: &UserDir, name: &str) -> Result<Self, CacheError> {
        let mut file = folder.open_file(name).map_err(io::Error::other)?;
        let size = file.size();
        let header = file
            .read_range(0, HEADER)
            .map_err(|_| CacheError::Damaged("it ends in its header"))?;
        let mut fields = crate::ground::Bytes(&header);
        let read = |fields: &mut crate::ground::Bytes<'_>| {
            let head = (fields.array::<4>()?, fields.u32()?);
            let part = Part {
                offset: fields.u64()?,
                size: fields.u32()?,
                unpacked: fields.u32()?,
                hash: fields.u64()?,
            };
            Some((head, part, fields.u64()?))
        };
        let (head, part, checksum) = read(&mut fields).ok_or(CacheError::Damaged("its header"))?;
        if head != (MAGIC, VERSION) || header.get(..HEADER - 8).map(hash) != Some(checksum) {
            return Err(CacheError::Damaged("its header isn't one of a cache"));
        }
        let content = read_part(&mut file, size, &part)?;
        let content = unpack(&content, &part).ok_or(DAMAGED)?;
        let directory: Directory =
            postcard::from_bytes(&content).map_err(|_| CacheError::Damaged("its directory"))?;
        let places = Places::new(&directory.files, &directory.ways)
            .ok_or(CacheError::Damaged("the names of its files"))?;
        let mut squares: BTreeMap<Square, Vec<u32>> = BTreeMap::new();
        for (number, chunk) in directory.chunks.iter().enumerate() {
            let known = match chunk.of_lines {
                true => directory.looks.len(),
                false => directory.surfaces.len(),
            };
            if chunk.look as usize >= known {
                return Err(CacheError::Damaged("a chunk has no surface"));
            }
            squares.entry(chunk.square).or_default().push(number as u32);
        }
        Ok(Self {
            file: Mutex::new(file),
            size,
            directory,
            places,
            squares,
            changed: Vec::new(),
        })
    }

    pub(super) fn check(&self, sources: &Sources<'_>, listing: &dyn Listing) -> Result<(), CacheError> {
        record::check(&self.directory.sources, &self.directory.folders, sources, listing)
    }

    /// Reads the texts which stand in the place of trainsets.
    pub(super) fn replace_trainsets(
        &mut self,
        sources: &Sources<'_>,
        name: &str,
        options: &Options,
    ) -> Result<(), CacheError> {
        for place in self.directory.trainsets.clone() {
            let Some(text) = options.trainsets.get(&place.lines.0) else {
                continue;
            };
            let faults = Diagnostics::default();
            let entries = load::load_trainset(sources, name, place.lines, text, options, &faults)?;
            self.changed.push((place.entries, entries));
            // what was wrong with it as it was written doesn't matter any more
            let main = format!("{ROOT}{name}");
            let file = self.directory.files.iter().position(|file| *file == main);
            let lines = place.lines.0..=place.lines.1;
            self.directory
                .faults
                .retain(|fault| Some(fault.at.file as usize) != file || !lines.contains(&fault.at.line));
            for fault in faults.take() {
                self.add_fault(&fault);
            }
        }
        self.changed.sort_by_key(|(place, _)| *place);
        Ok(())
    }

    fn add_fault(&mut self, fault: &Diagnostic) {
        let mut line = |at: &Location| {
            let file = self.directory.files.iter().position(|file| **file == *at.file);
            let file = file.unwrap_or_else(|| {
                self.directory.files.push(at.file.to_string());
                self.directory.files.len() - 1
            });
            super::Line {
                file: file as u32,
                line: at.line,
            }
        };
        let fault = super::Fault {
            severity: fault.severity as u8,
            at: line(&fault.at),
            message: fault.message.clone(),
            phrase: fault.phrase.clone().map(super::write::plain_phrase),
            way: fault.included_from.iter().map(line).collect(),
            count: fault.count,
        };
        self.directory.faults.push(fault);
        if let Some(places) = Places::new(&self.directory.files, &self.directory.ways) {
            self.places = places;
        }
    }

    /// How much there is, with the trainsets as they were changed.
    pub fn summary(&self) -> Summary {
        let (entries, triangles, lines) = self.directory.summary;
        let mut summary = Summary {
            entries,
            triangles,
            lines,
        };
        for ((first, after), new) in &self.changed {
            let left_out = after.saturating_sub(*first);
            summary.entries = (summary.entries + new.len() as u64).saturating_sub(left_out);
        }
        summary
    }

    /// Tells the faults which were found as the scenery was read.
    pub fn report(&self, diagnostics: &Diagnostics) {
        for fault in &self.directory.faults {
            let Some(at) = self.places.location(fault.at) else {
                continue;
            };
            let phrase = fault.phrase.as_ref().and_then(|(key, args)| phrase(key, args));
            diagnostics.push(Diagnostic {
                severity: match fault.severity {
                    0 => Severity::Info,
                    1 => Severity::Warning,
                    _ => Severity::Error,
                },
                at,
                message: fault.message.clone(),
                phrase,
                included_from: fault
                    .way
                    .iter()
                    .filter_map(|at| self.places.location(*at))
                    .collect(),
                count: fault.count.max(1),
            });
        }
    }

    /// Hands over the entries, in the order of the text.
    pub fn entries(&self, give: &mut dyn FnMut(Entry)) -> Result<(), CacheError> {
        let (mut shared, mut number) = (Shared::default(), 0);
        let mut changed = self.changed.iter().peekable();
        let mut left_out = 0..0;
        for parts in self.directory.entries.chunks(BATCHES) {
            let packed = self.read_parts(parts)?;
            let batches: Vec<_> = packed
                .par_iter()
                .zip(parts)
                .map(|(packed, part)| entries::read(&unpack(packed, part)?, &self.places))
                .collect();
            for batch in batches {
                for mut entry in batch.ok_or(DAMAGED)? {
                    while let Some(((first, after), new)) =
                        changed.next_if(|((first, _), _)| *first <= number)
                    {
                        left_out = *first..*after;
                        for new in new {
                            give(Entry {
                                group: new.group.or(entry.group),
                                ..new.clone()
                            });
                        }
                    }
                    if !left_out.contains(&number) {
                        shared.share(&mut entry.item);
                        give(entry);
                    }
                    number += 1;
                }
            }
        }
        Ok(())
    }

    /// The squares with something in them, and how many bytes of the cache each takes.
    pub fn squares(&self) -> impl Iterator<Item = (Square, u64)> + '_ {
        self.squares.iter().map(|(square, chunks)| {
            let sizes = chunks.iter().filter_map(|number| self.chunk(*number));
            (*square, sizes.map(|chunk| u64::from(chunk.part.size)).sum())
        })
    }

    /// How its triangles look, each look once.
    pub fn surfaces(&self) -> &[Surface] {
        &self.directory.surfaces
    }

    /// All its lines, which are few.
    pub fn lines(&self) -> Result<Vec<Lines>, CacheError> {
        let chunks: Vec<&Chunk> = (self.directory.chunks.iter())
            .filter(|chunk| chunk.of_lines)
            .collect();
        let mut lines = Vec::with_capacity(chunks.len());
        for shape in self.read_chunks(&chunks)? {
            if let Shape::Lines(own) = shape? {
                lines.push(own);
            }
        }
        Ok(lines)
    }

    fn chunk(&self, number: u32) -> Option<&Chunk> {
        self.directory.chunks.get(number as usize)
    }

    /// Reads the shapes of a square; none for one without any. A square has the triangles whose first corner is in it.
    pub fn read_square(&self, square: Square) -> Result<StoredShapes, CacheError> {
        let numbers = self.squares.get(&square).map_or(&[][..], Vec::as_slice);
        let chunks: Vec<&Chunk> = numbers.iter().filter_map(|number| self.chunk(*number)).collect();
        let mut shapes = StoredShapes::default();
        for shape in self.read_chunks(&chunks)? {
            match shape? {
                Shape::Triangles(triangles) => shapes.triangles.push(triangles),
                Shape::Lines(lines) => shapes.lines.push(lines),
            }
        }
        Ok(shapes)
    }

    fn read_chunks(&self, chunks: &[&Chunk]) -> Result<Vec<Result<Shape, CacheError>>, CacheError> {
        let parts: Vec<Part> = chunks.iter().map(|chunk| chunk.part).collect();
        let packed = self.read_parts(&parts)?;
        Ok(packed
            .par_iter()
            .zip(chunks)
            .map(|(packed, chunk)| self.shape(packed, chunk).ok_or(DAMAGED))
            .collect())
    }

    fn shape(&self, packed: &[u8], chunk: &Chunk) -> Option<Shape> {
        let (different, count) = (chunk.vertices as usize, chunk.indices as usize);
        let content = unpack(packed, &chunk.part)?;
        let origin = origin_of(chunk.square);
        let at = self.places.location(chunk.at)?;
        Some(if chunk.of_lines {
            Shape::Lines(Lines {
                look: *self.directory.looks.get(chunk.look as usize)?,
                origin,
                points: shapes::to_lines(&content, count)?,
                at,
            })
        } else {
            Shape::Triangles(Triangles {
                surface: self.directory.surfaces.get(chunk.look as usize)?.clone(),
                origin,
                vertices: shapes::to_triangles(&content, different, count)?,
                at,
            })
        })
    }

    /// Reads parts of the file, those which lie one after another at once.
    fn read_parts(&self, parts: &[Part]) -> Result<Vec<Vec<u8>>, CacheError> {
        let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        let read = parts.iter().map(|part| read_part(&mut file, self.size, part));
        read.collect()
    }

    /// Looks whether all parts are what they were when the cache was made.
    pub(super) fn verify(&self) -> Result<(), CacheError> {
        let directory = &self.directory;
        let mut parts: Vec<Part> = directory.entries.clone();
        parts.extend(directory.chunks.iter().map(|chunk| chunk.part));
        for parts in batches(&parts, |part| part) {
            let read = self.read_parts(parts)?;
            let whole = read
                .par_iter()
                .zip(parts)
                .all(|(content, part)| hash(content) == part.hash);
            if !whole {
                return Err(DAMAGED);
            }
        }
        Ok(())
    }

    /// Gives everything to a visitor as [`read_from`](crate::read_from) does: first the entries, then the shapes.
    pub fn hand_over(&self, visitor: &mut dyn Visitor) -> Result<(), CacheError> {
        self.entries(&mut |entry| visitor.entry(entry))?;
        let all: Vec<&Chunk> = self.directory.chunks.iter().collect();
        let mut done = 0;
        for chunks in batches(&all, |chunk| &chunk.part) {
            for shape in self.read_chunks(chunks)? {
                match shape? {
                    Shape::Triangles(triangles) => visitor.triangles(triangles),
                    Shape::Lines(lines) => visitor.lines(lines),
                }
            }
            done += chunks.len();
            if visitor.progress(done as f64 / all.len() as f64).is_break() {
                return Err(Error::Stopped.into());
            }
        }
        Ok(())
    }
}

enum Shape {
    Triangles(Triangles),
    Lines(Lines),
}

/// Cuts a list so that what is read together isn't too large.
fn batches<'l, T>(list: &'l [T], part: impl Fn(&T) -> &Part + 'l) -> impl Iterator<Item = &'l [T]> {
    let mut rest = list;
    std::iter::from_fn(move || {
        let mut size = 0;
        let within = rest.iter().take_while(|item| {
            let fits = size < AT_ONCE;
            size += u64::from(part(item).size);
            fits
        });
        let count = within.count();
        let (batch, others) = rest.split_at(count);
        rest = others;
        (!batch.is_empty()).then_some(batch)
    })
}

fn read_part(file: &mut VfsReader, size: u64, part: &Part) -> Result<Vec<u8>, CacheError> {
    let end = part.offset.checked_add(u64::from(part.size));
    if end.is_none_or(|end| end > size) {
        return Err(CacheError::Damaged("a part of it lies past its end"));
    }
    let read = file.read_range(part.offset, part.size as usize);
    Ok(read.map_err(io::Error::other)?)
}

/// Phrases are known by texts of the program. Those the crates tell sceneries with are few.
fn phrase(key: &str, args: &[(String, String)]) -> Option<Phrase> {
    const KEYS: [&str; 16] = [
        "scenery.star",
        "text.comment-open",
        "text.ends-before",
        "text.ends-for-value",
        "text.ends-for-word",
        "text.include-failed",
        "text.include-nameless",
        "text.include-nested",
        "text.include-open",
        "text.include-too-long",
        "text.not-a-value",
        "text.other-word",
        "text.partly",
        "text.quotes-open",
        "text.set-open",
        "text.set-too-long",
    ];
    const NAMES: [&str; 7] = ["expected", "found", "mark", "most", "name", "reason", "what"];
    let key = KEYS.iter().find(|known| **known == key)?;
    let mut known = Vec::with_capacity(args.len());
    for (name, value) in args {
        known.push((*NAMES.iter().find(|known| **known == name)?, value.clone()));
    }
    Some(Phrase { key, args: known })
}
