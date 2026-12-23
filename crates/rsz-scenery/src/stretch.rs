// SPDX-License-Identifier: MPL-2.0
//! The shapes in the text of a package, so that many threads can read them.
//!
//! The text files keep their terrain apart, but a package has everything in one text, in the order of the includes. So it is
//! looked through for stretches of nothing but shapes as the reading comes to them.

use memchr::{memchr, memmem};
use rayon::prelude::*;
use rsz_core::glam::Vec3;
use rsz_text::leading_f64;

use crate::terrain::{after_blanks, needs_reader, shape_at, words};

/// About how much text one thread takes at once. If there is a broken node in it, all of it is left to the one reader.
const PART: usize = 1024 * 1024;
/// About how much text is looked through at once.
const STRETCH: usize = 64 * 1024 * 1024;

const ROTATE: &[u8] = b"rotate ";

/// What was found.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Stretch {
    /// The ends of the parts which can be read each on its own, one after another from the start of the text.
    pub parts: Vec<usize>,
    /// How far the text was looked through: there is no use in asking again before that place.
    pub seen: usize,
}

impl Stretch {
    /// How much of the text the parts are.
    pub fn taken(&self) -> usize {
        self.parts.last().copied().unwrap_or(0)
    }

    /// Looks for the shapes the text begins with. `rotation` is the one which is set there: a package sets it anew ahead of each
    /// run of statements, and as long as it stays the same the shapes go on. Fewer than `least` bytes of them are only passed over.
    pub fn find(text: &[u8], rotation: Vec3, least: usize) -> Self {
        let mut parts = ends(text, rotation);
        let seen = parts.last().copied().unwrap_or(0);
        if seen < least {
            // this is asked at each statement of a package, so it mustn't wake the other threads for nothing
            return Self {
                parts: Vec::new(),
                seen,
            };
        }
        let begins = std::iter::once(0).chain(parts.iter().copied());
        let whole: Vec<bool> = begins
            .zip(&parts)
            .collect::<Vec<_>>()
            .into_par_iter()
            .map(|(begin, end)| text.get(begin..*end).is_some_and(only_whole_shapes))
            .collect();
        let broken = whole.iter().position(|whole| !whole);
        let last_seen = broken.unwrap_or(parts.len().saturating_sub(1));
        let seen = parts.get(last_seen).copied().unwrap_or(0);
        parts.truncate(broken.unwrap_or(parts.len()));
        Self { parts, seen }
    }
}

/// Where the shapes can be cut, up to the first other thing.
fn ends(text: &[u8], rotation: Vec3) -> Vec<usize> {
    let mut ends = Vec::new();
    // the line which sets the rotation, once it was read: it is written the same way each time
    let mut known: &[u8] = &[];
    let (mut pos, mut begin, mut end) = (0, 0, 0);
    while end < STRETCH {
        pos = after_blanks(text, pos);
        let rest = text.get(pos..).unwrap_or_default();
        if !known.is_empty() && rest.starts_with(known) {
            pos += known.len();
        } else if rest.starts_with(ROTATE) {
            let line = memchr(b'\n', &rest[..rest.len().min(200)]).map(|end| &rest[..=end]);
            let Some(line) = line.filter(|line| sets(line, rotation)) else {
                break;
            };
            known = line;
        } else if let Some((after, _)) = shape_at(text, pos) {
            (pos, end) = (after, after);
            if end - begin >= PART {
                ends.push(end);
                begin = end;
            }
        } else {
            break;
        }
    }
    if begin < end {
        ends.push(end);
    }
    ends
}

/// Whether the line sets the rotation to this one, to the bit.
fn sets(line: &[u8], rotation: Vec3) -> bool {
    let number = |word: &[u8]| {
        let (number, rest) = leading_f64(std::str::from_utf8(word).ok()?)?;
        rest.is_empty().then_some((number as f32).to_bits())
    };
    let numbers: Option<Vec<u32>> = words(line).skip(1).map(number).collect();
    numbers.is_some_and(|numbers| numbers == rotation.to_array().map(f32::to_bits))
}

