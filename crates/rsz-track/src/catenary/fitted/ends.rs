// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp, world/catenary_span.cpp
//! The ends of cords: thimbles with their crimps or clips, and a rope wound round the messenger. In the axes of a bracket.

use std::f64::consts::PI;

use rsz_core::glam::DVec3;
use rsz_core::math::{acos, atan2, cos, hypot, sin};

use super::super::cantilever::Placed;

/// The clamp on a messenger through which the rope of a pull-off goes on to the next track.
pub(super) const PASS_CLAMP: &str = "5640-01";
/// Up to this radius a cord of copper has the small thimble, metres; from the other one on a steel rope has its own.
const SMALL_ROPE: f64 = 0.0027;
const STEEL_ROPE: f64 = 0.004;
/// Between the two clips of a steel rope.
const CLIP_GAP: f64 = 0.07;
/// The crimp: its place behind the tip of the thimble, its length, and the radius of the cord its model is for.
const CRIMP: [f64; 3] = [0.015, 0.020, 0.002];
/// The end of the cord which sticks out of the crimp.
const TAIL: f64 = 0.06;
/// The radius of a messenger, the pad on it, and how far behind it the first clip is.
const WRAP: [f64; 3] = [0.007, 0.0015, 0.045];

/// An end of a cord.
#[derive(Clone, Copy, Debug)]
pub(super) struct End {
    /// The middle of the eye.
    pub eye: DVec3,
    /// From the eye into the cord.
    pub into: DVec3,
    /// Across the cord in the plane of the thimble.
    pub side: DVec3,
}

impl End {
    /// The thimble stands upright; one of an upright cord stands across the track.
    pub fn at(eye: DVec3, into: DVec3) -> Self {
        let into = into.normalize_or(DVec3::NEG_Z);
        let up = if into.z.abs() > 0.95 { DVec3::Y } else { DVec3::Z };
        Self {
            eye,
            into,
            side: (up - into * up.dot(into)).normalize(),
        }
    }

    /// The same one with the thimble in the plane of a way.
    pub fn beside(mut self, way: DVec3) -> Self {
        let side = way - self.into * way.dot(self.into);
        if side.length() > 1e-6 {
            self.side = side.normalize();
        }
        self
    }

    fn fitting(&self, part: &str, at: DVec3, scale: f64) -> Placed {
        let back = -self.into;
        let (x, y) = (self.side, back.cross(self.side));
        let mut placed = Placed::new("cord_fitting", part, at.to_array());
        placed.rotation = [x.x, y.x, back.x, x.y, y.y, back.y, x.z, y.z, back.z];
        placed.scale = [scale; 3];
        placed
    }
}

/// What a cord has at its ends.
#[derive(Clone, Copy, Debug)]
pub(super) struct Style {
    /// From the middle of the eye to the tip of the thimble, and how wide the cord goes round it.
    pub tip: f64,
    pub bend: f64,
    /// The thickness of the thimble.
    pub width: f64,
    pub thimble: &'static str,
    /// What holds the end: clips of this kind, or a crimp.
    pub clip: Option<&'static str>,
}

impl Style {
    /// Of a cord of a radius.
    pub fn of(rope: f64, steel: bool) -> Self {
        let (tip, bend, width, thimble, clip) = if steel && rope >= STEEL_ROPE {
            (0.05315, 0.024, 0.016, "6305-01", Some("5290-01"))
        } else if rope > SMALL_ROPE {
            (0.0325, 0.0145, 0.012, "6301-02", None)
        } else {
            (0.0237, 0.010, 0.009, "6301-01", None)
        };
        Self {
            tip,
            bend,
            width,
            thimble,
            clip,
        }
    }

    /// How much of a cord an end takes.
    pub fn reserve(&self) -> f64 {
        crimp_at(self.tip) + 0.07 + if self.clip.is_some() { CLIP_GAP } else { 0.0 }
    }
}

fn crimp_at(tip: f64) -> f64 {
    tip + CRIMP[0] + 0.5 * CRIMP[1]
}

/// The way of a cord from its loose end round the thimble and back to where the cord goes on.
fn round(end: &End, rope: f64, tip: f64, bend: f64) -> Vec<DVec3> {
    const STEPS: u32 = 10;
    let at = |a: f64, b: f64| end.eye + end.side * a - end.into * b;
    let strand = rope * 1.05;
    let past = crimp_at(tip) + 0.5 * CRIMP[1];
    // the tangents from the tip to the circle about the eye
    let right = atan2(-tip, strand) + acos((bend / hypot(strand, tip)).min(1.0));
    let left = PI - right;
    let mut points = vec![at(-strand, -(past + TAIL)), at(-strand, -tip)];
    points.extend((0..=STEPS).map(|step| {
        let angle = left + (right - left) * f64::from(step) / f64::from(STEPS);
        at(bend * cos(angle), bend * sin(angle))
    }));
    points.extend([
        at(strand, -tip),
        at(strand, -(past + 0.005)),
        at(0.0, -(past + 0.06)),
    ]);
    points
}

/// A thimble with its cord, from the loose end to where the cord goes on.
pub(super) fn thimble(end: &End, rope: f64, style: &Style, fittings: &mut Vec<Placed>) -> Vec<DVec3> {
    let mut points = round(end, rope, style.tip, style.bend);
    if !style.thimble.is_empty() {
        fittings.push(end.fitting(style.thimble, end.eye, 1.0));
    }
    let crimp = crimp_at(style.tip);
    let Some(clip) = style.clip else {
        fittings.push(end.fitting("6311-01", end.eye + end.into * crimp, (rope / CRIMP[2]).max(1.0)));
        return points;
    };
    // the strands of a steel rope lie side by side for longer, and the end is past the second clip
    let last = points.len() - 1;
    points[last - 1] += end.into * CLIP_GAP;
    points[last] += end.into * CLIP_GAP;
    points[0] += end.into * (CLIP_GAP + 0.02);
    fittings.extend([crimp, crimp + CLIP_GAP].map(|at| end.fitting(clip, end.eye + end.into * at, 1.0)));
    points
}

/// The end of the rope of a pull-off on the messenger: wound round it and held to itself by two clips. The points begin where the rope
/// comes from.
pub(super) fn on_messenger(end: DVec3, from: DVec3, rope: f64, fittings: &mut Vec<Placed>) -> Vec<DVec3> {
    let toward = from - end;
    if toward.length() < 1e-6 {
        return Vec::new();
    }
    let frame = End::at(end, toward);
    let frame = frame.beside(DVec3::X.cross(frame.into));
    let [messenger, pad, tip] = WRAP;
    let style = Style {
        tip,
        bend: messenger + pad + rope,
        width: 0.0,
        thimble: "",
        clip: Some("5270-03"),
    };
    let mut points = thimble(&frame, rope, &style, fittings);
    points.reverse();
    points
}
