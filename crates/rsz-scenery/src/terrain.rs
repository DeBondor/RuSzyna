// SPDX-License-Identifier: MPL-2.0
//! Reading large files of nothing but shapes on many threads.
//!
//! The sceneries keep their terrain in files of up to 400 MB. Such a file is cut between its nodes into pieces, each of
//! which is read on its own; the results are put together in the order of the text, so nothing depends on the threads.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};

use memchr::memmem;
use rayon::prelude::*;
use rsz_text::{Case, Diagnostics, FileBytes, Files, Location, NoFiles, Reader, Rest};

use crate::Node;
use crate::geometry::{Chunks, Collector, Lines, Primitive, Triangles};
use crate::input::{Input, shown};
use crate::place::Place;
use crate::stretch::Stretch;

/// A smaller file is read in its turn.
const LARGE: usize = 256 * 1024;
/// About how much text one thread takes at once.
const PIECE: usize = 8 * 1024 * 1024;
/// How much text may wait to be read, or to be put together. Bounds the memory.
const MOST_WAITING: usize = 512 * 1024 * 1024;

/// The kinds of nodes made of vertices, the word which ends them, and whether they are of triangles.
pub(crate) fn shape(kind: &str) -> Option<(Primitive, &'static str, bool)> {
    Some(match kind {
        "triangles" => (Primitive::List, "endtri", true),
        "triangle_strip" => (Primitive::Strip, "endtri", true),
        "triangle_fan" => (Primitive::Closed, "endtri", true),
        "lines" => (Primitive::List, "endline", false),
        "line_strip" => (Primitive::Strip, "endline", false),
        "line_loop" => (Primitive::Closed, "endline", false),
        _ => return None,
    })
}

struct Read {
    collector: Collector,
    /// Chunks which got full already.
    full: Full,
    diagnostics: Diagnostics,
}

struct Job {
    result: Receiver<Read>,
    size: usize,
    included_at: Location,
}

/// The files being read by other threads.
#[derive(Default)]
pub(crate) struct Terrain {
    jobs: VecDeque<Job>,
    waiting: usize,
    stopped: Arc<AtomicBool>,
    /// The faults of the finished pieces, each with the place its file is included at.
    faults: Vec<(Diagnostics, Location)>,
}

impl Drop for Terrain {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
    }
}

impl Terrain {
    /// Gives the file to the threads if there is nothing but shapes in it. Otherwise it is left to the caller. Without
    /// `wanted` such a file is only passed over.
    pub fn take(
        &mut self,
        path: &str,
        bytes: &FileBytes,
        place: &Place,
        trackbeds: bool,
        at: &Location,
        wanted: bool,
    ) -> bool {
        if bytes.len() < LARGE {
            return false;
        }
        let Some(pieces) = cut(path, bytes) else {
            return false;
        };
        for piece in pieces.into_iter().filter(|_| wanted) {
            self.start(piece, place, trackbeds, at);
        }
        true
    }

    /// Gives the shapes to the threads which the text of a package goes on with, if there are many. Tells how much of the text
    /// that is, and how far it was looked through: there is no use in asking again before that place. `place` is what moves the
    /// text there.
    pub fn take_stretch(
        &mut self,
        mut rest: Rest,
        place: &Place,
        trackbeds: bool,
        at: &Location,
        wanted: bool,
    ) -> (usize, usize) {
        if rest.bytes.len() < LARGE {
            return (0, rest.bytes.len());
        }
        let stretch = Stretch::find(rest.bytes.as_slice(), place.rotation(), LARGE);
        if stretch.taken() < LARGE {
            return (0, stretch.seen);
        }
        let mut begin = 0;
        for &end in stretch.parts.iter().filter(|_| wanted) {
            let (piece, others) = rest.split_at(end - begin);
            self.start(piece, place, trackbeds, at);
            (rest, begin) = (others, end);
        }
        (stretch.taken(), stretch.seen)
    }

    /// Has a thread read the piece.
    fn start(&mut self, piece: Rest, place: &Place, trackbeds: bool, at: &Location) {
        let (sender, result) = sync_channel(1);
        self.waiting += piece.bytes.len();
        self.jobs.push_back(Job {
            result,
            size: piece.bytes.len(),
            included_at: at.clone(),
        });
        let (place, stopped) = (*place, Arc::clone(&self.stopped));
        rayon::spawn_fifo(move || {
            if !stopped.load(Ordering::Relaxed) {
                // nobody listens any more if the reading was stopped
                let _ = sender.send(read_piece(piece, &place, trackbeds));
            }
        });
    }

