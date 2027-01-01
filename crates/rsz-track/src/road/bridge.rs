// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RoadBridge.h, world/RoadBridge.cpp, world/Road.cpp
//! Bridges carrying a road: the deck under its surface and under what lies along it, the supports it stands on, and what keeps the
//! traffic on it. A bridge is a part of a piece of a road; where the bridges of two pieces meet they are one. REF has none of it: this
//! follows entry 203 of the newer original.
//!
//! `bridge <from>:<to>:<kind>:<spans>:<depth>:<start>:<middle>:<end>:<railing>:<material>`

use rsz_core::glam::{DVec2, DVec3};
use rsz_text::leading_f64;

use super::Roads;
use super::axis::{Axis, Frame, left_of};
use super::barrier::{Barrier, BarrierSide};
use super::busbay::{BaySpan, push};
use super::definition::{RoadDefinition, SideKind};
use super::shape::{Cover, Maker, RoadMesh};
use crate::num::{clamp, lerp};

/// The edge beam: its width past what lies along the road, and its top over that, metres.
const CORNICE_WIDTH: f64 = 0.4;
const CORNICE_RISE: f64 = 0.12;
/// The depth of the edge beam and of the slab over the girders, metres.
const SLAB_DEPTH: f64 = 0.35;
/// Along the road, metres: the wall at an end of a bridge and a pier.
const ABUTMENT_DEPTH: f64 = 1.0;
const PIER_DEPTH: f64 = 0.9;
/// The supports go this far into the ground, metres.
const FOUNDATION: f64 = 1.0;
/// Metres a bank takes for a metre of its height: the wings of the abutments close it.
const WING_SLOPE: f64 = 1.5;
const WING_DEPTH: f64 = 0.4;
/// The shortest bridge, metres.
const SHORTEST: f64 = 3.0;
/// A bridge this close to an end of the axis starts or ends there, metres.
const SNAP: f64 = 0.25;
const MOST_SPANS: i32 = 40;
/// The most bridges of a piece, and the most sections of one.
const MOST: usize = 64;
const MOST_SECTIONS: f64 = 20_000.0;
/// The picture of the concrete covers so much, metres.
const TILE: f64 = 2.0;
/// The railing, metres: its height, the width of its posts and how far apart they are.
const RAILING_HEIGHT: f64 = 1.1;
const RAILING_POST: f64 = 0.06;
const RAILING_SPACING: f64 = 2.0;
/// The wall along an edge, metres.
const WALL_HEIGHT: f64 = 0.8;
const WALL_WIDTH: f64 = 0.25;
/// The girders, metres: how far apart they are and how wide.
const GIRDER_SPACING: f64 = 2.6;
const GIRDER_WIDTH: f64 = 0.35;
/// The height of the beam on top of the columns of a pier, metres.
const CAP_HEIGHT: f64 = 0.8;
/// How far the posts of a barrier get past the line it stands on, metres.
const BARRIER_POSTS: f64 = 0.35;

/// What carries the road.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeKind {
    /// Concrete all through.
    Slab,
    /// A thin slab on girders of steel.
    Girders,
}

/// What runs along the edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Railing {
    None,
    Steel,
    Wall,
}

/// A bridge as the scenery has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Bridge {
    /// Where it starts along the axis, metres.
    pub from: f32,
    /// Where it ends. None: at the end of the axis.
    pub to: Option<f32>,
    /// What carries the road.
    pub kind: BridgeKind,
    /// How many spans it has in this piece.
    pub spans: i32,
    /// From the roadway to the bottom of the deck, metres.
    pub depth: f32,
    /// From the roadway to the foot of the support at its start, of those between the spans and of the one at its end, metres.
    pub feet: [f32; 3],
    /// What runs along its edges.
    pub railing: Railing,
    /// Of the concrete; `none` is a plain colour.
    pub material: String,
}

/// A number, or what the original reads as one which isn't finite.
fn number(field: &str) -> Option<f32> {
    match field
        .strip_prefix('-')
        .unwrap_or(field)
        .to_ascii_lowercase()
        .as_str()
    {
        "nan" | "inf" | "infinity" => return Some(f32::NAN),
        _ => (),
    }
    let (value, rest) = leading_f64(field)?;
    let value = value as f32;
    let whole = rest.is_empty() && !field.starts_with(['+', ' ']);
    (whole && value.is_finite()).then_some(value)
}

