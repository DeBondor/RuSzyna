// SPDX-License-Identifier: MPL-2.0
//! Making a cache as the scenery is read.

use std::collections::HashMap;
use std::io::{Seek, SeekFrom, Write};
use std::ops::ControlFlow;

use rayon::prelude::*;
use rsz_core::glam::DVec3;
use rsz_text::{Diagnostics, Phrase};
use rsz_vfs::NewFile;

use super::entries::{BATCH, Numbers};
use super::record::Recorder;
use super::{Chunk, Directory, Fault, HEADER, MAGIC, Part, VERSION, entries, hash, pack, shapes};
use crate::geometry::{LineLook, Lines, Surface, Triangles, look_bits, look_bits_of_lines};
use crate::load::Loaded;
use crate::near::square_of;
use crate::{Entry, Name, Visitor};

/// The vertices packed at once, on all processors: about 60 MB.
const AT_ONCE: usize = 2_000_000;

/// The key and the arguments of a phrase, to be written.
pub(super) fn plain_phrase(phrase: Phrase) -> (String, Vec<(String, String)>) {
    let args = phrase.args.into_iter();
    let args = args.map(|(name, value)| (name.to_owned(), value));
    (phrase.key.to_owned(), args.collect())
}

enum Shape {
    Triangles(Triangles),
    Lines(Lines),
}

/// Writes what comes to a file, and hands it on.
pub(super) struct Writer<'v> {
    visitor: &'v mut dyn Visitor,
    /// The entries aren't handed on.
    without_entries: bool,
    file: NewFile,
    offset: u64,
    /// Why nothing is written any more. The reading goes on.
    fault: Option<String>,
    numbers: Numbers,
    directory: Directory,
    entries: Vec<Entry>,
    shapes: Vec<Shape>,
    vertices: usize,
    surfaces: HashMap<(Option<Name>, [u32; 11]), u32>,
    looks: HashMap<[u32; 11], u32>,
}

impl<'v> Writer<'v> {
    pub fn new(mut file: NewFile, visitor: &'v mut dyn Visitor, without_entries: bool) -> Self {
        // the header is written last, so a file cut short is no cache
        let fault = file.write_all(&[0; HEADER]).err().map(|error| error.to_string());
        Self {
            visitor,
            without_entries,
            file,
            offset: HEADER as u64,
            fault,
            numbers: Numbers::default(),
            directory: Directory::default(),
            entries: Vec::with_capacity(BATCH),
            shapes: Vec::new(),
            vertices: 0,
            surfaces: HashMap::new(),
            looks: HashMap::new(),
        }
    }

    fn write(&mut self, packed: &[u8], unpacked: usize) -> Option<Part> {
        if self.fault.is_some() {
            return None;
        }
        let sizes = (u32::try_from(packed.len()).ok()).zip(u32::try_from(unpacked).ok());
        let written = match sizes {
            Some(sizes) => self.file.write_all(packed).map(|()| sizes),
            None => Err(std::io::Error::other("a part of it is too large")),
        };
        match written {
            Ok((size, unpacked)) => {
                let part = Part {
                    offset: self.offset,
                    size,
                    unpacked,
                    hash: hash(packed),
                };
                self.offset += u64::from(size);
                Some(part)
            }
            Err(error) => {
                self.fault = Some(error.to_string());
                None
            }
        }
    }

    fn write_entries(&mut self) {
        if self.entries.is_empty() {
            return;
        }
        let batch = std::mem::take(&mut self.entries);
        match entries::write(&batch, &mut self.numbers) {
            Ok(content) => {
                let part = self.write(&pack(&content), content.len());
                self.directory.entries.extend(part);
            }
            Err(error) => self.fault = Some(error.to_string()),
        }
        if !self.without_entries {
            batch.into_iter().for_each(|entry| self.visitor.entry(entry));
        }
        self.entries.reserve(BATCH);
    }

    fn write_shapes(&mut self) {
        let batch = std::mem::take(&mut self.shapes);
        self.vertices = 0;
        let packed: Vec<_> = batch
            .par_iter()
            .map(|shape| {
                let (content, different) = match shape {
                    Shape::Triangles(triangles) => shapes::of_triangles(&triangles.vertices)?,
                    Shape::Lines(lines) => (shapes::of_lines(&lines.points)?, lines.points.len()),
                };
                Some((pack(&content), content.len(), different))
            })
            .collect();
        for (shape, packed) in batch.into_iter().zip(packed) {
            match packed {
                Some((packed, unpacked, different)) => {
                    if let Some(part) = self.write(&packed, unpacked) {
                        self.note(&shape, different, part);
                    }
                }
                None => self.fault = Some("a chunk is too large".to_owned()),
            }
            match shape {
                Shape::Triangles(triangles) => self.visitor.triangles(triangles),
                Shape::Lines(lines) => self.visitor.lines(lines),
            }
        }
    }

