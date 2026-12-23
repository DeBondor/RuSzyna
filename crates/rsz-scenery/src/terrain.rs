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
use crate::ground::{GroundShapes, Region, read_square};
use crate::input::{Input, shown};
use crate::place::Place;
use crate::sources::{LargeFile, read_rest};
use crate::stretch::Stretch;

/// A smaller file is read in its turn.
const LARGE: usize = 256 * 1024;
/// About how much text one thread takes at once.
const PIECE: usize = 4 * 1024 * 1024;
/// How many pieces of a file are looked through at once.
const PIECES_AT_ONCE: usize = 8;
/// How much text may wait to be read, or to be put together. Bounds the memory.
const MOST_WAITING: usize = 128 * 1024 * 1024;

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
    included_from: Arc<[Location]>,
}

/// How a file of shapes is to be read.
#[derive(Clone)]
pub(crate) struct Wish {
    /// What moves it.
    pub place: Place,
    /// The trackbeds of switches are wanted.
    pub trackbeds: bool,
    /// The includes which led to it, the nearest first.
    pub included_from: Arc<[Location]>,
    /// Otherwise it is only passed over.
    pub wanted: bool,
}

/// What became of a file given to the threads.
pub(crate) enum Taken {
    /// It has nothing but shapes.
    All,
    /// It has something else; this is left of it to be read, on the line it belongs to.
    Up(FileBytes),
}

/// The files being read by other threads.
#[derive(Default)]
pub(crate) struct Terrain {
    jobs: VecDeque<Job>,
    waiting: usize,
    stopped: Arc<AtomicBool>,
    /// The faults of the finished pieces, each with the includes which led to its file.
    faults: Vec<(Diagnostics, Arc<[Location]>)>,
}

impl Drop for Terrain {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
    }
}

impl Terrain {
    /// Gives the file to the threads if there is nothing but shapes in it. Otherwise it is left to the caller.
    pub fn take(&mut self, path: &str, bytes: &FileBytes, wish: &Wish) -> bool {
        if bytes.len() < LARGE {
            return false;
        }
        let Some(pieces) = cut(path, bytes) else {
            return false;
        };
        for piece in pieces.into_iter().filter(|_| wish.wanted) {
            self.start(piece, wish);
        }
        true
    }

    /// Gives the shapes the file begins with to the threads, piece by piece as they come from the disk. What is finished goes to
    /// the collector meanwhile, so that little of the file lies in memory at any time.
    pub fn take_parts(
        &mut self,
        path: &str,
        file: &mut dyn LargeFile,
        wish: &Wish,
        collector: &mut Collector,
        chunks: &mut dyn Chunks,
    ) -> std::io::Result<Taken> {
        let name: Arc<str> = path.into();
        let mut parts = Parts::default();
        // with the mark of its encoding a file is read whole, for the mark holds for all of it
        if file.size() >= 3 && file.read_at(0, 3)? == b"\xEF\xBB\xBF" {
            let bytes = FileBytes::new(read_rest(file, 0)?);
            return Ok(match self.take(path, &bytes, wish) {
                true => Taken::All,
                false => Taken::Up(bytes),
            });
        }
        loop {
            let pieces = parts.next(file, &name)?;
            if pieces.is_empty() {
                return Ok(Taken::All);
            }
            let pure: Vec<bool> = pieces
                .par_iter()
                .map(|piece| only_shapes(piece.rest.bytes.as_slice()))
                .collect();
            for (piece, pure) in pieces.into_iter().zip(pure) {
                if !pure {
                    let rest = read_rest(file, piece.offset)?;
                    return Ok(Taken::Up(on_line(piece.rest.line, rest)));
                }
                if wish.wanted {
                    self.start(piece.rest, wish);
                }
            }
            self.collect(false, collector, chunks);
        }
    }