impl Bridge {
    /// Reads the text it is kept as in a scenery. None: it isn't one.
    pub fn parse(text: &str) -> Option<Self> {
        // the last one is the rest: a name of a texture can have colons of its own
        let fields: Vec<&str> = text.splitn(10, ':').collect();
        let [
            from,
            to,
            kind,
            spans,
            depth,
            start,
            middle,
            end,
            railing,
            material,
        ] = fields[..]
        else {
            return None;
        };
        let mut bridge = Self {
            from: number(from)?,
            to: Some(number(to)?),
            kind: match kind {
                "slab" => BridgeKind::Slab,
                "girders" => BridgeKind::Girders,
                _ => return None,
            },
            spans: (!spans.starts_with('+')).then(|| spans.parse().ok()).flatten()?,
            depth: number(depth)?,
            feet: [number(start)?, number(middle)?, number(end)?],
            railing: match railing {
                "none" => Railing::None,
                "steel" => Railing::Steel,
                "wall" => Railing::Wall,
                _ => return None,
            },
            material: Some(material)
                .filter(|own| !own.is_empty() && !own.starts_with(':'))?
                .to_owned(),
        };
        bridge.confine();
        Some(bridge)
    }

    fn confine(&mut self) {
        let within = |value: f32, least: f32, most: f32, otherwise: f32| {
            if value.is_finite() {
                clamp(value, least, most)
            } else {
                otherwise
            }
        };
        self.from = within(self.from, 0.0, 1e6, 0.0);
        if f64::from(self.from) <= SNAP {
            self.from = 0.0;
        }
        self.to = self.to.filter(|to| to.is_finite() && *to >= 0.0);
        self.spans = clamp(self.spans, 1, MOST_SPANS);
        self.depth = within(self.depth, 0.4, 6.0, 1.0);
        self.feet = self.feet.map(|foot| within(foot, 0.5, 200.0, 6.0));
    }

    /// Where it ends along an axis of a length, metres.
    pub fn end(&self, length: f64) -> f64 {
        self.to.map_or(length, |to| f64::from(to).min(length))
    }

    /// Whether it gets to the start or the end of its axis.
    fn reaches(&self, at_end: bool) -> bool {
        if at_end {
            self.to.is_none()
        } else {
            self.from <= 0.0
        }
    }
}

/// Brings the bridges of a piece to the form they are kept in: within the piece and their limits, in their order, none over another.
/// `length` is that of the axis, 0 if it isn't known.
pub fn normalize(bridges: &mut Vec<Bridge>, length: f64) {
    bridges.truncate(MOST);
    bridges.iter_mut().for_each(Bridge::confine);
    bridges.sort_by(|a, b| a.from.total_cmp(&b.from));
    // without an axis there's nothing to fit them to
    if length.is_nan() || length <= 0.0 {
        return;
    }
    let mut done = 0.0;
    bridges.retain_mut(|bridge| {
        bridge.to = bridge.to.filter(|to| f64::from(*to) < length - SNAP);
        if f64::from(bridge.from) < done {
            bridge.from = done as f32;
        }
        // one on a piece made shorter can be too short to be a bridge, unless the piece itself is, or it goes on along the next one
        let goes_on = bridge.reaches(false) || bridge.reaches(true);
        let least = if goes_on { SNAP } else { SHORTEST }.min(length) - 0.01;
        if bridge.end(length) - f64::from(bridge.from) < least {
            return false;
        }
        done = bridge.end(length);
        true
    });
}

/// The parts of a piece which are on a bridge (`over`), or those which aren't.
pub(super) fn stretches(bridges: &[Bridge], length: f64, over: bool) -> Vec<(f64, f64)> {
    let (mut on, mut off) = (Vec::new(), Vec::new());
    let mut done = 0.0_f64;
    for bridge in bridges {
        let from = clamp(f64::from(bridge.from), done, done.max(length));
        let to = bridge.end(length);
        if to <= from {
            continue;
        }
        if from > done {
            off.push((done, from));
        }
        on.push((from, to));
        done = to;
    }
    if length > done {
        off.push((done, length));
    }
    if over { on } else { off }
}