    /// Puts together what is finished; waits for the rest if all of it is wanted, or if too much waits.
    pub fn collect(&mut self, all: bool, collector: &mut Collector, chunks: &mut dyn Chunks) {
        while let Some(job) = self.jobs.front() {
            let read = if all || self.waiting > MOST_WAITING {
                wait(&job.result)
            } else {
                match job.result.try_recv() {
                    Err(TryRecvError::Empty) => return,
                    result => result.ok(),
                }
            };
            let Some(job) = self.jobs.pop_front() else { return };
            self.waiting -= job.size;
            // a thread gives nothing back only if the reading was stopped
            let Some(mut read) = read else { continue };
            for triangles in read.full.triangles.drain(..) {
                chunks.triangles(triangles);
            }
            for lines in read.full.lines.drain(..) {
                chunks.lines(lines);
            }
            collector.absorb(read.collector, chunks);
            if !read.diagnostics.is_empty() {
                self.faults.push((read.diagnostics, job.included_at));
            }
        }
    }

    /// Reports the faults of the pieces, in the order of the text.
    pub fn report(&mut self, diagnostics: &Diagnostics) {
        for (faults, at) in self.faults.drain(..) {
            for mut fault in faults.take() {
                fault.included_from.push(at.clone());
                diagnostics.push(fault);
            }
        }
    }
}

/// Waits for a result. A thread of rayon helps with the work meanwhile, or all of them could end up waiting here.
fn wait(result: &Receiver<Read>) -> Option<Read> {
    if rayon::current_thread_index().is_none() {
        return result.recv().ok();
    }
    loop {
        match result.try_recv() {
            Ok(read) => return Some(read),
            Err(TryRecvError::Disconnected) => return None,
            Err(TryRecvError::Empty) => {
                if rayon::yield_now() != Some(rayon::Yield::Executed) {
                    std::thread::yield_now();
                }
            }
        }
    }
}

/// One file, to have a reader see to its encoding.
struct One<'f>(&'f FileBytes);

impl Files for One<'_> {
    fn open(&self, _path: &str) -> std::io::Result<FileBytes> {
        Ok(self.0.clone())
    }
}

/// Cuts the file into pieces between its nodes. Nothing if there is anything but shapes in it.
fn cut(path: &str, bytes: &FileBytes) -> Option<Vec<Rest>> {
    let diagnostics = Diagnostics::default();
    let mut rest = Reader::open(&One(bytes), "", path, &diagnostics).ok()?.rest()?;
    let mut pieces = Vec::with_capacity(rest.bytes.len() / PIECE + 1);
    while rest.bytes.len() > PIECE + PIECE / 2 {
        let data = rest.bytes.as_slice();
        let Some(end) = end_after(data, PIECE, b"endtri").or_else(|| end_after(data, PIECE, b"endline"))
        else {
            break;
        };
        let (piece, others) = rest.split_at(end);
        pieces.push(piece);
        rest = others;
    }
    pieces.push(rest);
    pieces
        .par_iter()
        .all(|piece| only_shapes(piece.bytes.as_slice()))
        .then_some(pieces)
}

const BLANKS: &[u8] = b" \t\r\n;";

fn is_blank(byte: Option<&u8>) -> bool {
    byte.is_none_or(|byte| BLANKS.contains(byte))
}

/// The end of the next word which is the mark, from the place on.
fn end_after(data: &[u8], from: usize, mark: &[u8]) -> Option<usize> {
    let part = data.get(from..)?;
    memmem::find_iter(part, mark)
        .map(|found| (from + found, from + found + mark.len()))
        .find(|&(start, end)| {
            is_blank(start.checked_sub(1).and_then(|before| data.get(before))) && is_blank(data.get(end))
        })
        .map(|(_, end)| end)
}

/// Whether the text is a sequence of whole nodes of triangles and lines, with nothing which would need the reader to see the
/// text around: directives, parameters, quotes, comments inside of nodes. It doesn't look at the numbers.
fn only_shapes(data: &[u8]) -> bool {
    if needs_reader(data) {
        return false;
    }
    let mut pos = 0;
    loop {
        pos = after_blanks(data, pos);
        if pos >= data.len() {
            return true;
        }
        let Some((end, _)) = shape_at(data, pos) else {
            return false;
        };
        let node = data.get(pos..end).unwrap_or_default();
        if memmem::find(node, b"//").is_some() {
            return false;
        }
        pos = end;
    }
}

/// Whether there may be directives, parameters, quotes or long comments in the text.
pub(crate) fn needs_reader(data: &[u8]) -> bool {
    // the include directive in any case of its letters, but for the first
    let include = |data| {
        [b"nclude".as_slice(), b"NCLUDE"]
            .iter()
            .any(|word| memmem::find(data, word).is_some())
    };
    memchr::memchr2(b'"', b'(', data).is_some() || memmem::find(data, b"/*").is_some() || include(data)
}

