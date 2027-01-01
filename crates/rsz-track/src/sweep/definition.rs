// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Sweep.h, world/Sweep.cpp (sweep_node::import_from)
//! What a scenery says of a model laid along a curve.

use rsz_core::glam::DVec3;
use rsz_scenery::Stretch;

use crate::words::{Words, shown};

/// The most parameters of a template. The original has no such limit.
const MOST_PARAMETERS: i32 = 1000;

/// What of the model comes at the offset, sideways.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SideAnchor {
    /// The origin of the model.
    #[default]
    Origin,
    /// Its side facing the curve.
    Near,
    /// The other side.
    Far,
    /// The middle between the two.
    Centre,
    /// The [`point`](SweepDefinition::point).
    Point,
}

/// What of the model comes at the offset, upwards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HeightAnchor {
    /// The origin of the model.
    #[default]
    Origin,
    /// Its bottom.
    Bottom,
    /// Its top.
    Top,
    /// The top of the side facing the curve.
    Edge,
    /// The [`point`](SweepDefinition::point).
    Point,
}

/// A model laid along a curve: copies of it bent to follow the curve end to end, or set along it at even steps.
///
/// `node <max> <min> <name> sweep <model> <skin> [<property> <values>]... piece <a path as of a track>... endsweep`
#[derive(Clone, Debug, PartialEq)]
pub struct SweepDefinition {
    /// The model, or a template (`.inc`) which places some.
    pub model: String,
    /// The skin of the model. None: it has none.
    pub skin: Option<String>,
    /// The copies are bent and lie end to end; otherwise they stand at even steps.
    pub bend: bool,
    /// The length of a copy along the curve, or the step between two, metres. 0: the length of the model.
    pub step: f64,
    /// Where the copies begin, metres along the curve.
    pub from: f64,
    /// Where they end. Below 0: at the end of the curve.
    pub to: f64,
    /// How far to the right of the curve they are, metres.
    pub lateral: f64,
    /// How far up, metres.
    pub height: f64,
    /// The model lies along its x axis, not its z one.
    pub along_x: bool,
    /// The model goes the other way.
    pub flip: bool,
    /// Its sides are swapped.
    pub mirror: bool,
    /// Bent copies lean with the cant.
    pub tilt: bool,
    /// The model is turned so that its -x side, or -z of one laid along x, faces the curve.
    pub face: bool,
    /// The offset grows with the structure gauge in curves.
    pub widen: bool,
    /// As `widen`, and the height is that of the plane of the rail heads carried on to the edge.
    pub platform: bool,
    /// What the template is given.
    pub parameters: Vec<String>,
    /// What comes at the offset sideways.
    pub side_anchor: SideAnchor,
    /// What comes at the offset upwards.
    pub height_anchor: HeightAnchor,
    /// A point of the model, in its own space, for the anchors.
    pub point: DVec3,
    /// The scale of the model along its own axes.
    pub scale: DVec3,
    /// The curve.
    pub pieces: Vec<Stretch>,
}

impl Default for SweepDefinition {
    fn default() -> Self {
        Self {
            model: String::new(),
            skin: None,
            bend: true,
            step: 0.0,
            from: 0.0,
            to: -1.0,
            lateral: 0.0,
            height: 0.0,
            along_x: false,
            flip: false,
            mirror: false,
            tilt: false,
            face: true,
            widen: false,
            platform: false,
            parameters: Vec::new(),
            side_anchor: SideAnchor::Origin,
            height_anchor: HeightAnchor::Origin,
            point: DVec3::ZERO,
            scale: DVec3::ONE,
            pieces: Vec::new(),
        }
    }
}

impl SweepDefinition {
    /// Reads the words after `sweep`, moved by the offset of the place.
    pub(crate) fn read(words: &mut Words<'_>, offset: DVec3) -> Self {
        let mut own = Self {
            model: words.file("the model"),
            skin: words.name("the skin").map(|skin| skin.replace('\\', "/")),
            ..Self::default()
        };
        while let Some(property) = words.next() {
            if !(own.flag(&property)
                || own.of_model(&property, words)
                || own.of_place(&property, words, offset))
            {
                words.problem(format!("unknown property \"{}\"", shown(&property)));
            }
        }
        own
    }