/// A bridge of a piece with all it takes to make its shape.
struct Layout<'l> {
    look: &'l Bridge,
    from: f64,
    to: f64,
    /// It really ends there: on an abutment, and not with the bridge of the next piece.
    closed: [bool; 2],
    /// The support where it meets the bridge of the next piece is put by this one.
    shared: [bool; 2],
    /// How high over the roadway what lies along its left and its right edge is, metres.
    levels: [f64; 2],
    /// Of the top of the deck under the roadway, metres.
    sunk: f64,
    /// The longest piece of the deck, metres.
    step: f64,
    /// The cross-section at a distance from the start of the axis.
    at: &'l dyn Fn(f64) -> Frame,
    /// From the axis to where the edge beam starts there, metres; true for the left one.
    edge: &'l dyn Fn(f64, bool) -> f64,
}

/// The directions something stands by at a place along the road, all square to one another.
struct Stand {
    /// On the axis, in the plane of the roadway.
    position: DVec3,
    along: DVec3,
    left: DVec3,
    up: DVec3,
}

impl Stand {
    fn point(&self, along: f64, left: f64, up: f64) -> DVec3 {
        self.position + self.along * along + self.left * left + self.up * up
    }
}

/// How the deck is shaped at a place, metres: where its edge beams start, how high they get, and its bottom under the roadway.
struct Deck {
    left: f64,
    right: f64,
    left_top: f64,
    right_top: f64,
    bottom: f64,
}

/// A cross-section laid: its points, and how far along it is.
struct Section {
    points: Vec<DVec3>,
    tangent: DVec3,
    station: f64,
}

struct Builder<'b> {
    maker: &'b mut Maker,
    concrete: Cover,
    steel: Cover,
}

