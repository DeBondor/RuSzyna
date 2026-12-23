// SPDX-License-Identifier: MPL-2.0
//! `vehicle.walk.toml`: what a person knows better than the builder. Whatever stands there wins over every guess.
//!
//! The file lies beside the `.mmd` it is for, as `<name>.walk.toml`. All of it is optional but `version`. The README of the
//! crate describes every key with an example.

use crate::vehicle::{Leaf, Side};
use rsz_core::End;
use rsz_core::glam::DVec3;
use serde::Deserialize;
use std::ops::Range;
use toml::Spanned;

/// The version of the format this crate reads.
pub const VERSION: u32 = 1;
/// More entries of one kind than this are refused.
const MOST: usize = 2000;
/// A file larger than this is refused.
const LARGEST: usize = 1 << 20;

/// What is wrong with a `*.walk.toml`.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{file}:{line}: {message}")]
pub struct ConfigError {
    /// The name given to [`WalkConfig::parse`].
    pub file: String,
    /// Counted from 1.
    pub line: usize,
    /// What was expected.
    pub message: String,
}

/// Whether the builder may guess.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GuessMode {
    /// Everything the file doesn't say is guessed from the models.
    #[default]
    Auto,
    /// Surfaces come from the models, but doors, seats, ladders and gangways only from the file.
    Manual,
}

/// Which guesses are made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Guesses {
    /// Side doors, from `locations:` and the names of the submodels.
    pub doors: bool,
    /// The way into the next vehicle at each end.
    pub gangways: bool,
    /// Doors between rooms, where a thin wall parts two of them and no door is known.
    pub passages: bool,
    /// Cushions with a back and a floor in front of them.
    pub seats: bool,
    /// Steps up to the doors which are too high for the ground.
    pub ladders: bool,
    /// Walls where the floor of a room ends and the model has none.
    pub barriers: bool,
}

impl Default for Guesses {
    fn default() -> Self {
        Self {
            doors: true,
            gangways: true,
            passages: true,
            seats: true,
            ladders: true,
            barriers: true,
        }
    }
}

/// What submodels are, by name. See [`name_matches`]. When several lists match, `ignore` wins over `walls`, and that over
/// `floors`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SurfaceNames {
    /// Submodels one can stand on, where the builder would take them for a door leaf, a lamp or clutter.
    pub floors: Vec<String>,
    /// Submodels which only stand in the way.
    pub walls: Vec<String>,
    /// Submodels nobody touches.
    pub ignore: Vec<String>,
}

/// A floor the model lacks: three or four corners.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FloorPatch {
    /// In metres in the frame of the vehicle, one after the other around the edge.
    pub corners: Vec<DVec3>,
}

/// A wall the model lacks, invisible.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallPatch {
    /// One end of its foot.
    pub from: DVec3,
    /// The other end of its foot.
    pub to: DVec3,
    /// Above the foot, m.
    #[serde(default = "two")]
    pub height: f64,
}

fn two() -> f64 {
    2.0
}

/// A box in which everything of the models is cut away.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hole {
    /// The lowest corner.
    pub min: DVec3,
    /// The highest corner.
    pub max: DVec3,
}

/// What kind of door a [`DoorEntry`] is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DoorKind {
    /// For passengers, moved by the doors of the vehicle.
    #[default]
    Side,
    /// Opened by hand.
    Manual,
    /// Between rooms.
    Interior,
}

/// Which way a door faces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Facing {
    /// `+x`
    Left,
    /// `-x`
    Right,
    /// `+z`
    Front,
    /// `-z`
    Rear,
}

impl From<Side> for Facing {
    fn from(side: Side) -> Self {
        match side {
            Side::Left => Facing::Left,
            Side::Right => Facing::Right,
        }
    }
}

/// A door. Its place is `position`, or else the box of `submodels`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoorEntry {
    /// For ladders and for the lists of doors; made up when missing.
    pub name: Option<String>,
    /// How it opens.
    #[serde(default)]
    pub kind: DoorKind,
    /// The submodels which are its leaves. They don't stand in the way by themselves.
    #[serde(default)]
    pub submodels: Vec<String>,
    /// The middle of the threshold.
    pub position: Option<DVec3>,
    /// Out of the vehicle. Guessed from the place when missing.
    pub facing: Option<Facing>,
    /// Of the free way, m.
    pub width: Option<f64>,
    /// Of the free way, m.
    pub height: Option<f64>,
    /// Which way the leaf goes.
    #[serde(default)]
    pub leaf: Leaf,
}

/// The way into the next vehicle.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GangwayEntry {
    /// The end it is at.
    pub end: EndName,
    /// The middle of the threshold at the end of the vehicle.
    pub position: Option<DVec3>,
    /// Of the free way, m.
    pub width: Option<f64>,
    /// Of the free way, m.
    pub height: Option<f64>,
}

