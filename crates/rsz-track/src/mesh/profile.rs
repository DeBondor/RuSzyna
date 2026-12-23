// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Track.cpp
//! The profiles across a track or a road: +x is to the right of who goes along it, +y up.

use rsz_core::glam::Vec3;
use rsz_scenery::TrackKind;
use rsz_text::leading_f64;

use super::Vertex;
use crate::num::{cos32, sin32};
use crate::track::Track;

/// The most points of a profile of a rail which are read.
pub const MOST_POINTS: usize = 4096;

/// The profile of the original for when there is no file: a rail, then a blade. x, y, the normal and the place on the texture.
#[rustfmt::skip]
const DEFAULT: [[f32; 5]; 24] = [
    [ 0.111, -0.180,  1.000,  0.000, 0.00],
    [ 0.046, -0.150,  0.707,  0.707, 0.15],
    [ 0.044, -0.050,  0.707, -0.707, 0.25],
    [ 0.073, -0.038,  0.707, -0.707, 0.35],
    [ 0.072, -0.010,  0.707,  0.707, 0.40],
    [ 0.052, -0.000,  0.000,  1.000, 0.45],
    [ 0.020, -0.000,  0.000,  1.000, 0.55],
    [ 0.000, -0.010, -0.707,  0.707, 0.60],
    [-0.001, -0.038, -0.707, -0.707, 0.65],
    [ 0.028, -0.050, -0.707, -0.707, 0.75],
    [ 0.026, -0.150, -0.707,  0.707, 0.85],
    [-0.039, -0.180, -1.000,  0.000, 1.00],
    // 1 mm wider than it was, so that the textures don't cover one another
    [ 0.010, -0.180,  1.000,  0.000, 0.00],
    [ 0.010, -0.155,  1.000,  0.000, 0.15],
    [ 0.010, -0.070,  1.000,  0.000, 0.25],
    [ 0.010, -0.040,  1.000,  0.000, 0.35],
    [ 0.010, -0.010,  1.000,  0.000, 0.40],
    [ 0.010, -0.000,  0.707,  0.707, 0.45],
    [ 0.000, -0.000,  0.707,  0.707, 0.55],
    [ 0.000, -0.010, -1.000,  0.000, 0.60],
    [ 0.000, -0.040, -1.000,  0.000, 0.65],
    [ 0.000, -0.070, -1.000,  0.000, 0.75],
    [ 0.000, -0.155, -0.707,  0.707, 0.85],
    [-0.040, -0.180, -1.000,  0.000, 1.00],
];

/// The profile of a rail and of a blade, from the inner edge of the head: `models/tory/railprofile_<name>.txt`.
#[derive(Clone, Debug, PartialEq)]
pub struct RailProfile {
    pub(super) rail: Vec<Vertex>,
    pub(super) blade: Vec<Vertex>,
}

impl Default for RailProfile {
    fn default() -> Self {
        Self::of(DEFAULT.into_iter()).unwrap_or(Self {
            rail: Vec::new(),
            blade: Vec::new(),
        })
    }
}

/// The sine and the cosine of a cant.
type Turn = (f32, f32);

fn turn(roll: f32) -> Turn {
    (sin32(roll), cos32(roll))
}

fn turned(x: f32, y: f32, (sin, cos): Turn) -> Vec3 {
    Vec3::new(x * cos + y * sin, -x * sin + y * cos, 0.0)
}

impl RailProfile {
    fn of(points: impl Iterator<Item = [f32; 5]>) -> Option<Self> {
        let point = |[x, y, nx, ny, u]: [f32; 5]| Vertex::new(x, y, Vec3::new(nx, ny, 0.0), u);
        let points: Vec<_> = points.take(MOST_POINTS).map(point).collect();
        let half = points.len() / 2;
        (half > 0).then(|| Self {
            rail: points[..half].to_vec(),
            blade: points[half..2 * half].to_vec(),
        })
    }

    /// Reads a profile: points of five numbers each (x, y, the normal and the place on the texture), the first half of them of
    /// the rail and the second half of the blade. None when there isn't a point of each: the original takes the
    /// [`Default`] one then.
    pub fn parse(text: &str) -> Option<Self> {
        let mut numbers = Vec::new();
        let mut rest = text;
        while !rest.is_empty() && numbers.len() < 5 * MOST_POINTS {
            // what is commented out goes for a blank
            let line = rest.find("//").map(|at| (at, "\n"));
            let block = rest.find("/*").map(|at| (at, "*/"));
            let (code, after) = match line.into_iter().chain(block).min() {
                Some((at, end)) => {
                    let comment = &rest[at + 2..];
                    let after = comment.find(end).map_or("", |stop| &comment[stop + end.len()..]);
                    (&rest[..at], after)
                }
                None => (rest, ""),
            };
            let words = code.split([' ', '\t', '\r', '\n', ';', ',', '{', '}']);
            // what isn't a number is a zero in the original
            numbers.extend(
                (words.filter(|word| !word.is_empty()))
                    .map(|word| leading_f64(word).map_or(0.0, |(number, _)| number as f32)),
            );
            rest = after;
        }
        Self::of(numbers.as_chunks::<5>().0.iter().copied())
    }

