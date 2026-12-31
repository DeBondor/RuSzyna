// SPDX-License-Identifier: MPL-2.0
//! The shapes of templates, read once and placed as often as the templates are used.
//!
//! A bush or a tree in an `.inc` file may stand in a scenery a hundred thousand times, each time with other parameters for its place and
//! its turn, and with only a few textures or sizes. Its triangles are the same for each choice of the parameters which appear inside the
//! node, and reading their numbers each time is what takes long. From the second use of a file on, each node of triangles is taken out of
//! the text for that choice of its parameters, and a word with its number stands there instead. What comes out is the same to the bit as
//! if the text were read again, and so are the lines all entries say they are from.
//!
//! The original does something like it in the cache of its shapes (`scene/prefabblocks.cpp`), not when it reads the text.

use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use rsz_text::{Diagnostics, FileBytes, Files, Reader};

use crate::geometry::{Primitive, TemplateShape, read_template_shape};
use crate::input::Input;
use crate::terrain::shape;

/// Stands in a text for a shape which was read already, before its number. No text written by anybody begins a word so.
pub(super) const MARK: &str = "\u{1}shape";
/// UTF-8 byte order mark.
const BOM: &[u8] = b"\xEF\xBB\xBF";
/// The files looked through may have so many bytes together.
const MOST_BYTES: usize = 256 << 20;
/// And their shapes so many triangles, about 70 MB. The files met after that are read each time.
const MOST_TRIANGLES: usize = 500_000;
/// Shorter texts are read about as fast as they are looked up.
const LEAST_BYTES: usize = 200;
/// The most parameter combinations kept for one template file.
const MOST_VARIANTS: usize = 2048;
/// If this many combinations of a file have no repeat at all (e.g. coordinates inside its vertices), stop caching it.
const MOST_UNIQUE: usize = 64;

/// One file in memory, preserving its raw bytes and encoding.
struct OneFile<'a>(&'a str, FileBytes);

impl Files for OneFile<'_> {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        if path == self.0 {
            Ok(self.1.clone())
        } else {
            Err(io::Error::new(io::ErrorKind::NotFound, path))
        }
    }
}

