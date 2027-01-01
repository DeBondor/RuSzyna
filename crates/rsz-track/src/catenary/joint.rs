// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! The cables which join a chain to another one (cards 0642, 0648) or to a feeder over it (0650, 0652). Each goes flat through the
//! barrels of its clamps, and in a curve from one to the next.

use rsz_core::glam::DVec3;

use super::entry::Condition;
use super::fitted::luck;
use super::hang::HungSpan;
use super::look::Detail;
use super::scene::{Catenary, Span};
use super::shape::WireShape;
use super::solid::{Builder, Material};
use super::span::{Element, along};

/// Half the thickness of the cable, metres: L185, soft copper.
const RADIUS: f64 = 0.0106;
/// How far the barrel of a clamp is over the contact wire, and over the messenger (under it), metres.
const WIRE_BARREL: f64 = 0.02045;
const ROPE_BARREL: f64 = -0.01817;
/// Half the length of a barrel.
const BARREL_HALF: f64 = 0.02;
/// How the cable between two messengers hangs at a switch.
const SWITCH_LIFT: f64 = -0.50;
/// How far a cable which turns back goes straight on first.
const TURN_HANDLE: f64 = 0.22;
/// The most a curve goes to the side.
const SWAY: f64 = 0.02;
/// The pieces of a curve.
const STEPS: u32 = 16;

/// A clamp the cable goes through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Node {
    /// The middle of its barrel.
    pub at: DVec3,
    /// It is on a messenger or a feeder, not on a contact wire.
    pub rope: bool,
    /// How the curve to it is bent: up, or hanging when it is negative.
    pub lift: f64,
}

impl Node {
    pub fn wire(wire: DVec3, lift: f64) -> Self {
        let at = wire + DVec3::Y * WIRE_BARREL;
        Self {
            at,
            rope: false,
            lift,
        }
    }

    pub fn rope(rope: DVec3, lift: f64) -> Self {
        let at = rope + DVec3::Y * ROPE_BARREL;
        Self { at, rope: true, lift }
    }
}

/// A number from 0 to 1 a place always gives.
fn chance(at: DVec3, salt: u32) -> f64 {
    let centimetres = |value: f64| (value * 100.0).round() as i64;
    let name = format!(
        "{}:{}:{}",
        centimetres(at.x),
        centimetres(at.y),
        centimetres(at.z)
    );
    luck(&name, salt)
}

/// Which way the cable goes through each barrel: on towards the next clamp, or back where it came from when that one is beside.
fn headings(nodes: &[Node], run: DVec3) -> Vec<DVec3> {
    let mut all: Vec<DVec3> = Vec::with_capacity(nodes.len());
    for (index, node) in nodes.iter().enumerate() {
        let step = match index {
            0 => nodes.get(1).map_or(DVec3::ZERO, |next| next.at - node.at),
            _ => node.at - nodes[index - 1].at,
        };
        let shift = run.dot(step);
        let forwards = if shift.abs() > 0.1 {
            shift > 0.0
        } else {
            all.last().is_none_or(|last| run.dot(*last) < 0.0)
        };
        all.push(if forwards { run } else { -run });
    }
    all
}

/// The points of a cable through clamps whose wires all go along `run`, which is level and a metre long.
pub(super) fn cable(nodes: &[Node], run: DVec3) -> Vec<DVec3> {
    let mut points: Vec<DVec3> = Vec::new();
    if nodes.len() < 2 {
        return points;
    }
    let headings = headings(nodes, run);
    for (index, (node, heading)) in nodes.iter().zip(&headings).enumerate() {
        let entry = node.at - *heading * BARREL_HALF;
        if let Some(from) = points.last().copied() {
            let before = headings[index - 1];
            let far = entry.distance(from);
            let vary = |salt, spread: f64| 1.0 + spread * (2.0 * chance(node.at, salt) - 1.0);
            let handle = if before.dot(*heading) < -0.5 {
                TURN_HANDLE * vary(2, 0.15)
            } else {
                (0.45 * far).clamp(0.06, 0.5) * vary(1, 0.15)
            };
            // one which hangs does so by no more than half the way, and one bent up by less when it goes down
            let bend = if node.lift > 0.0 {
                (node.lift - (from.y - entry.y).max(0.0)).max(0.0)
            } else {
                -(-node.lift).min(0.5 * far)
            };
            let side = DVec3::Y.cross(entry - from);
            let side = if side.length() > 1e-6 {
                side.normalize()
            } else {
                DVec3::ZERO
            };
            let off = DVec3::Y * (bend * vary(3, 0.25)) + side * (SWAY * (2.0 * chance(node.at, 4) - 1.0));
            let first = from + before * handle + off;
            let second = entry - *heading * handle + off;
            points.extend((1..=STEPS).map(|step| {
                let t = f64::from(step) / f64::from(STEPS);
                let u = 1.0 - t;
                from * (u * u * u)
                    + first * (3.0 * u * u * t)
                    + second * (3.0 * u * t * t)
                    + entry * (t * t * t)
            }));
        } else {
            points.push(entry);
        }
        points.push(node.at + *heading * BARREL_HALF);
    }
    points
}