/// An end of the vehicle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EndName {
    /// `+z`
    Front,
    /// `-z`
    Rear,
}

impl From<EndName> for End {
    fn from(e: EndName) -> Self {
        match e {
            EndName::Front => End::Front,
            EndName::Rear => End::Rear,
        }
    }
}

/// A seat, or one seat for every submodel which matches.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeatEntry {
    /// Made up when missing.
    pub name: Option<String>,
    /// Without `position`, the seat is on the floor under each of these.
    #[serde(default)]
    pub submodels: Vec<String>,
    /// On the floor, under the person.
    pub position: Option<DVec3>,
    /// Degrees: 0 looks to the front of the vehicle, 90 to its left.
    pub facing: f64,
    /// The eyes above the floor.
    pub eye: Option<f64>,
    /// The cushion above the floor.
    pub cushion: Option<f64>,
    /// The number of the cab this is the driver's seat of. It takes the place of the seat the `.mmd` gives.
    pub driver: Option<u8>,
}

/// A ladder or steps climbed like one.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LadderEntry {
    /// Made up when missing.
    pub name: Option<String>,
    /// The feet on the lowest rung.
    pub bottom: DVec3,
    /// Where one stands after climbing it.
    pub top: DVec3,
    /// The name of the door which must be open to use it.
    pub door: Option<String>,
}

/// A whole `*.walk.toml`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WalkConfig {
    /// `mode`
    pub mode: GuessMode,
    /// `[guess]`
    pub guess: Guesses,
    /// `[surfaces]`
    pub surfaces: SurfaceNames,
    /// `[[floor]]`
    pub floors: Vec<FloorPatch>,
    /// `[[wall]]`
    pub walls: Vec<WallPatch>,
    /// `[[hole]]`
    pub holes: Vec<Hole>,
    /// `[[door]]`
    pub doors: Vec<DoorEntry>,
    /// Ends which are listed get this gangway instead of a guessed one.
    pub gangways: Vec<GangwayEntry>,
    /// `[[seat]]`
    pub seats: Vec<SeatEntry>,
    /// `[[ladder]]`
    pub ladders: Vec<LadderEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: Spanned<u32>,
    #[serde(default)]
    mode: GuessMode,
    #[serde(default)]
    guess: Guesses,
    #[serde(default)]
    surfaces: SurfaceNames,
    #[serde(default)]
    floor: Vec<Spanned<FloorPatch>>,
    #[serde(default)]
    wall: Vec<Spanned<WallPatch>>,
    #[serde(default)]
    hole: Vec<Spanned<Hole>>,
    #[serde(default)]
    door: Vec<Spanned<DoorEntry>>,
    #[serde(default)]
    gangway: Vec<Spanned<GangwayEntry>>,
    #[serde(default)]
    seat: Vec<Spanned<SeatEntry>>,
    #[serde(default)]
    ladder: Vec<Spanned<LadderEntry>>,
}

struct Source<'a> {
    file: &'a str,
    text: &'a str,
}

impl Source<'_> {
    fn error(&self, span: Option<Range<usize>>, message: impl Into<String>) -> ConfigError {
        let at = span.map_or(0, |s| s.start).min(self.text.len());
        ConfigError {
            file: self.file.into(),
            line: 1 + self.text.as_bytes()[..at].iter().filter(|b| **b == b'\n').count(),
            message: message.into(),
        }
    }

    fn all<T>(
        &self,
        what: &str,
        list: Vec<Spanned<T>>,
        check: impl Fn(&T) -> Result<(), String>,
    ) -> Result<Vec<T>, ConfigError> {
        if list.len() > MOST {
            return Err(self.error(
                list.get(MOST).map(Spanned::span),
                format!("more than {MOST} entries [[{what}]]"),
            ));
        }
        list.into_iter()
            .map(|entry| {
                let span = entry.span();
                let entry = entry.into_inner();
                check(&entry).map_err(|m| self.error(Some(span), format!("[[{what}]]: {m}")))?;
                Ok(entry)
            })
            .collect()
    }
}

fn place(name: &str, p: DVec3) -> Result<(), String> {
    if p.is_finite() && p.abs().max_element() <= 100.0 {
        Ok(())
    } else {
        Err(format!(
            "`{name}` must be three numbers of metres from -100 to 100"
        ))
    }
}

fn within(name: &str, v: Option<f64>, low: f64, high: f64) -> Result<(), String> {
    match v {
        Some(v) if !(low..=high).contains(&v) => {
            Err(format!("`{name}` must be from {low} to {high}, not {v}"))
        }
        _ => Ok(()),
    }
}