/// Whether `haystack` contains `needle` (ASCII lowercase) regardless of ASCII case.
fn contains_ascii_ignore_case(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

/// A `node ... endtri` span in a template file.
struct NodeSpan {
    from: usize,
    to: usize,
    lines: usize,
    /// Whether this node uses any `(pN)` parameter.
    parameterized: bool,
}

/// A template file scanned once, with its shortened texts cached by the parameters its triangle nodes read.
struct FilePlan {
    raw: FileBytes,
    nodes: Vec<NodeSpan>,
    /// 1-based parameter indices referenced inside any taken triangle node, sorted and deduplicated.
    params: Vec<usize>,
    /// Shortened text per choice of `params`. `None` means this combination had a fault and is read as usual.
    variants: HashMap<String, Option<FileBytes>>,
    /// How many times a cached variant was reused.
    hits: usize,
}

/// A file which was met.
enum Known {
    /// Once.
    Once,
    /// There is nothing in it to be read only once.
    Plain,
    /// Scanned and ready to serve shortened texts.
    Planned(FilePlan),
}

/// The files with shapes which don't change from use to use.
#[derive(Default)]
pub(super) struct Templates {
    files: HashMap<String, Known>,
    shapes: Vec<Arc<TemplateShape>>,
    bytes: usize,
    triangles: usize,
    /// Reusable lookup key so cache hits allocate nothing.
    key: String,
}

impl Templates {
    /// The text to read in the place of a file which begins a statement, and the size of the file itself. None: read the file.
    pub fn take(&mut self, files: &dyn Files, path: &str, parameters: &[String]) -> Option<(FileBytes, u64)> {
        let needs_plan = match self.files.get(path) {
            None => {
                self.files.insert(path.to_owned(), Known::Once);
                return None;
            }
            Some(Known::Once) => true,
            Some(Known::Plain) => return None,
            Some(Known::Planned(_)) => false,
        };
        if needs_plan {
            let plan = files.open(path).ok().and_then(|bytes| self.plan(path, bytes));
            let known = plan.map_or(Known::Plain, Known::Planned);
            self.files.insert(path.to_owned(), known);
        }
        let Some(Known::Planned(plan)) = self.files.get_mut(path) else {
            return None;
        };
        if !fill_key(&mut self.key, &plan.params, parameters) {
            return None;
        }
        let size = plan.raw.len() as u64;
        if let Some(cached) = plan.variants.get(&self.key) {
            plan.hits += 1;
            return cached.clone().map(|text| (text, size));
        }
        if plan.variants.len() >= MOST_UNIQUE && plan.hits == 0 {
            self.files.insert(path.to_owned(), Known::Plain);
            return None;
        }
        if plan.variants.len() >= MOST_VARIANTS || self.triangles >= MOST_TRIANGLES {
            return None;
        }
        let shortened = shorten_variant(path, plan, parameters, &mut self.shapes, &mut self.triangles);
        plan.variants.insert(self.key.clone(), shortened.clone());
        shortened.map(|text| (text, size))
    }

    /// The shape of a number.
    pub fn shape(&self, number: &str) -> Option<Arc<TemplateShape>> {
        self.shapes.get(number.parse::<usize>().ok()?).cloned()
    }

    fn plan(&mut self, path: &str, bytes: FileBytes) -> Option<FilePlan> {
        let raw = bytes.as_slice();
        if raw.len() < LEAST_BYTES
            || self.bytes + raw.len() > MOST_BYTES
            || self.triangles >= MOST_TRIANGLES
            || raw.contains(&1)
        {
            return None;
        }
        self.bytes += raw.len();
        let (nodes, params) = scan_nodes(path, &bytes);
        if nodes.is_empty() {
            return None;
        }
        Some(FilePlan {
            raw: bytes,
            nodes,
            params,
            variants: HashMap::new(),
            hits: 0,
        })
    }
}

/// Fills `key` with the parameter values referenced by the template's triangle nodes.
/// Returns `false` if any referenced parameter value could expand randomly or from an outer frame.
fn fill_key(key: &mut String, params: &[usize], parameters: &[String]) -> bool {
    key.clear();
    if params.is_empty() {
        return true;
    }
    // Without parameters on this include, `(pN)` would be substituted by an outer frame, which we don't see here.
    if parameters.is_empty() {
        return false;
    }
    for &number in params {
        if let Some(value) = number.checked_sub(1).and_then(|index| parameters.get(index)) {
            if value.contains(['[', '"', '\u{1}', '(', '\0']) {
                return false;
            }
            key.push_str(value);
        } else {
            key.push('\u{2}');
        }
        key.push('\0');
    }
    true
}

/// Builds a shortened template text for one parameter combination.
fn shorten_variant(
    path: &str,
    plan: &FilePlan,
    parameters: &[String],
    shapes: &mut Vec<Arc<TemplateShape>>,
    triangles: &mut usize,
) -> Option<FileBytes> {
    let raw = plan.raw.as_slice();
    let mut short = Vec::with_capacity(256);
    let mut copied = 0;
    let mut replaced = false;
    for span in &plan.nodes {
        if span.parameterized && parameters.is_empty() {
            continue;
        }
        let Some(shape) = read_node(path, &plan.raw, span.from, span.to, parameters) else {
            continue;
        };
        if *triangles + shape.triangles() > MOST_TRIANGLES {
            break;
        }
        *triangles += shape.triangles();
        short.extend_from_slice(&raw[copied..span.from]);
        // the number and what follows are in the line the end of the node is in
        short.extend_from_slice(format!(" {MARK}{} {} ", "\n".repeat(span.lines), shapes.len()).as_bytes());
        copied = span.to;
        shapes.push(Arc::new(shape));
        replaced = true;
    }
    if !replaced {
        return None;
    }
    short.extend_from_slice(&raw[copied..]);
    Some(FileBytes::new(short))
}

/// Collects every `(pN)` parameter index referenced in `node`. Returns `None` if `node` contains a `(` that isn't a valid `(pN)`.
fn node_params(node: &[u8]) -> Option<Vec<usize>> {
    let mut params = Vec::new();
    let mut i = 0;
    while i < node.len() {
        if node[i] != b'(' {
            i += 1;
            continue;
        }
        let kind = node.get(i + 1)?;
        if !matches!(kind, b'p' | b'P') {
            return None;
        }
        let start = i + 2;
        let close = node[start..].iter().position(|&byte| byte == b')')?;
        let digits = &node[start..start + close];
        if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let number = std::str::from_utf8(digits).ok()?.parse::<usize>().ok()?;
        if number == 0 {
            return None;
        }
        params.push(number);
        i = start + close + 1;
    }
    params.sort_unstable();
    params.dedup();
    Some(params)
}

/// Where the nodes of triangles in a text begin and end which may be taken out, and which parameters they reference.
fn scan_nodes(path: &str, bytes: &FileBytes) -> (Vec<NodeSpan>, Vec<usize>) {
    let raw = bytes.as_slice();
    let (files, faults) = (OneFile(path, bytes.clone()), Diagnostics::default());
    let Ok(reader) = Reader::open(&files, "", path, &faults) else {
        return (Vec::new(), Vec::new());
    };
    let mut reader = reader.keep_includes();
    let place = |reader: &Reader<'_>| raw.len() - reader.rest().map_or(0, |rest| rest.bytes.len());
    let mut found = Vec::new();
    let mut all_params = Vec::new();
    let mut at = place(&reader);
    while let Some(token) = reader.token() {
        let is_node = token.text == "node";
        let end_of_word = place(&reader);
        let prev = std::mem::replace(&mut at, end_of_word);
        if !is_node {
            continue;
        }
        // start at the keyword itself, leaving any comment before it untouched
        let from = [end_of_word.checked_sub(4), end_of_word.checked_sub(5)]
            .into_iter()
            .flatten()
            .find(|&start| {
                start >= prev
                    && raw
                        .get(start..start + 4)
                        .is_some_and(|word| word.eq_ignore_ascii_case(b"node"))
            })
            .unwrap_or(prev);
        // the ranges and the name
        for _ in 0..3 {
            reader.token();
        }
        let end = match reader.token().and_then(|token| shape(token.text)) {
            Some((_, end, true)) => end,
            _ => {
                at = place(&reader);
                continue;
            }
        };
        let is_whole = reader.skip_until(end);
        at = place(&reader);
        let node = &raw[from..at];
        // a name in quotes, a random set and an include in the middle of the numbers are left to the reader
        let is_plain = !node.iter().any(|byte| matches!(byte, b'"' | b'['))
            && !contains_ascii_ignore_case(node, b"include");
        if is_whole
            && is_plain
            && node.len() >= LEAST_BYTES
            && let Some(params) = node_params(node)
        {
            let lines = node.iter().filter(|&&byte| byte == b'\n').count();
            let parameterized = !params.is_empty();
            all_params.extend(params);
            found.push(NodeSpan {
                from,
                to: at,
                lines,
                parameterized,
            });
        }
    }
    all_params.sort_unstable();
    all_params.dedup();
    (found, all_params)
}

/// Reads a node on its own. None for one with anything to be told of: it is told at each use then, as ever.
fn read_node(
    path: &str,
    bytes: &FileBytes,
    from: usize,
    to: usize,
    parameters: &[String],
) -> Option<TemplateShape> {
    let raw = bytes.as_slice();
    let (empty, faults) = (rsz_text::MemoryFiles::default(), Diagnostics::default());
    let slice = bytes.slice(from..to);
    let one = OneFile(path, slice);
    let reader = if raw.starts_with(BOM) {
        let text = std::str::from_utf8(&raw[from..to]).ok()?;
        Reader::from_text(&empty, "", path, text, &faults)
    } else {
        Reader::open(&one, "", path, &faults).ok()?
    };
    let reader = if parameters.is_empty() {
        reader
    } else {
        reader.with_parameters(parameters.to_vec())
    };
    let mut input = Input::new(reader);
    input.next();
    let node = crate::Node::read(&mut input, rsz_text::Case::Lower);
    let (primitive, _, _): (Primitive, _, _) = shape(&input.word)?;
    let lines_before = raw[..from].iter().filter(|&&byte| byte == b'\n').count() as u32;
    let shape = read_template_shape(&node, primitive, &mut input, lines_before)?;
    faults.is_empty().then_some(shape)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUSH: &str = "// a bush\norigin (p1) (p2) (p3)\nrotate 0 (p4) 0\n\
        node 500 0 none triangles bush\n 0.25 0 0 0 1 0 0 0 end\n 1 0 0.5 0 1 0 1 0 end\n 0 1.125 0 0 1 0 0 1 endtri\n\
        node -1 0 none triangles (p5)\n 0.50 0 0 0 1 0 0 0 end\n 1 0 0 0 1 0 1 0 end\n 0 1 0 0 1 0 0 1 endtri\n\
        node -1 0 none model 0 0 0 0 (p6) none endmodel\nendorigin\n                                                                   ";

    #[test]
    fn a_file_is_shortened_from_its_second_use_on_and_keeps_its_lines() {
        let mut files = rsz_text::MemoryFiles::default();
        let pad = "0".repeat(120);
        let long = BUSH
            .replace("0.25", &format!("0.25{pad}"))
            .replace("1.125", &format!("1.125{pad}"))
            .replace("0.50", &format!("0.50{pad}"));
        files.insert("bush.inc", long.clone());
        let mut templates = Templates::default();
        let params = |mat: &str| {
            ["1", "2", "3", "45", mat, "m.t3d"]
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        assert!(templates.take(&files, "bush.inc", &params("grass")).is_none());
        let (short, size) = templates
            .take(&files, "bush.inc", &params("grass"))
            .expect("the second use");
        assert_eq!(size, long.len() as u64);
        let short = std::str::from_utf8(short.as_slice()).unwrap().to_owned();
        // both the plain node and the parameterized one are replaced
        assert!(short.contains(MARK) && !short.contains("(p5)") && !short.contains("0.2500"));
        let line = |text: &str, word: &str| text[..text.find(word).unwrap()].matches('\n').count();
        assert_eq!(line(&short, "endmodel"), line(&long, "endmodel"));
        assert_eq!(templates.shape("0").unwrap().triangles(), 1);
        assert_eq!(
            templates.shape("1").unwrap().surface().material.as_deref(),
            Some("grass")
        );
        assert!(templates.shape("2").is_none() && templates.shape("x").is_none());
        // a different material gets its own shape, and nothing is read from disk again
        files.insert("bush.inc", "");
        assert!(templates.take(&files, "bush.inc", &params("moss")).is_some());
        assert_eq!(
            templates.shape("3").unwrap().surface().material.as_deref(),
            Some("moss")
        );
    }

    #[test]
    fn non_ascii_comments_and_bom_are_kept() {
        let pad = "0".repeat(200);
        let body = format!(
            "node -1 0 none triangles grass 0.{pad} 0 0 0 1 0 0 0 end 1 0 0 0 1 0 1 0 end 0 1 0 0 1 0 0 1 endtri\n"
        );
        // Windows-1250 Polish comment before the node
        let mut win1250 = b"// \xBF\xF3\xB3ta trawa\n".to_vec();
        win1250.extend_from_slice(body.as_bytes());
        let mut files = rsz_text::MemoryFiles::default();
        files.insert("cp1250.inc", win1250.clone());
        let mut templates = Templates::default();
        assert!(templates.take(&files, "cp1250.inc", &[]).is_none());
        let (short, size) = templates.take(&files, "cp1250.inc", &[]).expect("shortened");
        assert_eq!(size, win1250.len() as u64);
        assert!(short.as_slice().starts_with(b"// \xBF\xF3\xB3ta trawa\n"));
        assert_eq!(templates.shape("0").unwrap().triangles(), 1);

        // UTF-8 BOM right before the node
        let mut bom = BOM.to_vec();
        bom.extend_from_slice(body.as_bytes());
        files.insert("bom.inc", bom.clone());
        assert!(templates.take(&files, "bom.inc", &[]).is_none());
        let (short, size) = templates.take(&files, "bom.inc", &[]).expect("shortened");
        assert_eq!(size, bom.len() as u64);
        assert!(short.as_slice().starts_with(BOM));
        assert_eq!(templates.shape("1").unwrap().triangles(), 1);
    }

    #[test]
    fn what_has_a_fault_is_left_to_the_reader() {
        let pad = "0".repeat(200);
        let node = |numbers: &str| format!("node -1 0 none triangles grass {numbers} endtri\n// {pad}\n");
        let good = format!("0.{pad} 0 0 0 1 0 0 0 end 1 0 0 0 1 0 1 0 end 0 1 0 0 1 0 0 1");
        for (text, taken) in [
            (node(&good), true),
            (node(&good.replace("end 1", "end x")), false),
            // without an area, and with a vertex too many
            (node(&good.replace("end 0 1 0", "end 2 0 0")), false),
            (node(&format!("{good} end 0 0 0 0 1 0 0 0")), false),
            (node(&good).replace("endtri", "endmodel"), false),
            (node(&good).replace("grass", "Include"), false),
            (node(&good).replace("grass", "(bad)"), false),
            (node(&good).replace("grass", "\u{1}shape"), false),
        ] {
            let mut files = rsz_text::MemoryFiles::default();
            files.insert("a.inc", text.clone());
            let mut templates = Templates::default();
            assert!(templates.take(&files, "a.inc", &[]).is_none());
            assert_eq!(templates.take(&files, "a.inc", &[]).is_some(), taken, "{text}");
        }
    }
}