/// Passes over blanks and comments from the place on.
pub(crate) fn after_blanks(data: &[u8], mut pos: usize) -> usize {
    loop {
        pos += data
            .iter()
            .skip(pos)
            .take_while(|byte| BLANKS.contains(byte))
            .count();
        let rest = data.get(pos..).unwrap_or_default();
        if !rest.starts_with(b"//") {
            return pos;
        }
        pos += memchr::memchr2(b'\n', b'\r', rest).unwrap_or(rest.len());
    }
}

/// The words between blanks.
pub(crate) fn words(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    data.split(|byte| BLANKS.contains(byte))
        .filter(|word| !word.is_empty())
}

/// The end of the node of triangles or lines which begins at the place, and whether it is of triangles. `None` if there is
/// something else.
pub(crate) fn shape_at(data: &[u8], pos: usize) -> Option<(usize, bool)> {
    let mut words = words(data.get(pos..)?);
    if !words.next()?.eq_ignore_ascii_case(b"node") {
        return None;
    }
    let kind = std::str::from_utf8(words.nth(3)?).ok()?;
    let (_, mark, of_triangles) = shape(&kind.to_ascii_lowercase())?;
    Some((end_after(data, pos, mark.as_bytes())?, of_triangles))
}

/// Chunks of a piece which were full before its end.
#[derive(Default)]
struct Full {
    triangles: Vec<Triangles>,
    lines: Vec<Lines>,
}

impl Chunks for Full {
    fn triangles(&mut self, triangles: Triangles) {
        self.triangles.push(triangles);
    }

    fn lines(&mut self, lines: Lines) {
        self.lines.push(lines);
    }
}

fn read_piece(piece: Rest, place: &Place, trackbeds: bool) -> Read {
    let diagnostics = Diagnostics::default();
    let (mut collector, mut full) = (Collector::default(), Full::default());
    let mut input = Input::new(Reader::from_rest(&NoFiles, "", piece, &diagnostics));
    while input.next() {
        if input.is("rotate") {
            // from a package, and nothing new: see `Stretch`
            input.floats("a rotation");
            continue;
        }
        if !input.is("node") {
            let found = shown(&input.word);
            input.error(format!("expected \"node\", found \"{found}\""));
            continue;
        }
        let node = Node::read(&mut input, Case::Lower);
        match shape(&input.word) {
            Some((primitive, _, true)) => {
                collector.read_triangles(&node, primitive, place, trackbeds, &mut input, &mut full);
            }
            Some((primitive, _, false)) => {
                collector.read_lines(&node, primitive, place, &mut input, &mut full);
            }
            None => input.error("a node of another kind in a file of shapes"),
        }
    }
    drop(input);
    Read {
        collector,
        full,
        diagnostics,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NODE: &str =
        "node -1 0 none triangles t 0 0 0 0 1 0 0 0 end 1 0 0 0 1 0 0 0 end 0 0 1 0 1 0 0 0 endtri\n";

    #[test]
    fn files_of_nothing_but_shapes_are_known() {
        let text = |more: &str| format!("// terrain\n{NODE}; {NODE}{more}");
        let pure = |more: &str| only_shapes(text(more).as_bytes());
        assert!(pure(""));
        assert!(pure(
            "NODE -1 0 x Line_Strip 0 0 0 1 0 0 0 1 1 1 endline // the end"
        ));
        for other in [
            "origin 1 2 3",
            "include a.scm end",
            "Include a.scm end",
            "node -1 0 none model 0 0 0 0 x none endmodel",
            "node -1 0 none triangles t 0 0 0 0 1 0 0 0",
            "node -1 0 none triangles t // endtri\n 0 0 0 0 1 0 0 0 endtri",
            "node -1 0 none triangles \"a b\" 0 0 0 0 1 0 0 0 endtri",
            "node -1 0 none triangles (p1) 0 0 0 0 1 0 0 0 endtri",
            "/* */",
            "node -1 0 none triangles t 0 xendtri",
        ] {
            assert!(!pure(other), "{other}");
        }
    }

    #[test]
    fn pieces_are_cut_between_nodes_and_know_their_lines() {
        let text = NODE.repeat(3 * PIECE / NODE.len());
        let pieces = cut("a.scm", &FileBytes::new(text.clone().into_bytes())).unwrap();
        assert!(pieces.len() > 1);
        assert_eq!(
            pieces.iter().map(|piece| piece.bytes.len()).sum::<usize>(),
            text.len()
        );
        let mut line = 1;
        for piece in pieces {
            assert_eq!(piece.line, line);
            assert!(piece.bytes.as_slice().trim_ascii().starts_with(b"node"));
            line += memchr::memchr_iter(b'\n', piece.bytes.as_slice()).count() as u32;
        }
    }
}