    /// The properties given by their names alone.
    fn flag(&mut self, property: &str) -> bool {
        match property {
            "flip" => self.flip = true,
            "mirror" => self.mirror = true,
            "tilt" => self.tilt = true,
            "noface" => self.face = false,
            "widen" => self.widen = true,
            "platform" => self.platform = true,
            _ => return false,
        }
        true
    }

    /// How the model lies, is turned and sized.
    fn of_model(&mut self, property: &str, words: &mut Words<'_>) -> bool {
        match property {
            "mode" => self.bend = words.word("the mode") != "repeat",
            "axis" => self.along_x = words.word("the axis") == "x",
            "parameters" => {
                let count = words.whole("the count of the parameters").min(MOST_PARAMETERS);
                self.parameters = (0..count)
                    .map_while(|_| words.next_kept())
                    .map(str::to_owned)
                    .collect();
            }
            "anchor" => {
                let unknown = |words: &mut Words<'_>, anchor: &str| {
                    let anchor = shown(anchor);
                    words.problem(format!("unknown anchor \"{anchor}\", the origin is taken"));
                };
                let side = words.word("the anchor of the side");
                self.side_anchor = match side.as_str() {
                    "near" => SideAnchor::Near,
                    "far" => SideAnchor::Far,
                    "centre" => SideAnchor::Centre,
                    "point" => SideAnchor::Point,
                    // an entry which ends here is told already
                    "origin" | "" => SideAnchor::Origin,
                    _ => {
                        unknown(words, &side);
                        SideAnchor::Origin
                    }
                };
                let height = words.word("the anchor of the height");
                self.height_anchor = match height.as_str() {
                    "bottom" => HeightAnchor::Bottom,
                    "top" => HeightAnchor::Top,
                    "edge" => HeightAnchor::Edge,
                    "point" => HeightAnchor::Point,
                    "origin" | "" => HeightAnchor::Origin,
                    _ => {
                        unknown(words, &height);
                        HeightAnchor::Origin
                    }
                };
            }
            "point" => self.point = words.point("the point of the model"),
            "scale" => self.scale = words.point("the scale"),
            _ => return false,
        }
        true
    }

    /// The curve, and where along and beside it the copies go.
    fn of_place(&mut self, property: &str, words: &mut Words<'_>, offset: DVec3) -> bool {
        match property {
            "step" => self.step = words.number("the step"),
            "range" => [self.from, self.to] = [(); 2].map(|()| words.number("the range")),
            "offset" => [self.lateral, self.height] = [(); 2].map(|()| words.number("the offset")),
            "piece" => self.pieces.push(words.stretch(offset)),
            _ => return false,
        }
        true
    }

    /// Whether the gauge along the curve matters.
    pub(super) fn is_set_back(&self) -> bool {
        self.widen || self.platform
    }

    /// The side of the curve the copies are on: 0 the right one, 1 the left one, as the original numbers them for its gauge.
    pub(super) fn side(&self) -> usize {
        usize::from(self.lateral >= 0.0)
    }

    /// A vector of the space of the model as the copies have it: along the curve, across it, up.
    pub(super) fn axes(&self, vector: DVec3) -> DVec3 {
        let needs_flip = if self.along_x {
            self.lateral < 0.0
        } else {
            self.lateral > 0.0
        };
        let mut result = if self.along_x {
            DVec3::new(vector.x, vector.z, vector.y)
        } else {
            DVec3::new(vector.z, -vector.x, vector.y)
        };
        if self.flip != (self.face && needs_flip) {
            (result.x, result.y) = (-result.x, -result.y);
        }
        if self.mirror {
            result.y = -result.y;
        }
        result
    }
}