impl Builder<'_> {
    /// A flat shape of four corners seen from where `normal` points, its picture laid out in metres along two directions.
    fn sheet(&mut self, cover: &Cover, points: [DVec3; 4], normal: DVec3, [origin, across, up]: [DVec3; 3]) {
        let uvs = points.map(|point| {
            let from = point - origin;
            [from.dot(across) / TILE, from.dot(up) / TILE]
        });
        self.maker.plate(cover, true, points, uvs, normal);
    }

    /// A flat shape made thick: `shape` to the left and up, from one distance along the road to another.
    fn prism(&mut self, cover: &Cover, stand: &Stand, shape: [DVec2; 4], [from, to]: [f64; 2]) {
        let front = shape.map(|corner| stand.point(from, corner.x, corner.y));
        let back = shape.map(|corner| stand.point(to, corner.x, corner.y));
        let middle = (shape[0] + shape[1] + shape[2] + shape[3]) / 4.0;
        let heart = stand.point(0.5 * (from + to), middle.x, middle.y);
        let face = [stand.position, stand.left, stand.up];
        self.sheet(cover, front, -stand.along, face);
        self.sheet(cover, back, stand.along, face);
        for at in 0..4 {
            let next = (at + 1) % 4;
            let normal = (front[next] - front[at]).cross(stand.along);
            if normal.length_squared() < 1e-12 {
                continue;
            }
            let normal = normal.normalize();
            let outwards = normal.dot(0.5 * (front[at] + front[next]) - heart) >= 0.0;
            let normal = if outwards { normal } else { -normal };
            // what faces the sky or the ground has its picture laid out from above
            let level = normal.dot(stand.up).abs() > 0.7;
            let up = if level { stand.left } else { stand.up };
            let side = [front[at], front[next], back[next], back[at]];
            self.sheet(cover, side, normal, [stand.position, stand.along, up]);
        }
    }

    fn block(&mut self, cover: &Cover, stand: &Stand, left: [f64; 2], up: [f64; 2], along: [f64; 2]) {
        let corner = |x: usize, y: usize| DVec2::new(left[x], up[y]);
        let shape = [corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)];
        self.prism(cover, stand, shape, along);
    }

    /// A bar between two points, square across, its middle on the line between them.
    fn bar(&mut self, from: DVec3, to: DVec3, size: f64) {
        let way = to - from;
        let length = way.length();
        if length < 1e-6 {
            return;
        }
        let along = way / length;
        let left = Some(DVec3::Y.cross(along))
            .filter(|aside| aside.length_squared() > 1e-9)
            .map_or(DVec3::X, DVec3::normalize);
        let stand = Stand {
            position: from,
            along,
            left,
            up: along.cross(left),
        };
        let half = [-0.5 * size, 0.5 * size];
        let steel = self.steel.clone();
        self.block(&steel, &stand, half, half, [0.0, length]);
    }

    /// The bands between two sections. Their corners go along the top to the left, down the left side, along the bottom to the right and
    /// up the right side, which tells which way each band faces.
    fn bands(&mut self, cover: &Cover, previous: &Section, current: &Section, round: bool) {
        let count = previous.points.len();
        let mut around = 0.0;
        for at in 0..if round { count } else { count.saturating_sub(1) } {
            let next = (at + 1) % count;
            let band = previous.points[at].distance(previous.points[next]);
            let u = [around / TILE, (around + band) / TILE];
            let v = [previous.station / TILE, current.station / TILE];
            around += band;
            let along = previous.points[next] - previous.points[at];
            let normal = (previous.tangent + current.tangent).cross(along);
            if normal.length_squared() < 1e-12 {
                continue;
            }
            let points = [
                previous.points[at],
                previous.points[next],
                current.points[next],
                current.points[at],
            ];
            let uvs = [[u[0], v[0]], [u[1], v[0]], [u[1], v[1]], [u[0], v[1]]];
            self.maker.plate(cover, true, points, uvs, normal);
        }
    }

    /// Stretches a cross-section along the bridge.
    fn sweep(&mut self, cover: &Cover, layout: &Layout<'_>, round: bool, shape: &dyn Fn(f64) -> Vec<DVec2>) {
        let mut previous: Option<Section> = None;
        for station in layout.stations(layout.step) {
            let current = layout.section(&shape(station), station);
            if let Some(previous) = &previous {
                self.bands(cover, previous, &current, round);
            }
            previous = Some(current);
        }
    }

    fn deck(&mut self, layout: &Layout<'_>) {
        let concrete = self.concrete.clone();
        self.sweep(&concrete, layout, true, &|station| layout.deck_section(station));
        for (end, station) in [layout.from, layout.to].into_iter().enumerate() {
            if layout.closed[end] {
                self.deck_end(layout, end, station);
            }
        }
    }

    /// The end of the deck, seen from past the bridge.
    fn deck_end(&mut self, layout: &Layout<'_>, end: usize, station: f64) {
        let concrete = self.concrete.clone();
        let (frame, here) = ((layout.at)(station), layout.deck(station));
        let ahead = if end == 1 { 1.0 } else { -1.0 };
        let normal = frame.tangent.normalize_or_zero() * ahead;
        let mut add = |sides: [f64; 2], low: f64, high: f64| {
            let point = |x: f64, y: f64| frame.position + frame.left * x + DVec3::Y * y;
            let points = [
                point(sides[0], low),
                point(sides[1], low),
                point(sides[1], high),
                point(sides[0], high),
            ];
            let picture = [frame.position, frame.left, DVec3::Y];
            self.sheet(&concrete, points, normal, picture);
        };
        add([here.left, here.left + CORNICE_WIDTH], -SLAB_DEPTH, here.left_top);
        add(
            [-here.right, -here.right - CORNICE_WIDTH],
            -SLAB_DEPTH,
            here.right_top,
        );
        add([here.left, -here.right], -SLAB_DEPTH, -layout.sunk);
    }

    fn girders(&mut self, layout: &Layout<'_>) {
        if layout.look.kind != BridgeKind::Girders {
            return;
        }
        let steel = self.steel.clone();
        let middle = layout.deck(0.5 * (layout.from + layout.to));
        let count = ((middle.left + middle.right) / GIRDER_SPACING).round();
        let count = clamp(count, 2.0, 200.0) as usize;
        let bottom = -f64::from(layout.look.depth).max(SLAB_DEPTH + 0.1);
        for girder in 0..count {
            let share = girder as f64 / (count - 1) as f64;
            self.sweep(&steel, layout, false, &|station| {
                let here = layout.deck(station);
                let at = lerp(-here.right + GIRDER_WIDTH, here.left - GIRDER_WIDTH, share);
                let half = 0.5 * GIRDER_WIDTH;
                vec![
                    DVec2::new(at + half, -SLAB_DEPTH),
                    DVec2::new(at + half, bottom),
                    DVec2::new(at - half, bottom),
                    DVec2::new(at - half, -SLAB_DEPTH),
                ]
            });
        }
    }

    /// The wall at an end of the bridge, with the wings which close the bank of the road behind it.
    fn abutment(&mut self, layout: &Layout<'_>, end: usize) {
        let station = [layout.from, layout.to][end];
        let Some(stand) = layout.stand(station) else {
            return;
        };
        let concrete = self.concrete.clone();
        let here = layout.deck(station);
        let foot = f64::from(layout.look.feet[2 * end]);
        let left = here.left + CORNICE_WIDTH - 0.05;
        let right = here.right + CORNICE_WIDTH - 0.05;
        // under the deck, from the end of the bridge inwards
        let range = |depth: f64| if end == 0 { [0.0, depth] } else { [-depth, 0.0] };
        if foot > SLAB_DEPTH {
            let up = [-foot, -SLAB_DEPTH + 0.02];
            self.block(&concrete, &stand, [-right, left], up, range(ABUTMENT_DEPTH));
        }
        let bank = foot - FOUNDATION;
        if bank < 0.3 {
            return;
        }
        let reach = bank * WING_SLOPE;
        for (edge, past) in [(left, left + reach), (-right, -right - reach)] {
            let shape = [
                DVec2::new(edge, -foot),
                DVec2::new(past, -foot),
                DVec2::new(past, -bank),
                DVec2::new(edge, 0.05),
            ];
            self.prism(&concrete, &stand, shape, range(WING_DEPTH));
        }
    }

    /// Columns with a beam on top of them.
    fn pier(&mut self, layout: &Layout<'_>, station: f64) {
        let Some(stand) = layout.stand(station) else {
            return;
        };
        let concrete = self.concrete.clone();
        let here = layout.deck(station);
        let foot = f64::from(layout.look.feet[1]);
        let top = f64::from(layout.look.depth) - 0.05;
        let (left, right) = (here.left - 0.2, here.right - 0.2);
        if foot <= top {
            return;
        }
        let cap = foot.min(top + CAP_HEIGHT);
        let half = 0.5 * PIER_DEPTH;
        let beam = [-half - 0.1, half + 0.1];
        self.block(&concrete, &stand, [-right, left], [-cap, -top], beam);
        if foot <= cap {
            return;
        }
        let count = clamp(((left + right) / 4.0).round(), 2.0, 200.0) as usize;
        for column in 0..count {
            let share = column as f64 / (count - 1) as f64;
            let at = lerp(-right + PIER_DEPTH, left - PIER_DEPTH, share);
            let sides = [at - half, at + half];
            self.block(&concrete, &stand, sides, [-foot, -cap], [-half, half]);
        }
    }

    fn supports(&mut self, layout: &Layout<'_>) {
        for end in [0, 1] {
            if layout.closed[end] {
                self.abutment(layout, end);
            } else if layout.shared[end] {
                self.pier(layout, [layout.from, layout.to][end]);
            }
        }
        let spans = layout.look.spans;
        for span in 1..spans {
            let share = f64::from(span) / f64::from(spans);
            self.pier(layout, lerp(layout.from, layout.to, share));
        }
    }

    /// A railing of steel on an edge beam.
    fn railing(&mut self, layout: &Layout<'_>, on_left: bool) {
        let top = layout.beam_top(on_left);
        let point = |station: f64, height: f64| {
            let frame = (layout.at)(station);
            frame.position + frame.left * layout.beam_middle(station, on_left) + DVec3::Y * height
        };
        let stations = layout.stations(RAILING_SPACING);
        for (index, station) in stations.iter().enumerate() {
            if index > 0 || layout.closed[0] || layout.shared[0] {
                let post = [top - 0.05, top + RAILING_HEIGHT].map(|height| point(*station, height));
                self.bar(post[0], post[1], RAILING_POST);
            }
        }
        for two in stations.windows(2) {
            for (height, size) in [
                (0.4, 0.6 * RAILING_POST),
                (0.75, 0.6 * RAILING_POST),
                (RAILING_HEIGHT, RAILING_POST),
            ] {
                self.bar(point(two[0], top + height), point(two[1], top + height), size);
            }
        }
    }

    /// A wall on an edge beam, with its ends.
    fn wall(&mut self, layout: &Layout<'_>, on_left: bool) {
        let concrete = self.concrete.clone();
        let top = layout.beam_top(on_left);
        let (low, high) = (top - 0.02, top + WALL_HEIGHT);
        for two in layout.stations(RAILING_SPACING).windows(2) {
            let middles = [two[0], two[1]].map(|station| layout.beam_middle(station, on_left));
            let middle = 0.5 * (middles[0] + middles[1]);
            let sides = [middle - 0.5 * WALL_WIDTH, middle + 0.5 * WALL_WIDTH];
            // along the top to the left and down the left side
            let wall = [
                DVec2::new(sides[0], low),
                DVec2::new(sides[0], high),
                DVec2::new(sides[1], high),
                DVec2::new(sides[1], low),
            ];
            let [before, after] = [two[0], two[1]].map(|station| layout.section(&wall, station));
            self.bands(&concrete, &before, &after, false);
        }
        for (end, station) in [layout.from, layout.to].into_iter().enumerate() {
            let Some(stand) = layout.stand(station).filter(|_| layout.closed[end]) else {
                continue;
            };
            let middle = layout.beam_middle(station, on_left);
            let [a, b] = [middle - 0.5 * WALL_WIDTH, middle + 0.5 * WALL_WIDTH];
            let points = [(a, top), (b, top), (b, high), (a, high)].map(|(x, y)| stand.point(0.0, x, y));
            let normal = stand.along * if end == 1 { 1.0 } else { -1.0 };
            self.sheet(&concrete, points, normal, [stand.position, stand.left, stand.up]);
        }
    }
}