    fn note(&mut self, shape: &Shape, different: usize, part: Part) {
        let (look, origin, count, at) = match shape {
            Shape::Triangles(triangles) => (
                self.surface(&triangles.surface),
                triangles.origin,
                triangles.vertices.len(),
                &triangles.at,
            ),
            Shape::Lines(lines) => (
                self.look(&lines.look),
                lines.origin,
                lines.points.len(),
                &lines.at,
            ),
        };
        let chunk = Chunk {
            look,
            of_lines: matches!(shape, Shape::Lines(_)),
            square: square_of(DVec3::new(origin.x, 0.0, origin.z)),
            vertices: different as u32,
            indices: count as u32,
            at: self.numbers.line(at),
            part,
        };
        self.directory.chunks.push(chunk);
    }

    fn surface(&mut self, surface: &Surface) -> u32 {
        let next = self.directory.surfaces.len() as u32;
        let key = (surface.material.clone(), look_bits(surface));
        *self.surfaces.entry(key).or_insert_with(|| {
            self.directory.surfaces.push(surface.clone());
            next
        })
    }

    fn look(&mut self, look: &LineLook) -> u32 {
        let next = self.directory.looks.len() as u32;
        *self.looks.entry(look_bits_of_lines(look)).or_insert_with(|| {
            self.directory.looks.push(*look);
            next
        })
    }

    /// Writes the rest and puts the file in its place, or says why it couldn't. The faults stay in the diagnostics.
    pub fn finish(
        mut self,
        recorder: Recorder<'_>,
        loaded: &Loaded,
        diagnostics: &Diagnostics,
    ) -> Result<(), String> {
        self.write_entries();
        self.write_shapes();
        let mut directory = std::mem::take(&mut self.directory);
        (directory.sources, directory.folders) = recorder.take();
        directory.trainsets = loaded.trainsets.clone();
        directory.left_out = diagnostics.left_out();
        let summary = loaded.summary;
        directory.summary = (summary.entries, summary.triangles, summary.lines);
        for fault in diagnostics.list() {
            directory.faults.push(Fault {
                severity: fault.severity as u8,
                at: self.numbers.line(&fault.at),
                message: fault.message,
                phrase: fault.phrase.map(plain_phrase),
                way: fault
                    .included_from
                    .iter()
                    .map(|at| self.numbers.line(at))
                    .collect(),
                count: fault.count,
            });
        }
        directory.files = std::mem::take(&mut self.numbers.files);
        directory.ways = std::mem::take(&mut self.numbers.ways);
        let content = postcard::to_stdvec(&directory).map_err(|error| error.to_string())?;
        let part = self.write(&pack(&content), content.len());
        let part = match (part, self.fault.take()) {
            (Some(part), None) => part,
            (_, fault) => return Err(fault.unwrap_or_default()),
        };
        let mut header = Vec::with_capacity(HEADER);
        header.extend(MAGIC);
        header.extend(VERSION.to_le_bytes());
        header.extend(part.offset.to_le_bytes());
        header.extend(part.size.to_le_bytes());
        header.extend(part.unpacked.to_le_bytes());
        header.extend(part.hash.to_le_bytes());
        header.extend(hash(&header).to_le_bytes());
        let written = (self.file.seek(SeekFrom::Start(0))).and_then(|_| self.file.write_all(&header));
        written.map_err(|error| error.to_string())?;
        self.file.commit().map_err(|error| error.to_string())
    }
}

impl Visitor for Writer<'_> {
    fn entry(&mut self, entry: Entry) {
        self.entries.push(entry);
        if self.entries.len() >= BATCH {
            self.write_entries();
        }
    }

    fn triangles(&mut self, triangles: Triangles) {
        self.vertices += triangles.vertices.len();
        self.shapes.push(Shape::Triangles(triangles));
        if self.vertices >= AT_ONCE {
            self.write_shapes();
        }
    }

    fn lines(&mut self, lines: Lines) {
        self.vertices += lines.points.len();
        self.shapes.push(Shape::Lines(lines));
        if self.vertices >= AT_ONCE {
            self.write_shapes();
        }
    }

    fn progress(&mut self, done: f64) -> ControlFlow<()> {
        // the last word comes when all was handed on
        if done >= 1.0 {
            return ControlFlow::Continue(());
        }
        self.visitor.progress(done)
    }
}