impl WalkConfig {
    /// Reads the text of a file. `file` is only for the message of an error.
    pub fn parse(file: &str, text: &str) -> Result<Self, ConfigError> {
        let source = Source { file, text };
        if text.len() > LARGEST {
            return Err(source.error(None, format!("the file is larger than {LARGEST} bytes")));
        }
        let f: File = toml::from_str(text).map_err(|e| source.error(e.span(), e.message()))?;
        if *f.version.get_ref() != VERSION {
            return Err(source.error(
                Some(f.version.span()),
                format!(
                    "`version` is {}, but only {VERSION} is known",
                    f.version.get_ref()
                ),
            ));
        }
        let s = &source;
        Ok(Self {
            mode: f.mode,
            guess: f.guess,
            surfaces: f.surfaces,
            floors: s.all("floor", f.floor, |p| {
                if !(3..=4).contains(&p.corners.len()) {
                    return Err(format!(
                        "`corners` must be 3 or 4 places, not {}",
                        p.corners.len()
                    ));
                }
                p.corners.iter().try_for_each(|c| place("corners", *c))
            })?,
            walls: s.all("wall", f.wall, |w| {
                place("from", w.from)?;
                place("to", w.to)?;
                within("height", Some(w.height), 0.1, 5.0)
            })?,
            holes: s.all("hole", f.hole, |h| {
                place("min", h.min)?;
                place("max", h.max)?;
                if h.min.cmplt(h.max).all() {
                    Ok(())
                } else {
                    Err("every number of `min` must be less than that of `max`".into())
                }
            })?,
            doors: s.all("door", f.door, |d| {
                if d.position.is_none() && d.submodels.is_empty() {
                    return Err("either `position` or `submodels` is needed".into());
                }
                d.position.map_or(Ok(()), |p| place("position", p))?;
                within("width", d.width, 0.4, 5.0)?;
                within("height", d.height, 1.0, 4.0)
            })?,
            gangways: s.all("gangway", f.gangway, |g| {
                g.position.map_or(Ok(()), |p| place("position", p))?;
                within("width", g.width, 0.5, 3.0)?;
                within("height", g.height, 1.0, 4.0)
            })?,
            seats: s.all("seat", f.seat, |e| {
                if e.position.is_none() && e.submodels.is_empty() {
                    return Err("either `position` or `submodels` is needed".into());
                }
                e.position.map_or(Ok(()), |p| place("position", p))?;
                within("facing", Some(e.facing), -360.0, 360.0)?;
                within("eye", e.eye, 0.5, 2.5)?;
                within("cushion", e.cushion, 0.1, 1.5)
            })?,
            ladders: s.all("ladder", f.ladder, |l| {
                place("bottom", l.bottom)?;
                place("top", l.top)?;
                if l.top.y > l.bottom.y + 0.2 {
                    Ok(())
                } else {
                    Err("`top` must be above `bottom`".into())
                }
            })?,
        })
    }

    pub(crate) fn guesses(&self) -> Guesses {
        match self.mode {
            GuessMode::Auto => self.guess,
            GuessMode::Manual => Guesses {
                doors: false,
                gangways: false,
                passages: false,
                seats: false,
                ladders: false,
                ..self.guess
            },
        }
    }
}

/// Whether the name of a submodel matches a pattern. `*` stands for anything and case doesn't matter. A name may be a path
/// of the submodel within its parents, `body/door01/glass`; then a pattern without `/` may match any of them, so that
/// a parent takes its children along.
pub fn name_matches(pattern: &str, name: &str) -> bool {
    let (pattern, name) = (pattern.to_lowercase(), name.to_lowercase());
    if pattern.contains('/') {
        glob(pattern.as_bytes(), name.as_bytes())
    } else {
        name.split('/')
            .any(|part| glob(pattern.as_bytes(), part.as_bytes()))
    }
}

/// Whether any of the patterns matches.
pub fn any_matches<S: AsRef<str>>(patterns: &[S], name: &str) -> bool {
    patterns.iter().any(|p| name_matches(p.as_ref(), name))
}