impl Layout<'_> {
    /// The distances the deck is cut at.
    fn stations(&self, step: f64) -> Vec<f64> {
        let length = self.to - self.from;
        let count = clamp(
            (length / clamp(step, 0.5, 5.0) - 0.001).ceil(),
            1.0,
            MOST_SECTIONS,
        );
        (0..=count as usize)
            .map(|part| self.from + length * part as f64 / count)
            .collect()
    }

    fn section(&self, shape: &[DVec2], station: f64) -> Section {
        let frame = (self.at)(station);
        let point = |corner: &DVec2| frame.position + frame.left * corner.x + DVec3::Y * corner.y;
        Section {
            points: shape.iter().map(point).collect(),
            tangent: frame.tangent,
            station,
        }
    }

    fn stand(&self, station: f64) -> Option<Stand> {
        let frame = (self.at)(station);
        let along = frame.tangent.with_y(0.0);
        if along.length_squared() < 1e-12 {
            return None;
        }
        let along = along.normalize();
        Some(Stand {
            position: frame.position,
            along,
            left: left_of(along).normalize(),
            up: DVec3::Y,
        })
    }

    fn deck(&self, station: f64) -> Deck {
        Deck {
            left: (self.edge)(station, true),
            right: (self.edge)(station, false),
            left_top: self.beam_top(true),
            right_top: self.beam_top(false),
            bottom: match self.look.kind {
                BridgeKind::Slab => self.look.depth.into(),
                BridgeKind::Girders => SLAB_DEPTH,
            },
        }
    }

    fn deck_section(&self, station: f64) -> Vec<DVec2> {
        let deck = self.deck(station);
        let left = deck.left + CORNICE_WIDTH;
        let right = -deck.right - CORNICE_WIDTH;
        let mut section = vec![
            DVec2::new(-deck.right, -self.sunk),
            DVec2::new(deck.left, -self.sunk),
            DVec2::new(deck.left, deck.left_top),
            DVec2::new(left, deck.left_top),
            DVec2::new(left, -SLAB_DEPTH),
        ];
        if deck.bottom > SLAB_DEPTH + 0.01 {
            // a deep slab is narrower at its bottom, its sides lean in
            let inset = (deck.bottom - SLAB_DEPTH).min(0.3 * (deck.left + deck.right));
            section.extend([
                DVec2::new(deck.left, -SLAB_DEPTH),
                DVec2::new(deck.left - inset, -deck.bottom),
                DVec2::new(-deck.right + inset, -deck.bottom),
                DVec2::new(-deck.right, -SLAB_DEPTH),
            ]);
        }
        section.extend([
            DVec2::new(right, -SLAB_DEPTH),
            DVec2::new(right, deck.right_top),
            DVec2::new(-deck.right, deck.right_top),
        ]);
        section
    }

    /// The top of an edge beam over the roadway, metres.
    fn beam_top(&self, on_left: bool) -> f64 {
        self.levels[usize::from(!on_left)] + CORNICE_RISE
    }

    /// Where the middle of an edge beam is, metres to the left of the axis.
    fn beam_middle(&self, station: f64, on_left: bool) -> f64 {
        ((self.edge)(station, on_left) + 0.5 * CORNICE_WIDTH) * if on_left { 1.0 } else { -1.0 }
    }

    fn build(&self, builder: &mut Builder<'_>) {
        if !(self.to - self.from).is_finite() || self.to <= self.from {
            return;
        }
        builder.deck(self);
        builder.girders(self);
        builder.supports(self);
        for on_left in [true, false] {
            match self.look.railing {
                Railing::None => (),
                Railing::Steel => builder.railing(self, on_left),
                Railing::Wall => builder.wall(self, on_left),
            }
        }
    }
}