    /// The height of the rail, metres: the ballast is that much under its top.
    pub fn height(&self) -> f32 {
        self.rail.first().map_or(0.0, |foot| foot.position.y.abs())
    }

    /// The rails of a track, the right one and the left one, each from the outer edge of the foot; with their profile at the
    /// end after that at the start, if the two differ. `next` is the gauge at the end.
    pub(super) fn rails(&self, track: &Track, next: Option<f32>) -> [Vec<Vertex>; 2] {
        let rolls = rolls(track);
        let widths = [track.width, next.unwrap_or(track.width)];
        // those of a switch are the same all along
        let ends = if track.kind != TrackKind::Switch && super::canted(track) {
            2
        } else {
            1
        };
        let mut both = [Vec::new(), Vec::new()];
        for (roll, width) in rolls.into_iter().zip(widths).take(ends) {
            let (turn, half) = (turn(roll), 0.5 * width.abs());
            for (side, sign) in both.iter_mut().zip([1.0, -1.0]) {
                let point = |point: &Vertex| Vertex {
                    position: turned(sign * (half + point.position.x), point.position.y, turn),
                    normal: turned(sign * point.normal.x, point.normal.y, turn),
                    uv: point.uv,
                };
                side.extend(self.rail.iter().map(point));
                if sign < 0.0 {
                    let end = side.len();
                    side[end - self.rail.len()..].reverse();
                }
            }
        }
        both
    }

    /// The blades of a switch, the right one and the left one, with the profile of a rail after that of the tip.
    pub(super) fn blades(&self, track: &Track) -> [Vec<Vertex>; 2] {
        let half = 0.5 * track.width.abs();
        let mut both = [Vec::new(), Vec::new()];
        for (roll, shape) in rolls(track).into_iter().zip([&self.blade, &self.rail]) {
            let turn = turn(roll);
            for (side, sign) in both.iter_mut().zip([1.0, -1.0]) {
                let point = |point: &Vertex| Vertex {
                    position: turned(sign * (half + point.position.x), point.position.y, turn),
                    // the original doesn't turn these
                    normal: Vec3::new(sign * point.normal.x, point.normal.y, 0.0),
                    uv: point.uv,
                };
                side.extend(shape.iter().map(point));
                if sign < 0.0 {
                    let end = side.len();
                    side[end - shape.len()..].reverse();
                }
            }
        }
        both
    }
}

/// The cant the profiles of a track are made at, at its start and at its end, radians. Of a switch the mean of all the ends.
pub(super) fn rolls(track: &Track) -> [f32; 2] {
    if track.kind == TrackKind::Switch {
        let mut sum = 0.0;
        for path in track.paths.iter().take(2) {
            let [start, end] = path.rolls();
            sum += start + end;
        }
        return [0.25 * sum; 2];
    }
    track.path(0).rolls()
}

/// What the scenery says of the ballast or of the shoulders of a track: the height, the width and the width of the slope.
fn sizes(track: &Track) -> (f32, f32, f32) {
    let (width, slope) = track
        .look
        .as_ref()
        .map_or((0.9, 0.9), |look| (look.width, look.slope));
    (track.bed_height(), width, slope)
}

