// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TrackUneven.h, world/TrackBuckle.h
//! The options of a track which are lists of numbers in one word: `uneven 14;35`, `buckle 400;18;60`, `cwr 26;1`.

use serde::{Deserialize, Serialize};

/// The largest unevenness, mm.
const MOST_UNEVEN: f32 = 100.0;
/// The largest amplitude of a buckle, mm.
const MOST_AMPLITUDE: f32 = 1000.0;
/// The length of the main lobe of a buckle, m.
const LOBE: [f32; 2] = [4.0, 60.0];

/// How uneven a track is: the peak deviation of a rail on a chord of 10 m, mm. What isn't given follows `value`, and the
/// branch of a switch follows its main path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Uneven {
    /// All that isn't given apart.
    pub value: f32,
    /// Up and down.
    pub up: Option<f32>,
    /// To the sides.
    pub side: Option<f32>,
    /// One rail against the other. Plain tracks only.
    pub cross: Option<f32>,
    /// The dips at the joints. Plain tracks only.
    pub dip: Option<f32>,
    /// The branch of a switch.
    pub branch: Option<f32>,
    /// The branch, up and down.
    pub branch_up: Option<f32>,
    /// The branch, to the sides.
    pub branch_side: Option<f32>,
}

/// How uneven one path comes out to be, mm.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UnevenPath {
    /// Up and down.
    pub up: f32,
    /// To the sides.
    pub side: f32,
    /// One rail against the other.
    pub cross: f32,
}

/// The number at the start of a field, in the form the original takes: no blank and no "+" before it.
fn leading_number(field: &str) -> Option<f32> {
    if field.starts_with(|c: char| c == '+' || c.is_whitespace()) {
        return None;
    }
    let (value, _) = rsz_text::leading_f64(field)?;
    let value = value as f32;
    value.is_finite().then_some(value)
}

/// The numbers of a list; nothing for one left out or unreadable.
fn fields<const COUNT: usize>(text: &str) -> [Option<f32>; COUNT] {
    let mut fields = text.split(';').map(leading_number);
    [(); COUNT].map(|()| fields.next().flatten())
}

impl Uneven {
    /// Of a plain track `value;up;side;cross;dip`, of a switch `main;branch;main up;main side;branch up;branch side`.
    pub fn from_attribute(text: &str, switch: bool) -> Self {
        let [value, a, b, c, d, e] =
            fields::<6>(text).map(|field| field.map(|mm| mm.clamp(0.0, MOST_UNEVEN)));
        let value = value.unwrap_or_default();
        match switch {
            true => Self {
                value,
                branch: a,
                up: b,
                side: c,
                branch_up: d,
                branch_side: e,
                ..Self::default()
            },
            false => Self {
                value,
                up: a,
                side: b,
                cross: c,
                dip: d,
                ..Self::default()
            },
        }
    }

    /// What it comes to on a path: 0, or 1 for the branch of a switch. `plain` is false for a switch.
    pub fn path(&self, plain: bool, path: usize) -> UnevenPath {
        let main = UnevenPath {
            up: self.up.unwrap_or(self.value),
            side: self.side.unwrap_or(self.value),
            cross: if plain {
                self.cross.unwrap_or(self.value)
            } else {
                0.0
            },
        };
        if path != 1 {
            return main;
        }
        UnevenPath {
            up: self.branch_up.or(self.branch).unwrap_or(main.up),
            side: self.branch_side.or(self.branch).unwrap_or(main.side),
            ..main
        }
    }
}

/// The side a track is bent to, looking from its start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(missing_docs)]
pub enum Side {
    Left,
    Right,
}

/// A track the heat has bent.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Buckle {
    /// Of the main lobe, mm. 0 straightens the track.
    pub amplitude: f32,
    /// Of the main lobe, m. Not given: by the shape of the track.
    pub length: Option<f32>,
    /// Metres from the start of the track. Not given: drawn.
    pub centre: Option<f32>,
    /// Not given: to the outside of the curve.
    pub side: Option<Side>,
}

impl Buckle {
    pub(crate) fn new(
        amplitude: Option<f32>,
        length: Option<f32>,
        centre: Option<f32>,
        side: Option<f32>,
    ) -> Self {
        Self {
            amplitude: amplitude.unwrap_or_default().clamp(0.0, MOST_AMPLITUDE),
            length: length.filter(|m| *m > 0.0).map(|m| m.clamp(LOBE[0], LOBE[1])),
            centre: centre.filter(|m| *m >= 0.0),
            side: side.and_then(|side| match side {
                side if side > 0.0 => Some(Side::Right),
                side if side < 0.0 => Some(Side::Left),
                _ => None,
            }),
        }
    }

    /// `amplitude;length;centre;side`. Nothing when it has no amplitude.
    pub fn from_attribute(text: &str) -> Option<Self> {
        let [amplitude, length, centre, side] = fields(text);
        let buckle = Self::new(amplitude, length, centre, side);
        (buckle.amplitude > 0.0).then_some(buckle)
    }
}

/// How well a track holds its welded rail.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BedGrade {
    /// Concrete sleepers, full ballast, consolidated.
    Good,
    /// In between.
    #[default]
    Average,
    /// Timber sleepers, or ballast missing.
    Weak,
}

/// The state of a continuous welded rail.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeldedRail {
    /// The temperature at which nothing presses on it, degrees Celsius.
    pub neutral: f32,
    /// How well the track holds it.
    pub grade: BedGrade,
    /// The track was worked on lately, which makes it weak whatever the grade.
    pub worked: bool,
}

impl Default for WeldedRail {
    fn default() -> Self {
        Self {
            neutral: 26.0,
            grade: BedGrade::Average,
            worked: false,
        }
    }
}

impl WeldedRail {
    /// `neutral temperature;grade 0 to 2;worked 0 or 1`.
    pub fn from_attribute(text: &str) -> Self {
        let [neutral, grade, worked] = fields(text);
        let usual = Self::default();
        Self {
            neutral: neutral.map_or(usual.neutral, |t| t.clamp(-20.0, 60.0)),
            grade: match grade.map(f32::round) {
                None => usual.grade,
                Some(grade) if grade <= 0.0 => BedGrade::Good,
                Some(grade) if grade >= 2.0 => BedGrade::Weak,
                Some(_) => BedGrade::Average,
            },
            worked: worked.is_some_and(|worked| worked > 0.0),
        }
    }
}