/// How far from the edge of the lanes the barriers along a part of a side get, with their posts; 0 without any.
fn barrier_width(road: &RoadDefinition, on_left: bool, from: f64, to: f64, length: f64) -> f64 {
    let side = if on_left {
        BarrierSide::Left
    } else {
        BarrierSide::Right
    };
    let along = |barrier: &&Barrier| {
        barrier.side == side && f64::from(barrier.from) < to && barrier.end(length) > from
    };
    (road.barriers.iter().filter(along))
        .map(|barrier| f64::from(barrier.offset) + BARRIER_POSTS)
        .fold(0.0, f64::max)
}

impl Roads {
    /// The bridge of the next piece one goes on as: the number of that piece.
    fn bridge_past(&self, road: usize, bridge: &Bridge, at_end: bool) -> Option<usize> {
        let next = bridge.reaches(at_end).then(|| self.piece_past(road, at_end))??;
        let others = &self.roads[next.piece].definition.bridges;
        (others.iter().any(|other| other.reaches(next.at_end))).then_some(next.piece)
    }

    /// What is seen of the bridges under a piece, against an origin. `bays` are those along it.
    pub(super) fn bridge_shapes(&self, road: usize, bays: &[BaySpan], origin: DVec3) -> Vec<RoadMesh> {
        let (name, own) = (&self.roads[road].name, &self.roads[road].definition);
        if own.bridges.is_empty() {
            return Vec::new();
        }
        let axis = Axis::new(&own.axis);
        let length = axis.length();
        let mut maker = Maker::new(origin);
        for bridge in &own.bridges {
            let (from, to) = (f64::from(bridge.from), bridge.end(length));
            let (mut closed, mut shared) = ([true; 2], [false; 2]);
            for end in [0, 1] {
                if let Some(next) = self.bridge_past(road, bridge, end == 1) {
                    closed[end] = false;
                    // one of the two pieces puts the support they share, as with the posts of the barriers
                    shared[end] = (name, road) < (&self.roads[next].name, next);
                }
            }
            let beside = [0, 1].map(|side| {
                let kerb = if own.kerbs[side] { own.kerb_width } else { 0.0 };
                let lining = match own.sides[side].kind {
                    SideKind::None => 0.0,
                    _ => own.sides[side].width,
                };
                f64::from(kerb + lining).max(barrier_width(own, side == 0, from, to, length))
            });
            let levels = [0, 1].map(|side| {
                let raised = own.kerbs[side] || own.sides[side].kind == SideKind::Sidewalk;
                if raised { f64::from(own.kerb_height) } else { 0.0 }
            });
            let at = |station: f64| axis.at(station);
            let edge = |station: f64, on_left: bool| {
                let share = if length > 0.0 { station / length } else { 0.0 };
                0.5 * own.span(share) + push(bays, on_left, station) + beside[usize::from(!on_left)]
            };
            let layout = Layout {
                look: bridge,
                from,
                to,
                closed,
                shared,
                levels,
                // an uneven road is lifted and lowered over its deck, which stays straight
                sunk: 0.06 + f64::from(own.rough),
                step: axis.step(1.0),
                at: &at,
                edge: &edge,
            };
            let plain = bridge.material == "none";
            layout.build(&mut Builder {
                maker: &mut maker,
                concrete: if plain {
                    Cover::Colour([0.55, 0.54, 0.51])
                } else {
                    Cover::Material(bridge.material.clone())
                },
                steel: Cover::Colour([0.25, 0.3, 0.32]),
            });
        }
        maker.meshes
    }
}

#[cfg(test)]
mod tests;