/// The wires of a span across a place: the messengers and the contact wires.
struct Cut {
    ropes: Vec<DVec3>,
    wires: Vec<DVec3>,
}

impl Cut {
    fn new(hung: &HungSpan, at: DVec3) -> Option<Self> {
        let place = along(&hung.points, at);
        let of = |element| {
            let mut all: Vec<DVec3> = Vec::new();
            for piece in hung.shape.of(element) {
                let [a, b] = piece.ends.map(|end| along(&hung.points, end));
                if (b - a).abs() < 1e-9 || place < a.min(b) || place > a.max(b) {
                    continue;
                }
                let point = piece.ends[0].lerp(piece.ends[1], (place - a) / (b - a));
                // where two pieces of one wire meet is one place
                if all.iter().all(|known| known.distance(point) > 2e-3) {
                    all.push(point);
                }
            }
            all
        };
        let cut = Self {
            ropes: of(Element::Messenger),
            wires: of(Element::Contact),
        };
        (!cut.ropes.is_empty() && !cut.wires.is_empty()).then_some(cut)
    }

    /// The messenger over a wire.
    fn over(&self, wire: DVec3) -> DVec3 {
        let off = |rope: &DVec3| (*rope - wire).with_y(0.0).length_squared();
        let nearest = self.ropes.iter().min_by(|a, b| off(a).total_cmp(&off(b)));
        nearest.copied().unwrap_or(wire)
    }
}

/// The place a feeder is nearest to another one in plan, by the pieces it is drawn of. The original takes it straight from one pole to
/// the next, and its cable ends in the air over the rope. None without the feeder.
fn on_feeder(pieces: &[[DVec3; 2]], at: DVec3) -> Option<DVec3> {
    let nearest = |[a, b]: &[DVec3; 2]| {
        let run = (*b - *a).with_y(0.0);
        let square = run.length_squared();
        let t = if square > 1e-9 {
            ((at - *a).dot(run) / square).clamp(0.0, 1.0)
        } else {
            0.0
        };
        *a + (*b - *a) * t
    };
    let off = |place: &DVec3| (*place - at).with_y(0.0).length_squared();
    pieces
        .iter()
        .map(nearest)
        .min_by(|a, b| off(a).total_cmp(&off(b)))
}

impl Catenary {
    /// For each connection to a feeder, by the span it is in, its place on the contact wire and the one on the feeder. It asks for
    /// all ropes, so it is done once, and not at all without such a connection.
    pub(super) fn find_taps(&mut self) {
        let chains = self.chains.iter().enumerate();
        let asked: Vec<(usize, usize)> = chains
            .filter(|(_, chain)| chain.entry.condition == Condition::Whole)
            .flat_map(|(number, chain)| {
                let all = chain.entry.connections.iter().enumerate();
                all.filter(|(_, connection)| connection.feeder)
                    .map(move |(which, _)| (number, which))
            })
            .collect();
        if asked.is_empty() {
            return;
        }
        let ropes = self.ropes();
        for (chain, which) in asked {
            let chain = &self.chains[chain];
            let connection = &chain.entry.connections[which];
            let Some((span, at)) = self.connector_place(chain, connection) else {
                continue;
            };
            let named = |index: usize| {
                let (file, earthing) = &self.earthings[index];
                *file == chain.file && earthing.head.name == connection.other
            };
            let pieces: Vec<_> = ropes
                .spans
                .iter()
                .filter(|rope| named(rope.earthing))
                .flat_map(|rope| {
                    let points = rope.points();
                    points
                        .windows(2)
                        .map(|pair| [pair[0], pair[1]])
                        .collect::<Vec<_>>()
                })
                .collect();
            if let Some(feeder) = on_feeder(&pieces, at) {
                self.taps.entry(span).or_default().push([at, feeder]);
            }
        }
    }