/// The ballast, from its right foot to its left one, with the profile at the end after that at the start if they differ.
/// `length` is that of the texture.
pub(super) fn bed(
    track: &Track,
    previous: Option<&Track>,
    next: Option<&Track>,
    rail: f32,
    length: f32,
) -> Vec<Vertex> {
    let switch = track.kind == TrackKind::Switch;
    let own = if switch {
        previous.or(next).unwrap_or(track)
    } else {
        track
    };
    // its own gauge, with the ballast of the neighbour
    let start = (track.width, own);
    let end = next
        .filter(|_| track.widens || switch)
        .map_or(start, |next| (next.width, next));
    let ends = if switch || super::canted(track) { 2 } else { 1 };
    let mut points = Vec::with_capacity(5 * ends);
    for ((width, source), roll) in [start, end].into_iter().zip(rolls(track)).take(ends) {
        let (height, side, slope) = sizes(source);
        let shoulder = 0.5 * width.abs() + side.abs();
        let mut slant = (f64::from(slope).powi(2) + f64::from(height).powi(2)).sqrt() as f32;
        if slant == 0.0 {
            slant = 1.0;
        }
        let mut normal = Vec3::new(height / slant, slope / slant, 0.0);
        if normal == Vec3::ZERO {
            normal = Vec3::X;
        }
        let (u, normal) = if length == 4.0 {
            // the textures of old have a part for each face
            let angle = 75.0_f32 * 0.017_453_292;
            ([0.0, 0.33, 0.67, 1.0], Vec3::new(cos32(angle), sin32(angle), 0.0))
        } else {
            let share = |width: f32, or: f32| if length > 0.0 { width / length } else { or };
            let (edge, foot) = (share(shoulder, 0.25), share(shoulder + slant, 0.5));
            ([0.5 - foot, 0.5 - edge, 0.5 + edge, 0.5 + foot], normal)
        };
        let mirrored = Vec3::new(-normal.x, normal.y, 0.0);
        let (sin, cos) = turn(roll);
        let foot = shoulder + slope.abs();
        points.extend([
            Vertex::new(foot, -height - rail, normal, u[0]),
            Vertex::new(shoulder * cos, -shoulder * sin - rail, normal, u[1]),
            Vertex::new(0.0, -rail + 0.01, Vec3::Y, 0.5),
            Vertex::new(-(shoulder * cos), shoulder * sin - rail, mirrored, u[2]),
            Vertex::new(-foot, -height - rail, mirrored, u[3]),
        ]);
    }
    points
}

/// The surface of a road, from its right edge to its left one. `size` is the width its texture covers.
pub(super) fn road(track: &Track, next: Option<&Track>, size: f32, transition: bool) -> Vec<Vertex> {
    let widths = [track.width, next.map_or(track.width, |next| next.width)];
    let ends = if transition { 2 } else { 1 };
    let mut points = Vec::with_capacity(2 * ends);
    for (width, roll) in widths.into_iter().zip(track.path(0).rolls()).take(ends) {
        let half = 0.5 * width.abs();
        let share = if size > 0.0 { half / size } else { 0.5 };
        // with no cant at the ends the sine is a zero and the cosine a one
        let (sin, cos) = turn(roll);
        points.extend([
            Vertex::new(half * cos, -half * sin, Vec3::Y, 0.5 - share),
            Vertex::new(-(half * cos), half * sin, Vec3::Y, 0.5 + share),
        ]);
    }
    points
}

/// The shoulders of a road.
pub(super) struct Shoulders {
    /// The right one and the left one, both from the right to the left.
    pub both: [Vec<Vertex>; 2],
}

impl Shoulders {
    /// `road` is the profile of the surface. `size` is the width the texture covers.
    pub fn new(track: &Track, next: Option<&Track>, road: &[Vertex], size: f32) -> Self {
        let (height, ..) = sizes(track);
        let mut both = [Vec::new(), Vec::new()];
        let ends = [
            (track.width, track),
            next.map_or((track.width, track), |next| (next.width, next)),
        ];
        for (road, (width, source)) in road.as_chunks::<2>().0.iter().zip(ends) {
            let (their_height, side, slope) = sizes(source);
            let (side, slope) = (side.abs(), slope.abs());
            let [right, left] = [road[0].position, road[1].position];
            if height >= 0.0 {
                // a level shoulder, and a slope outside it
                let foot = 0.5 * width.abs() + side + slope;
                both[0].extend([
                    Vertex::new(foot, -their_height, Vec3::X, 0.0),
                    Vertex::new(right.x + side, right.y, Vec3::Y, 0.5),
                    Vertex::new(right.x, right.y, Vec3::Y, 1.0),
                ]);
                both[1].extend([
                    Vertex::new(left.x, left.y, Vec3::Y, 1.0),
                    Vertex::new(left.x - side, left.y, Vec3::Y, 0.5),
                    Vertex::new(-foot, -their_height, Vec3::NEG_X, 0.0),
                ]);
                continue;
            }
            // a pavement: the kerb leans by 1 to 3.75, and each side has a width of its own
            let lean = -height / 3.75;
            let share = |width: f32| if size > 0.0 { width / size } else { 0.484_375 };
            let kerb = |width: f32| if width > lean { -their_height } else { 0.0 };
            let (on_right, on_left) = (right.y + kerb(slope), left.y + kerb(side));
            both[0].extend([
                Vertex::new(right.x + slope, on_right, Vec3::Y, 0.515_625 + share(slope)),
                Vertex::new(right.x + lean, on_right, Vec3::Y, 0.515_625),
                Vertex::new(right.x, right.y, Vec3::NEG_X, 0.515_625 - lean / 2.56),
            ]);
            both[1].extend([
                Vertex::new(left.x, left.y, Vec3::X, 0.484_375 + lean / 2.56),
                Vertex::new(left.x - lean, on_left, Vec3::Y, 0.484_375),
                Vertex::new(left.x - side, on_left, Vec3::Y, 0.484_375 - share(side)),
            ]);
        }
        Self { both }
    }
}