/// Whether each node of the part has as many words as it needs. One with a word too few takes some of the nodes after it along,
/// and only who reads them one after another knows how many.
fn only_whole_shapes(part: &[u8]) -> bool {
    if needs_reader(part) {
        return false;
    }
    let mut pos = 0;
    loop {
        pos = after_blanks(part, pos);
        let rest = part.get(pos..).unwrap_or_default();
        if rest.is_empty() {
            return true;
        }
        if rest.starts_with(ROTATE) {
            // it is the right one, or the part would have ended ahead of it
            pos += memchr(b'\n', rest).unwrap_or(rest.len());
            continue;
        }
        let Some((end, of_triangles)) = shape_at(part, pos) else {
            return false;
        };
        let node = part.get(pos..end).unwrap_or_default();
        if memmem::find(node, b"//").is_some() || !is_whole(node, of_triangles) {
            return false;
        }
        pos = end;
    }
}

/// Whether the word which ends the node is where the reader looks for it.
fn is_whole(node: &[u8], of_triangles: bool) -> bool {
    let mut words = words(node).skip(5);
    if !of_triangles {
        // the colour and the width, three numbers for each point, and the end
        let count = words.count();
        return count >= 5 && (count - 5).is_multiple_of(3);
    }
    if words
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case(b"material"))
    {
        words.find(|word| word.eq_ignore_ascii_case(b"endmaterial"));
        // the name comes after it
        words.next();
    }
    // eight numbers for each vertex, and one word after them
    let count = words.count();
    count > 0 && count.is_multiple_of(9)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NODE: &str =
        "node -1 0 none triangles t 0 0 0 0 1 0 0 0 end 1 0 0 0 1 0 0 0 end 0 0 1 0 1 0 0 0 endtri\n";
    const TURNED: Vec3 = Vec3::new(0.0, 90.5, 0.0);

    fn found(text: &str) -> (Vec<usize>, usize) {
        let Stretch { parts, seen } = Stretch::find(text.as_bytes(), TURNED, 1);
        (parts, seen)
    }

    #[test]
    fn shapes_go_on_until_something_else_comes() {
        let line = "node 500 0 x lines 1 2 3 0.5 0 0 0 1 1 1 endline ";
        let lit = NODE.replace(" t ", " material ambient: 1 2 3 endmaterial t ");
        let shapes = format!("// a run\n{NODE}\nrotate 0 90.5 0\n{line}\nrotate 0 90.5 0\n{lit}");
        let end = shapes.trim_end().len();
        for after in [
            "",
            "rotate 0 90.5 0\n",
            "rotate 0 90 0\nnode",
            "origin 1 2 3\n",
            "node -1 0 none model 1 2 3 0 a.t3d none endmodel",
            "node -1 0 none triangles t 0 0 0",
            "include a.scm end",
        ] {
            assert_eq!(found(&format!("{shapes}{after}")), (vec![end], end), "{after}");
        }
        for (other, goes_on) in [
            ("rotate 0 90.5 0\n", true),
            ("firstinit", false),
            ("rotate 1 90.5 0\n", false),
        ] {
            assert_eq!(found(&format!("{other} {NODE}")).1 > 0, goes_on, "{other}");
        }
        assert_eq!(
            Stretch::find(NODE.as_bytes(), TURNED, NODE.len()),
            Stretch {
                parts: Vec::new(),
                seen: NODE.len() - 1
            }
        );
        let other_turn = Stretch::find(format!("rotate -0 90.5 0\n{NODE}").as_bytes(), TURNED, 1);
        assert_eq!(other_turn, Stretch::default());
    }

    #[test]
    fn broken_nodes_are_left_to_the_reader_with_what_is_near_them() {
        for broken in [
            NODE.replace("endtri", "null"),
            NODE.replacen(" 1 0 0 0 end", " 1 0 0 end", 1),
            NODE.replace("t 0 0", "t endtri 0"),
            NODE.replace(" t ", " \"a b\" "),
            NODE.replace(" t ", " (p1) "),
            NODE.replace(" end ", " // end\n "),
            "node 1 0 x lines 1 2 3 0.5 0 0 0 1 1 endline ".to_owned(),
            "node -1 0 none triangles t endtri\n".to_owned(),
        ] {
            let (parts, seen) = found(&format!("{NODE}{broken}{NODE}"));
            assert!(parts.is_empty() && seen > NODE.len(), "{broken}");
        }
        // the parts before it are good
        let many = NODE.repeat(5 * PART / 2 / NODE.len());
        let broken = NODE.replace("endtri", "null");
        let text = format!("{many}{broken}{many}");
        let (parts, seen) = found(&text);
        assert_eq!(parts.len(), 2);
        assert!(parts[1] > 2 * PART && seen > many.len() && seen < many.len() + 2 * PART);
        assert_eq!(found(&many).0.len(), 3);
        assert!(text[..parts[0]].ends_with("endtri") && text[..seen].ends_with("endtri"));
    }
}
