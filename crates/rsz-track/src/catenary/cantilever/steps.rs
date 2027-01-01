// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_cantilever.cpp
//! The steps of an assembly as the data says them, with their expressions taken apart once at reading.

use super::parse::to_number;

/// A term of an expression.
#[derive(Clone, Debug, PartialEq)]
pub struct Term {
    /// It is taken away.
    pub minus: bool,
    /// A number...
    pub number: Option<f64>,
    /// ...or the name of a value.
    pub name: String,
}

/// An argument of a step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Word {
    /// As written, without the mark of a role which may be missing.
    pub text: String,
    /// The role may be missing.
    pub optional: bool,
    /// Of a point on a line: the line.
    pub line: Option<String>,
    /// The terms of the expression, or of the place on that line.
    pub terms: Vec<Term>,
}

/// What a step does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Op {
    Point,
    Shift,
    Side,
    Line,
    Hang,
    HangAt,
    HangTo,
    Tangent,
    Level,
    Across,
    Project,
    Limit,
    Export,
    AtLeast,
    Window,
    Anchor,
    Chain,
    Place,
    Roll,
    Flip,
    Snap,
    Platform,
    Tee,
    TeeBar,
    Stretch,
    Vee,
    ArmRopes,
    ArmCords,
    SetArms,
    HangArms,
    Registration,
    Repeat,
    EndRepeat,
}

/// A step of an assembly.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// What it does.
    pub op: Op,
    /// With what.
    pub words: Vec<Word>,
    /// Of `repeat`: the step after its `endrepeat`.
    pub end: usize,
}

/// A step by its name, and its arguments: n a new name, p a point (a name, or a line@expression), l a line, e an expression, E the same
/// or "-", r a role, R a role or "-", d a direction, a an axis of a part at rest, i a count, k a word of the step itself.
fn signature(op: &str) -> Option<(Op, &'static str)> {
    Some(match op {
        "point" => (Op::Point, "np"),
        "shift" => (Op::Shift, "npee"),
        "side" => (Op::Side, "nlee"),
        "line" => (Op::Line, "npk"),
        "hang" => (Op::Hang, "rpp"),
        "hangat" => (Op::HangAt, "rp"),
        "hangto" => (Op::HangTo, "rplne"),
        "tangent" => (Op::Tangent, "nppen"),
        "level" => (Op::Level, "lnpe"),
        "across" => (Op::Across, "lnpe"),
        "project" => (Op::Project, "lnpee"),
        "limit" => (Op::Limit, "lnee"),
        "export" => (Op::Export, "p"),
        "atleast" => (Op::AtLeast, "lne"),
        "window" => (Op::Window, "lnEE"),
        "anchor" => (Op::Anchor, "nper"),
        "chain" => (Op::Chain, "lnpeernEeE"),
        "place" => (Op::Place, "rpda"),
        "roll" => (Op::Roll, "rR"),
        "flip" => (Op::Flip, "r"),
        "snap" => (Op::Snap, "lnrn"),
        "platform" => (Op::Platform, "ppp"),
        "tee" => (Op::Tee, "ppp"),
        "tee_bar" => (Op::TeeBar, "pppn"),
        "stretch" => (Op::Stretch, "rppa"),
        "vee" => (Op::Vee, "rppea"),
        "armropes" => (Op::ArmRopes, "rp"),
        "armcords" => (Op::ArmCords, "rrpe"),
        "setarms" => (Op::SetArms, "rp"),
        "hangarms" => (Op::HangArms, "rrrlp"),
        "registration" => (Op::Registration, ""),
        "repeat" => (Op::Repeat, "ip"),
        "endrepeat" => (Op::EndRepeat, ""),
        _ => return None,
    })
}

impl Step {
    /// A step from the words after its name, and how many of them it took.
    pub(super) fn read(name: &str, words: &[&str]) -> Result<(Self, usize), String> {
        let (op, mut kinds) = signature(name).ok_or_else(|| format!("unknown step \"{name}\""))?;
        if op == Op::Line {
            kinds = match words.get(2) {
                Some(&"toward") => "npkp",
                Some(&"dir") => "npkee",
                Some(&"along") => "npkl",
                Some(how) => {
                    return Err(format!(
                        "step \"line\": expected \"toward\", \"dir\" or \"along\" instead of \"{how}\""
                    ));
                }
                None => "npk",
            };
        }
        let given = words
            .get(..kinds.len())
            .ok_or_else(|| format!("step \"{name}\": missing arguments"))?;
        let words = kinds.bytes().zip(given).map(|(kind, text)| {
            Word::read(kind, text).ok_or_else(|| format!("step \"{name}\": bad argument \"{text}\""))
        });
        let step = Self {
            op,
            words: words.collect::<Result<_, _>>()?,
            end: 0,
        };
        Ok((step, kinds.len()))
    }
}

fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.'))
}

impl Word {
    fn read(kind: u8, text: &str) -> Option<Self> {
        let mut word = Self {
            text: text.to_owned(),
            ..Self::default()
        };
        let good = match kind {
            b'k' => true,
            b'n' | b'l' => is_name(text),
            b'R' => text == "-" || is_name(text),
            b'E' if text == "-" => true,
            b'e' | b'E' => {
                word.terms = terms(text)?;
                true
            }
            b'r' => {
                if let Some(role) = text.strip_prefix('?') {
                    (word.text, word.optional) = (role.to_owned(), true);
                }
                is_name(&word.text)
            }
            b'p' => match text.split_once('@') {
                None => is_name(text),
                Some((line, place)) => {
                    word.terms = terms(place)?;
                    word.line = Some(line.to_owned());
                    is_name(line)
                }
            },
            b'd' => is_name(text.strip_prefix('-').unwrap_or(text)),
            b'a' => matches!(text, "+y" | "-y" | "+z" | "-z"),
            b'i' => {
                word.terms = terms(text)?;
                to_number(text).is_some_and(|count| count >= 1.0)
            }
            _ => false,
        };
        good.then_some(word)
    }
}

/// An expression taken apart: terms with + and - between them, without spaces.
pub(super) fn terms(text: &str) -> Option<Vec<Term>> {
    let bytes = text.as_bytes();
    let mut terms = Vec::new();
    let mut minus = bytes.first() == Some(&b'-');
    let mut start = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    loop {
        let first = bytes.get(start)?;
        // the sign of an exponent doesn't end a number
        let exponent = |at: usize| matches!(bytes[at - 1], b'e' | b'E') && first.is_ascii_digit();
        let end = (start + 1..bytes.len()).find(|&at| matches!(bytes[at], b'+' | b'-') && !exponent(at));
        let end = end.unwrap_or(bytes.len());
        let name = text.get(start..end)?;
        let number = to_number(name);
        if number.is_none() && (first.is_ascii_digit() || *first == b'.') {
            return None;
        }
        terms.push(Term {
            minus,
            number,
            name: name.to_owned(),
        });
        if end >= bytes.len() {
            return Some(terms);
        }
        minus = bytes[end] == b'-';
        start = end + 1;
    }
}