    /// Reads an `.sbt` file, a few squares at a time.
    pub fn take_region(
        &mut self,
        path: &str,
        region: &mut Region,
        collector: &mut Collector,
        chunks: &mut dyn Chunks,
    ) -> Result<(), crate::ground::GroundError> {
        const AT_ONCE: u64 = 64 * 1024 * 1024;
        let squares = region.squares().to_vec();
        let mut squares = squares.iter().peekable();
        while squares.peek().is_some() {
            let (mut size, mut contents) = (0, Vec::new());
            while let Some(square) =
                squares.next_if(|square| contents.is_empty() || size + u64::from(square.size()) <= AT_ONCE)
            {
                size += u64::from(square.size());
                contents.push(region.read_bytes(square)?);
            }
            let read: Vec<_> = contents
                .into_par_iter()
                .map(|content| read_square(&content))
                .collect();
            for shapes in read {
                add_ground(path, &shapes?, collector, chunks);
            }
        }
        Ok(())
    }

    /// Gives the shapes to the threads which the text of a package goes on with, if there are many. Tells how much of the text
    /// that is, and how far it was looked through: there is no use in asking again before that place.
    pub fn take_stretch(&mut self, mut rest: Rest, wish: &Wish) -> (usize, usize) {
        if rest.bytes.len() < LARGE {
            return (0, rest.bytes.len());
        }
        let stretch = Stretch::find(rest.bytes.as_slice(), wish.place.rotation(), LARGE);
        if stretch.taken() < LARGE {
            return (0, stretch.seen);
        }
        let mut begin = 0;
        for &end in stretch.parts.iter().filter(|_| wish.wanted) {
            let (piece, others) = rest.split_at(end - begin);
            self.start(piece, wish);
            (rest, begin) = (others, end);
        }
        (stretch.taken(), stretch.seen)
    }