fn glob(pattern: &[u8], text: &[u8]) -> bool {
    // the usual way with one place to come back to, which takes at most pattern * text steps
    let (mut p, mut t) = (0, 0);
    let mut back: Option<(usize, usize)> = None;
    while t < text.len() {
        if pattern.get(p) == Some(&b'*') {
            back = Some((p, t));
            p += 1;
        } else if pattern.get(p) == Some(&text[t]) {
            p += 1;
            t += 1;
        } else if let Some((star, at)) = back {
            back = Some((star, at + 1));
            p = star + 1;
            t = at + 1;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == b'*')
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn reads_everything() {
        let c = WalkConfig::parse(
            "a.walk.toml",
            r#"
version = 1
[guess]
passages = false
[surfaces]
floors = ["podloga*"]
ignore = ["kwiatek"]
[[floor]]
corners = [[0, 1.2, 0], [1, 1.2, 0], [1, 1.2, 1.5]]
[[wall]]
from = [0, 1.2, 3]
to = [1, 1.2, 3]
[[hole]]
min = [0, 0, 0]
max = [1, 1, 1]
[[door]]
submodels = ["door01", "door03"]
leaf = "forward"
[[door]]
kind = "interior"
position = [0, 1.2, 8]
facing = "front"
width = 0.7
[[gangway]]
end = "front"
width = 0.8
[[seat]]
position = [0.5, 1.2, 2]
facing = 180
driver = 1
[[ladder]]
bottom = [1.6, 0.3, 9]
top = [1.1, 1.3, 9]
"#,
        )
        .unwrap();
        assert!(!c.guess.passages && c.guess.seats);
        assert_eq!((c.doors.len(), c.doors[0].leaf), (2, Leaf::Forward));
        assert_eq!(c.doors[1].kind, DoorKind::Interior);
        assert_eq!(End::from(c.gangways[0].end), End::Front);
        assert_eq!(c.walls[0].height, 2.0);
        assert_eq!(c.seats[0].driver, Some(1));
    }

    /// The example is what people copy from.
    #[test]
    fn the_example_in_the_readme_is_right() {
        let readme = include_str!("../README.md").replace('\r', "");
        let example = readme
            .split("```toml\n")
            .nth(1)
            .unwrap()
            .split("```")
            .next()
            .unwrap();
        let c = WalkConfig::parse("README.md", example).unwrap();
        let some = [
            c.floors.len(),
            c.walls.len(),
            c.holes.len(),
            c.gangways.len(),
            c.seats.len(),
            c.ladders.len(),
        ];
        assert_eq!((c.doors.len(), some), (2, [1; 6]));
        assert_eq!(c.ladders[0].door, c.doors[0].name);
    }

    #[test]
    fn says_where_and_what_is_wrong() {
        let error = |text: &str| WalkConfig::parse("x.walk.toml", text).unwrap_err();
        let e = error("version = 2\n");
        assert_eq!((e.line, e.file.as_str()), (1, "x.walk.toml"));
        let e = error("version = 1\n\n[[door]]\nwidth = 0.9\n");
        assert_eq!(e.line, 3);
        assert!(e.to_string().contains("position"), "{e}");
        let e =
            error("version = 1\n[[door]]\nposition = [0, 1, 0]\n[[door]]\nposition=[0,1,0]\nwidth = 90\n");
        assert_eq!(e.line, 4);
        assert!(e.message.contains("90"));
        assert_eq!(error("version = 1\nmoed = 'auto'\n").line, 2);
        assert_eq!(
            error("version = 1\n[[seat]]\nposition=[0,nan,0]\nfacing=0\n").line,
            2
        );
        assert!(error("").message.contains("version"));
    }

    #[test]
    fn names() {
        assert!(name_matches("door*", "Door01"));
        assert!(name_matches("*fotel*", "duzy_fotel_3"));
        assert!(!name_matches("door", "door01"));
        assert!(name_matches("door01", "pudlo/door01/szyba"));
        assert!(name_matches("pudlo/*/szyba", "pudlo/door01/szyba"));
        assert!(!name_matches("*a*b", "xxaxx"));
        assert!(name_matches("*", ""));
    }

    proptest! {
        #[test]
        fn garbage_never_panics(text in "\\PC{0,200}") {
            let _ = WalkConfig::parse("x", &text);
        }

        #[test]
        fn garbage_after_a_good_start_never_panics(
            key in "(floor|wall|hole|door|gangway|seat|ladder)",
            body in "((position|corners|min|max|from|to|width|facing|bottom|top) = [\\[\\]0-9,.\"a-z-]{0,20}\n){0,4}",
        ) {
            let _ = WalkConfig::parse("x", &format!("version = 1\n[[{key}]]\n{body}"));
        }

        #[test]
        fn globs_agree_with_a_simple_one(p in "[ab*]{0,8}", t in "[ab]{0,10}") {
            fn simple(p: &[u8], t: &[u8]) -> bool {
                match p.split_first() {
                    None => t.is_empty(),
                    Some((b'*', rest)) => (0..=t.len()).any(|i| simple(rest, &t[i..])),
                    Some((c, rest)) => t.first() == Some(c) && simple(rest, &t[1..]),
                }
            }
            prop_assert_eq!(glob(p.as_bytes(), t.as_bytes()), simple(p.as_bytes(), t.as_bytes()));
        }
    }
}