    /// The cables of the connections the scenery has in a span.
    pub(super) fn joints(&self, builder: &mut Builder, index: usize, shape: &WireShape, detail: Detail) {
        let span = &self.spans[index];
        let chain = &self.chains[span.chain];
        let mut places = Vec::new();
        for connection in chain.entry.connections.iter().filter(|joint| !joint.feeder) {
            let place = self
                .connector_place(chain, connection)
                .filter(|(span, _)| *span == index);
            let other = self.chain_names.get(&(chain.file, connection.other.clone()));
            if let Some(((_, at), other)) = place.zip(other)
                && let Some(there) = self.nearest_span(&self.chains[*other].spans, at)
            {
                places.push((there, at));
            }
        }
        let taps = self.taps.get(&index).map_or(&[][..], Vec::as_slice);
        if places.is_empty() && taps.is_empty() {
            return;
        }
        let Some(mine) = self.hang(index, shape) else {
            return;
        };
        let run = (mine.points.contact[1] - mine.points.contact[0]).with_y(0.0);
        let Some(run) = run.try_normalize() else {
            return;
        };
        let mut drawn = Joints {
            builder,
            material: {
                let (substance, wear) = self.metal(span.chain);
                Material::Wire(substance, wear)
            },
            run,
            detail,
        };
        for (other, at) in places {
            if let Some(theirs) = self.hang(other, shape) {
                let most = if self.is_heavy(span) || self.is_heavy(&self.spans[other]) {
                    usize::MAX
                } else {
                    1
                };
                drawn.join_chain([&mine, &theirs], at, most);
            }
        }
        for [at, feeder] in taps {
            if let Some(cut) = Cut::new(&mine, *at) {
                drawn.join_feeder(cut, *feeder);
            }
        }
    }

    /// Nets 32, 35, 36 and 37 have a cable for each contact wire (cards 0654, 0659).
    fn is_heavy(&self, span: &Span) -> bool {
        let line = self.line_type(&self.chains[span.chain].entry);
        line.is_some_and(|line| matches!(line.code, 32 | 35 | 36 | 37))
    }
}

/// What the cables in a span are drawn with.
struct Joints<'a> {
    builder: &'a mut Builder,
    material: Material,
    run: DVec3,
    detail: Detail,
}

impl Joints<'_> {
    fn draw(&mut self, nodes: &[Node]) {
        let sides = self.detail.sides(6, 4, 3);
        self.builder
            .rope(self.material, &cable(nodes, self.run), RADIUS, sides);
        if self.detail == Detail::Near {
            for node in nodes {
                let (height, lift) = if node.rope {
                    (0.04, ROPE_BARREL)
                } else {
                    (0.035, WIRE_BARREL)
                };
                let at = node.at - DVec3::Y * lift;
                self.builder
                    .level_block(self.material, at, self.run, [0.08, height, height]);
            }
        }
    }

    /// From the contact wire of the one over both messengers down to that of the other.
    fn join_chain(&mut self, [mine, theirs]: [&HungSpan; 2], at: DVec3, most: usize) {
        for which in 0..most {
            let at = at + self.run * (0.3 * which as f64);
            let Some((here, there)) = Cut::new(mine, at).zip(Cut::new(theirs, at)) else {
                break;
            };
            let Some((from, to)) = here.wires.get(which).zip(there.wires.get(which)) else {
                break;
            };
            self.draw(&[
                Node::wire(*from, 0.0),
                Node::rope(here.over(*from), 0.0),
                Node::rope(there.over(*to), SWITCH_LIFT),
                Node::wire(*to, 0.0),
            ]);
        }
    }

    /// From the contact wires, the one farthest from the messenger first, over it up to the feeder.
    fn join_feeder(&mut self, cut: Cut, feeder: DVec3) {
        let rope = cut.ropes[0];
        let mut wires = cut.wires;
        wires.sort_by(|a, b| b.distance(rope).total_cmp(&a.distance(rope)));
        let wires = wires.iter().enumerate();
        let mut nodes: Vec<Node> = wires
            .map(|(number, wire)| Node::wire(*wire, if number == 0 { 0.0 } else { 0.05 }))
            .collect();
        nodes.push(Node::rope(rope, 0.0));
        nodes.push(Node::rope(feeder, 0.25));
        self.draw(&nodes);
    }
}