    /// Has a thread read the piece.
    fn start(&mut self, piece: Rest, wish: &Wish) {
        let (sender, result) = sync_channel(1);
        self.waiting += piece.bytes.len();
        self.jobs.push_back(Job {
            result,
            size: piece.bytes.len(),
            included_from: Arc::clone(&wish.included_from),
        });
        let (place, trackbeds) = (wish.place, wish.trackbeds);
        let stopped = Arc::clone(&self.stopped);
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
                self.faults.push((read.diagnostics, job.included_from));
            }
        }
    }

    /// Reports the faults of the pieces, in the order of the text.
    pub fn report(&mut self, diagnostics: &Diagnostics) {
        for (faults, from) in self.faults.drain(..) {
            for mut fault in faults.take() {
                fault.included_from.extend(from.iter().cloned());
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

/// Gives the shapes of a square of a binary file to the collector.
pub(crate) fn add_ground(
    path: &str,
    shapes: &GroundShapes,
    collector: &mut Collector,
    chunks: &mut dyn Chunks,
) {
    let at = Location::new(path, 0);
    for shape in &shapes.triangles {
        collector.add_vertices(&shape.surface, shape.origin, &shape.vertices, &at, chunks);
    }
    for lines in &shapes.lines {
        collector.add_points(lines.look, lines.origin, &lines.points, &at, chunks);
    }
}

/// A part of a file from the end of one node to the end of another.
struct PartOfFile {
    rest: Rest,
    offset: u64,
}

/// Cuts a file between its nodes as it is read.
#[derive(Default)]
struct Parts {
    /// How much was read, and what of it comes before the next piece.
    read: u64,
    carried: Vec<u8>,
    lines: u32,
}

impl Parts {
    /// The next pieces; none at the end of the file.
    fn next(&mut self, file: &mut dyn LargeFile, name: &Arc<str>) -> std::io::Result<Vec<PartOfFile>> {
        let mut pieces = Vec::with_capacity(PIECES_AT_ONCE);
        while pieces.len() < PIECES_AT_ONCE && (self.read < file.size() || !self.carried.is_empty()) {
            let offset = self.read - self.carried.len() as u64;
            let left = file.size() - self.read;
            let size = usize::try_from(left).unwrap_or(usize::MAX).min(PIECE);
            let block = file.read_at(self.read, size)?;
            self.read += block.len() as u64;
            let mut piece = std::mem::take(&mut self.carried);
            piece.reserve_exact(block.len());
            piece.extend(block);
            if self.read < file.size() {
                // without an end of a node in it this isn't a file of shapes, and the piece won't be taken for one
                if let Some(end) = last_end(&piece) {
                    self.carried = piece.split_off(end);
                }
            }
            let line = self.lines + 1;
            self.lines += memchr::memchr_iter(b'\n', &piece).count() as u32;
            let bytes = FileBytes::new(piece);
            let rest = Reader::open(&One(&bytes), "", name, &Diagnostics::default())?.rest();
            if let Some(mut rest) = rest {
                rest.line = line;
                pieces.push(PartOfFile { rest, offset });
            }
        }
        Ok(pieces)
    }
}

/// The end of the last node of triangles or lines in the text. A mark in a comment doesn't count, for the text can't be cut there.
fn last_end(data: &[u8]) -> Option<usize> {
    let last = |mark: &[u8]| {
        memmem::rfind_iter(data, mark).find_map(|start| {
            let end = start + mark.len();
            let line = memchr::memrchr(b'\n', &data[..start]).map_or(0, |line| line + 1);
            let whole = is_blank(start.checked_sub(1).and_then(|before| data.get(before)))
                // whether a word goes on after the block isn't known
                && data.get(end).is_some_and(|byte| BLANKS.contains(byte))
                && memmem::find(&data[line..start], b"//").is_none();
            whole.then_some(end)
        })
    };
    last(b"endtri").max(last(b"endline"))
}

/// The text after so many empty lines, for a reader which counts them.
fn on_line(line: u32, text: Vec<u8>) -> FileBytes {
    let before = line.saturating_sub(1) as usize;
    if before == 0 {
        return FileBytes::new(text);
    }
    let mut lines = Vec::with_capacity(before + text.len());
    lines.resize(before, b'\n');
    lines.extend(text);
    FileBytes::new(lines)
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

    /// Reads the file in parts and gives the lines and the lengths of the pieces, and what is left of it.
    fn parts(text: &str) -> (Vec<(u32, usize)>, Option<String>) {
        let mut file = FileBytes::new(text.as_bytes().to_vec());
        let (mut parts, mut pieces) = (Parts::default(), Vec::new());
        loop {
            let more = parts.next(&mut file, &"a.scm".into()).unwrap();
            if more.is_empty() {
                return (pieces, None);
            }
            for piece in more {
                if !only_shapes(piece.rest.bytes.as_slice()) {
                    let rest = read_rest(&mut file, piece.offset).unwrap();
                    let rest = on_line(piece.rest.line, rest);
                    return (pieces, Some(String::from_utf8(rest.as_slice().to_vec()).unwrap()));
                }
                pieces.push((piece.rest.line, piece.rest.bytes.len()));
            }
        }
    }

    #[test]
    fn a_file_is_read_in_parts_up_to_the_first_other_thing() {
        let count = 5 * PIECE / 2 / NODE.len();
        let many = NODE.repeat(count);
        let (pieces, rest) = parts(&many);
        assert_eq!((pieces.len(), rest), (3, None));
        assert_eq!(pieces.iter().map(|(_, length)| length).sum::<usize>(), many.len());
        let mut line = 1;
        for (at, length) in &pieces {
            assert_eq!(*at, line);
            line += (length / NODE.len()) as u32;
        }
        // the line of what comes after is the one it has in the file
        let (pieces, rest) = parts(&format!("{many}origin 1 2 3\n{NODE}"));
        let rest = rest.unwrap();
        assert_eq!(pieces.len(), 2);
        assert_eq!(
            rest.lines().position(|line| line.starts_with("origin")),
            Some(count)
        );
        // a small file with something else in it is left whole
        let (pieces, rest) = parts("origin 1 2 3 node\n");
        assert_eq!((pieces.len(), rest.as_deref()), (0, Some("origin 1 2 3 node\n")));
        assert_eq!(parts(""), (vec![], None));
    }

    #[test]
    fn a_file_is_never_cut_in_a_comment_or_in_a_word() {
        assert_eq!(last_end(b"node x endtri node"), Some(13));
        assert_eq!(last_end(b"endline // old endtri "), Some(7));
        assert_eq!(last_end(b"endtri\nxendtri endlines"), Some(6));
        assert_eq!(last_end(b"node endtri"), None);
        let old = format!("// a comment with endtri in it\n{NODE}");
        let count = 3 * PIECE / old.len();
        let (pieces, rest) = parts(&old.repeat(count));
        assert_eq!(rest, None);
        assert_eq!(
            pieces.iter().map(|(_, length)| length).sum::<usize>(),
            count * old.len()
        );
    }
}
