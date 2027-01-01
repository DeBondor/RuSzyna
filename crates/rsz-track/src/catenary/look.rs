// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_span.cpp, world/catenary_network.cpp,
// world/catenary_scene.cpp
//! What is drawn of the lines, as plain vertices and instances: poles, portals, brackets, anchors, and the wires as lines from afar
//! and as tubes with their clamps from near.

use std::collections::HashMap;

use rsz_core::glam::{DQuat, DVec3, Vec3};

use super::crossing::{LIMITER_GAP, Limiter, crossings, limiters};
use super::entry::Condition;
use super::hang::{End, HungSpan, Net};
use super::overlap::side_by_side;
use super::poles::{facing, gantry, guys};
use super::scene::{Catenary, Span};
use super::shape::WireShape;
use super::solid::{Builder, Material, Shape, Substance, Wear, contact_section};
use super::span::{Clamp, Element, SpanShape, along, plan};
use super::support::PoleSize;
use super::types::{LineType, WireData};

/// How far the pieces of a hanging rope are from the curve it hangs in, metres, as a measure of how many there are.
const ROPE_STEP: f64 = 0.15;

/// How fine a shape is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Detail {
    /// Every part, to some 60 m.
    Near,
    /// The larger ones, to some 250 m.
    Middle,
    /// Only what is seen from afar.
    Far,
}

impl Detail {
    /// All of them, the finest one first.
    pub const ALL: [Self; 3] = [Self::Near, Self::Middle, Self::Far];

    pub(super) fn sides(self, near: usize, middle: usize, far: usize) -> usize {
        match self {
            Self::Near => near,
            Self::Middle => middle,
            Self::Far => far,
        }
    }
}

/// A shape which stands in many places.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// Its shapes, by [`Detail`].
    pub shapes: [Vec<Shape>; 3],
}

/// A model in a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    /// Its number among the models.
    pub model: usize,
    /// Its origin.
    pub at: DVec3,
    /// How it is turned.
    pub turn: DQuat,
}

/// The poles of all lines.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Poles {
    /// One for each type and size.
    pub models: Vec<Model>,
    /// The poles.
    pub instances: Vec<Instance>,
    /// What each of them stands with.
    pub carriers: Vec<Carrier>,
}

/// What a pole stands with: where that is put together from parts, the pole is one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Carrier {
    /// A suspension, by its number.
    Suspension(usize),
    /// An anchor with a pole of its own, by its number.
    Anchor(usize),
}

/// A piece of a wire as a line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WireLine {
    /// What it is made of.
    pub material: Material,
    /// Half its thickness, metres.
    pub radius: f32,
    /// Its ends, against the origin asked for.
    pub ends: [Vec3; 2],
}

/// The poles as they are found: a place has one, whoever names it.
struct Standing {
    poles: Poles,
    /// By the type, and how much higher the foundation is.
    kinds: HashMap<(String, u64), usize>,
    places: HashMap<(i64, i64), Vec<DVec3>>,
}

impl Standing {
    /// `raised` is how much higher the foundation is.
    fn put(
        &mut self,
        (kind, size): (&str, &PoleSize),
        at: DVec3,
        (way, lean): (DVec3, f64),
        raised: f64,
        carrier: Carrier,
    ) {
        let cell = |value: f64| (value / 2.0).round() as i64;
        let near = self.places.entry((cell(at.x), cell(at.z))).or_default();
        if near
            .iter()
            .any(|other| plan(*other, at) < 0.05 && (other.y - at.y).abs() < 3.5)
        {
            return;
        }
        near.push(at);
        let model = *self
            .kinds
            .entry((kind.to_owned(), raised.to_bits()))
            .or_insert_with(|| {
                self.poles.models.push(Model {
                    shapes: Detail::ALL.map(|detail| size.shape_on(detail, raised)),
                });
                self.poles.models.len() - 1
            });
        // it leans towards the track, about its foot
        let turn = facing(way) * DQuat::from_rotation_x(lean.to_radians());
        self.poles.instances.push(Instance { model, at, turn });
        self.poles.carriers.push(carrier);
    }
}

impl Catenary {
    /// The poles, each once.
    pub fn poles(&self) -> Poles {
        let mut standing = Standing {
            poles: Poles::default(),
            kinds: HashMap::new(),
            places: HashMap::new(),
        };
        // the leg of a portal which carries a bracket stands already
        for (_, gantry) in &self.gantries {
            for (kind, at) in gantry.masts.iter().zip(gantry.points) {
                if !kind.is_empty() {
                    let cell = |value: f64| (value / 2.0).round() as i64;
                    standing
                        .places
                        .entry((cell(at.x), cell(at.z)))
                        .or_default()
                        .push(at);
                }
            }
        }
        let all = || self.suspensions.iter().enumerate();
        let own = all().filter(|(_, held)| !held.entry.shared_pole);
        let shared = all().filter(|(_, held)| held.entry.shared_pole);
        for (index, held) in own.chain(shared) {
            let entry = &held.entry;
            let Some((pole, at)) = entry.pole.as_ref().zip(entry.at) else {
                continue;
            };
            let way = (at - pole.at).with_y(0.0).normalize_or(DVec3::Z);
            let foot = pole.at + DVec3::Y * entry.pole_lift;
            let size = self.supports.pole(&pole.kind);
            let raised = entry.foundation_lift;
            standing.put(
                (&pole.kind, &size),
                foot,
                (way, entry.lean),
                raised,
                Carrier::Suspension(index),
            );
        }
        for (index, anchor) in self
            .anchors
            .iter()
            .enumerate()
            .filter(|(_, anchor)| anchor.own_pole)
        {
            let Some(device) = anchor
                .device
                .filter(|_| self.stock().is_none() || !self.is_cleared(anchor))
            else {
                continue;
            };
            let foot = device.foot + DVec3::Y * anchor.entry.pole_lift;
            // the wires pull along the track, so the pole has its broad side to them
            let way = DVec3::Y.cross(device.toward);
            let size = self.supports.pole(&anchor.pole);
            let raised = anchor.entry.foundation_lift;
            standing.put(
                (&anchor.pole, &size),
                foot,
                (way, 0.0),
                raised,
                Carrier::Anchor(index),
            );
        }
        standing.poles
    }

    /// A portal against an origin, with its number plates.
    pub fn gantry_shape(&self, index: usize, origin: DVec3, detail: Detail) -> Vec<Shape> {
        let mut builder = Builder::new(origin);
        gantry(&mut builder, &self.supports, &self.gantries[index].1, detail);
        self.portal_rest(index, detail, &mut builder);
        builder.finish()
    }

    /// What of a portal has no models: the stays of its legs and its number plates, against an origin.
    pub fn gantry_rest(&self, index: usize, origin: DVec3, detail: Detail) -> Vec<Shape> {
        let mut builder = Builder::new(origin);
        self.portal_rest(index, detail, &mut builder);
        builder.finish()
    }

    fn portal_rest(&self, index: usize, detail: Detail, builder: &mut Builder) {
        let portal = &self.gantries[index].1;
        let guyed = portal.guys.iter().any(|guys| !guys.is_empty());
        let carried = guyed.then(|| self.carried(index)).flatten();
        let fittings = carried.map_or("", |entry| &entry.skin);
        for ((kind, foot), stays) in portal.masts.iter().zip(portal.points).zip(&portal.guys) {
            if !kind.is_empty() {
                guys(builder, foot, stays, fittings, detail);
            }
        }
        if detail != Detail::Far {
            self.portal_plates(index, builder);
        }
    }

    /// The stays of the pole of a suspension, and its number plate, against an origin.
    pub fn guy_shape(&self, index: usize, origin: DVec3, detail: Detail) -> Vec<Shape> {
        let entry = &self.suspensions[index].entry;
        let mut builder = Builder::new(origin);
        if let Some(pole) = &entry.pole {
            guys(&mut builder, pole.at, &entry.guys, &entry.skin, detail);
        }
        if detail != Detail::Far {
            self.pole_plate(index, &mut builder);
        }
        builder.finish()
    }

    fn joined(&self, end: End) -> Option<End> {
        let span = self.spans.get(end.0)?;
        let number = if end.1 == 0 {
            span.number.checked_sub(1)?
        } else {
            span.number + 1
        };
        let next = (*self.chains[span.chain].spans.get(number)?)?;
        Some((next, 1 - end.1))
    }

    /// A span as it hangs, in the weather the shape was made for. None without a type which is known: then
    /// [`crate::mesh::wire_lines`] draws its [`Span::traction`].
    pub fn hang(&self, span: usize, shape: &WireShape) -> Option<HungSpan> {
        let net = Net {
            types: &self.types,
            span: &|span| Some(&self.spans.get(span)?.traction),
            next: &|end| self.joined(end),
        };
        let mut hung = net.hang(span)?;
        // what a span to an anchor hangs under its own weight is worked out already
        if !hung.free {
            hung.lower(|t| shape.drop(span, t));
        }
        self.strip(&self.spans[span], &mut hung.shape);
        Some(hung)
    }

    /// Takes off what a line being taken down doesn't have.
    fn strip(&self, span: &Span, shape: &mut SpanShape) {
        let chain = &self.chains[span.chain].entry;
        match chain.condition {
            Condition::Whole => {}
            Condition::MessengerOnly => {
                let loose = chain.loose_hangers;
                shape.pieces.retain(|piece| match piece.element {
                    Element::Contact => false,
                    Element::Hanger => loose,
                    _ => true,
                });
                shape.fittings.retain(|fitting| match fitting.clamp {
                    Clamp::Rope | Clamp::Stitch | Clamp::Contact => loose,
                    Clamp::Spacer(_) => false,
                    Clamp::Junction | Clamp::Link => true,
                });
            }
            _ => *shape = SpanShape::default(),
        }
    }

    fn substance(&self, span: &Span) -> (Substance, Wear) {
        self.metal(span.chain)
    }

    /// What the wires of a chain are made of and how old they are.
    pub(super) fn metal(&self, chain: usize) -> (Substance, Wear) {
        let chain = &self.chains[chain].entry;
        let substance = if chain.material == "al" {
            Substance::Aluminium
        } else {
            Substance::Copper
        };
        (substance, Wear::of(chain.state))
    }

    /// The wires of a span as lines against an origin, for drawing them from afar.
    pub fn span_lines(&self, span: usize, shape: &WireShape, origin: DVec3) -> Vec<WireLine> {
        let Some(hung) = self.hang(span, shape) else {
            return Vec::new();
        };
        let metal = self.substance(&self.spans[span]);
        let line = |element: Element, ends: [DVec3; 2]| {
            let (material, radius) = wire_look(&hung.line, element, metal);
            WireLine {
                material,
                radius: radius as f32,
                ends: ends.map(|end| (end - origin).as_vec3()),
            }
        };
        hung.shape
            .pieces
            .iter()
            .map(|piece| line(piece.element, piece.ends))
            .collect()
    }

    /// The wires of a span as tubes with their clamps, and what else hangs at them, against an origin. [`Detail::Far`] gives only
    /// what isn't a wire: those are lines then.
    pub fn span_shape(&self, index: usize, shape: &WireShape, origin: DVec3, detail: Detail) -> Vec<Shape> {
        self.span(index, shape, origin, detail, true)
    }

    /// What [`Self::span_shape`] gives without the wires of [`Self::span_lines`], for who draws those as lines: the clamps, the
    /// cables from one chain to another, the insulators.
    pub fn span_rest(&self, index: usize, shape: &WireShape, origin: DVec3, detail: Detail) -> Vec<Shape> {
        self.span(index, shape, origin, detail, false)
    }

    fn span(
        &self,
        index: usize,
        shape: &WireShape,
        origin: DVec3,
        detail: Detail,
        wired: bool,
    ) -> Vec<Shape> {
        let mut builder = Builder::new(origin);
        let span = &self.spans[index];
        let Some(hung) = self.hang(index, shape) else {
            return Vec::new();
        };
        let metal = self.substance(span);
        if detail != Detail::Far {
            if wired {
                wires(&mut builder, &hung, metal, detail);
            }
            if detail == Detail::Near {
                clamps(&mut builder, &hung, metal);
            }
            self.limiters(&mut builder, index, &hung, shape, metal);
            self.cables(&mut builder, index, shape, detail);
        }
        self.insulators(&mut builder, span, detail);
        self.middle(&mut builder, span, detail);
        builder.finish()
    }

    /// The insulators in the gaps of the wires.
    fn insulators(&self, builder: &mut Builder, span: &Span, detail: Detail) {
        let traction = &span.traction;
        let chain = &self.chains[span.chain];
        if chain.entry.condition != Condition::Whole {
            return;
        }
        let Some(line) = self.line_type(&chain.entry) else {
            return;
        };
        let sides = detail.sides(8, 6, 4);
        let section = chain
            .entry
            .insulators
            .iter()
            .any(|item| chain.entry.point_of(&item.after) == Some(span.number));
        let level = plan(traction.contact[0], traction.contact[1]).max(1e-3);
        let run = (traction.contact[1] - traction.contact[0]).with_y(0.0) / level;
        let side = DVec3::Y.cross(run);
        for (which, gap) in [traction.contact_gap, traction.messenger_gap]
            .into_iter()
            .enumerate()
        {
            let Some(gap) = gap else { continue };
            let ends = if which == 0 {
                traction.contact
            } else {
                traction.messenger
            };
            let mut places = gap.map(|at| ends[0].lerp(ends[1], at / level));
            if which == 1 {
                // the messenger hangs, so its insulator is as low as the rope is there
                let sag = self.sag_at(
                    line,
                    traction.messenger,
                    traction.contact,
                    0.5 * (gap[0] + gap[1]) / level,
                );
                places = places.map(|place| place - DVec3::Y * sag);
            }
            if which == 0 && section {
                // two runners with a rod between, so that a pantograph slides through
                let half = side * 0.16;
                let sheds = if detail == Detail::Near { 8 } else { 3 };
                let [a, b] = places;
                for sign in [-1.0, 1.0] {
                    let aside = half * sign;
                    builder.tube(
                        Material::Galvanised,
                        a.lerp(b, 0.12) + aside,
                        a.lerp(b, 0.45) + aside,
                        0.008,
                        sides,
                    );
                    builder.tube(
                        Material::Galvanised,
                        a.lerp(b, 0.55) + aside,
                        a.lerp(b, 0.88) + aside,
                        0.008,
                        sides,
                    );
                }
                let up = DVec3::Y * 0.06;
                builder.insulator(
                    Material::Silicone,
                    a.lerp(b, 0.1) + up,
                    a.lerp(b, 0.9) + up,
                    0.03,
                    sheds,
                    sides,
                );
                for t in [0.1, 0.9] {
                    let at = a.lerp(b, t) + 0.5 * up;
                    builder.level_block(Material::Galvanised, at, side, [0.36, 0.05, 0.08]);
                }
                for (from, to) in [(a, a.lerp(b, 0.1) + up), (b, b.lerp(a, 0.1) + up)] {
                    builder.tube(Material::Galvanised, from, to, 0.008, sides);
                }
                continue;
            }
            let count = if which == 0 {
                line.contacts
            } else {
                line.messengers
            };
            for wire in 0..count {
                let shift = match (which, count) {
                    (_, 1) => DVec3::ZERO,
                    (0, _) => side * (line.contact_spacing.max(0.04) * (wire as f64 - 0.5)),
                    _ => DVec3::NEG_Y * (line.stack * wire as f64),
                };
                let [a, b] = places.map(|place| place + shift);
                builder.insulator(Material::Silicone, a, b, 0.05, detail.sides(9, 4, 2), sides);
            }
        }
    }

    /// Roughly how low the messenger hangs at a part of a span.
    fn sag_at(&self, line: &LineType, messenger: [DVec3; 2], contact: [DVec3; 2], t: f64) -> f64 {
        let length = plan(contact[0], contact[1]);
        let sag = line.weight() * length * length / (8.0 * line.messenger_tension.max(1.0));
        let room = messenger[0].lerp(messenger[1], t).y - contact[0].lerp(contact[1], t).y;
        (sag * 4.0 * t * (1.0 - t)).min((room - 0.1).max(0.0))
    }

    /// The pieces of wire which keep crossing wires together, on the lower one of them.
    fn limiters(
        &self,
        builder: &mut Builder,
        index: usize,
        hung: &HungSpan,
        shape: &WireShape,
        metal: (Substance, Wear),
    ) {
        for other in self.over(index) {
            let mut found = Vec::new();
            let near = [
                Some(other),
                self.joined((other, 0)).map(|end| end.0),
                self.joined((other, 1)).map(|end| end.0),
            ];
            for other in near.into_iter().flatten() {
                if let Some(other) = self.hang(other, shape) {
                    crossings(&hung.shape, &other.shape, LIMITER_GAP, &mut found);
                }
            }
            // the lower one has it; of two level ones the first
            let sum: f64 = found.iter().map(|crossing| crossing.gap).sum();
            if found.is_empty() || sum < -1e-6 || (sum <= 1e-6 && index > other) {
                continue;
            }
            for limiter in limiters(&found) {
                hold_together(builder, &limiter, 0.5 * hung.line.contact.width(), metal);
            }
        }
    }

    /// The spans of other chains beside a span or over it.
    pub(super) fn over(&self, index: usize) -> Vec<usize> {
        let mut found: Vec<usize> = self.spans[index].beside.into_iter().collect();
        found.extend(self.beside_of.get(&index).into_iter().flatten());
        found.sort_unstable();
        found.dedup();
        found.retain(|other| self.spans[*other].chain != self.spans[index].chain);
        found
    }

    /// The cables which join a span to another chain at an overlap which isn't insulated, and those the scenery has.
    fn cables(&self, builder: &mut Builder, index: usize, shape: &WireShape, detail: Detail) {
        let span = &self.spans[index];
        let chain = &self.chains[span.chain];
        if chain.entry.condition != Condition::Whole {
            return;
        }
        let mut places = Vec::new();
        for other in self.over(index) {
            let wires = [index, other].map(|span| self.spans[span].traction.contact);
            if index < other && side_by_side(&wires[0], &wires[1]) && self.is_shorted(index, other) {
                // 1.5 m into the part both have
                let run = (wires[0][1] - wires[0][0]).with_y(0.0);
                let of = |at: DVec3| (at - wires[0][0]).dot(run) / run.length_squared().max(1e-6);
                let ends = wires[1].map(of);
                let low = ends[0].min(ends[1]).max(0.0) + 1.5 / run.length().max(3.0);
                let high = ends[0].max(ends[1]).min(1.0) - 1.5 / run.length().max(3.0);
                for t in [low, high].into_iter().filter(|_| low < high) {
                    places.push((other, wires[0][0].lerp(wires[0][1], t)));
                }
            }
        }
        self.joints(builder, index, shape, detail);
        if places.is_empty() {
            return;
        }
        let Some(mine) = self.hang(index, shape) else {
            return;
        };
        let (substance, wear) = self.substance(span);
        let material = Material::Wire(substance, wear);
        let sides = detail.sides(6, 4, 3);
        for (other, at) in places {
            let Some(theirs) = self.hang(other, shape) else {
                continue;
            };
            let cut = |hung: &HungSpan| {
                let place = along(&hung.points, at);
                let contact = hung.shape.point(&hung.points, Element::Contact, place)?;
                Some([
                    contact,
                    hung.shape.point(&hung.points, Element::Messenger, place)?,
                ])
            };
            let Some((a, b)) = cut(&mine).zip(cut(&theirs)) else {
                continue;
            };
            // from the one contact wire over both messengers to the other one, with some slack
            let bow = |from: DVec3, to: DVec3, by: DVec3| {
                let parts = (0..=8).map(f64::from).map(move |part| {
                    let t = part / 8.0;
                    from.lerp(to, t) + by * (4.0 * t * (1.0 - t))
                });
                parts.collect::<Vec<_>>()
            };
            let run = (mine.points.contact[1] - mine.points.contact[0])
                .with_y(0.0)
                .normalize_or_zero();
            let mut cable = bow(a[0], a[1], run * 0.12);
            cable.extend(bow(a[1], b[1], DVec3::Y * 0.15));
            cable.extend(bow(b[1], b[0], run * -0.12));
            builder.rope(material, &cable, 0.007, sides);
        }
    }

    /// The rope which holds the messenger fast in the middle of its chain, from there to the poles beside.
    fn middle(&self, builder: &mut Builder, span: &Span, detail: Detail) {
        let chain = &self.chains[span.chain];
        let Some(fast) = chain.entry.point_of(&chain.entry.middle) else {
            return;
        };
        let whole = matches!(chain.entry.condition, Condition::Whole | Condition::MessengerOnly);
        let end = match span.number {
            number if number + 1 == fast => 0,
            number if number == fast => 1,
            _ => return,
        };
        let far = chain
            .entry
            .suspension_at(if end == 0 { fast - 1 } else { fast + 1 });
        let Some(pole) = far.and_then(|name| self.suspension(chain.file, name)?.entry.pole.as_ref()) else {
            return;
        };
        if !whole {
            return;
        }
        let rope = span.traction.messenger;
        let (from, beyond) = if end == 0 {
            (rope[1], rope[0])
        } else {
            (rope[0], rope[1])
        };
        let height = match chain.entry.middle_heights[end] {
            height if height > 0.0 => pole.at.y + height,
            _ => beyond.y,
        };
        let way = (from - pole.at).with_y(0.0).normalize_or_zero();
        let size = self.supports.pole(&pole.kind);
        let to = pole.at.with_y(height) + way * (0.5 * size.depth_at(height - pole.at.y) + 0.05);
        let run = to - from;
        let sides = detail.sides(6, 4, 3);
        let insulated = chain.entry.middle_device != "0408";
        // it is as heavy as a rope of 50 mm^2, and slack enough to hang a little
        let sag = 0.004 * run.length();
        let points: Vec<DVec3> = (0..=8)
            .map(|part| {
                let t = f64::from(part) / 8.0 * if insulated { 0.96 } else { 1.0 };
                from + run * t - DVec3::Y * (4.0 * sag * t * (1.0 - t))
            })
            .collect();
        builder.rope(Material::SteelRope, &points, 0.0045, sides);
        if insulated && let Some(last) = points.last() {
            builder.insulator(Material::Silicone, *last, to, 0.05, detail.sides(8, 4, 2), sides);
        }
        let clamp = way * f64::from(if end == 0 { -1 } else { 1 });
        let clamp = if clamp.length() > 0.5 { clamp } else { DVec3::Z };
        if detail == Detail::Near {
            builder.level_block(Material::Galvanised, from, clamp, [0.12, 0.05, 0.06]);
        }
    }
}

/// What a wire of a type is made of, and half its thickness.
pub(super) fn wire_look(
    line: &LineType,
    element: Element,
    (substance, wear): (Substance, Wear),
) -> (Material, f64) {
    let wire = Material::Wire(substance, wear);
    let half = |wire: &WireData| 0.5 * wire.width();
    match element {
        Element::Contact => (wire, half(&line.contact)),
        Element::Messenger => (Material::rope(line.metal, substance, wear), half(&line.messenger)),
        Element::Stitch => (wire, half(&line.stitch)),
        Element::Hanger | Element::Link => (wire, half(&line.hanger)),
    }
}

/// Tubes along the wires. The pieces of a rope which follow one another are one tube.
fn wires(builder: &mut Builder, hung: &HungSpan, metal: (Substance, Wear), detail: Detail) {
    let mut run: Vec<DVec3> = Vec::new();
    let mut last = Element::Hanger;
    let worn = match metal.1 {
        Wear::New => 0.0003,
        Wear::Worn => 0.0012,
        Wear::Black => 0.0025,
        Wear::Tarnished => 0.0006,
    };
    let section = (detail == Detail::Near).then(|| contact_section(hung.line.contact.width(), worn));
    let mut lay = |element: Element, points: &[DVec3]| {
        let (material, radius) = wire_look(&hung.line, element, metal);
        match (element, &section) {
            (Element::Contact, Some(section)) => {
                for two in points.windows(2) {
                    builder.grooved(material, two[0], two[1], section);
                }
            }
            (Element::Hanger | Element::Link, _) => {
                builder.rope(material, points, radius, detail.sides(4, 3, 3))
            }
            _ => builder.rope(material, points, radius, detail.sides(6, 3, 3)),
        }
    };
    for piece in &hung.shape.pieces {
        let goes_on = piece.element == last
            && !matches!(piece.element, Element::Hanger | Element::Link)
            && run.last().is_some_and(|end| end.distance(piece.ends[0]) < 1e-6);
        if !goes_on {
            lay(last, &run);
            run.clear();
            run.push(piece.ends[0]);
            last = piece.element;
        }
        run.push(piece.ends[1]);
    }
    lay(last, &run);
}

fn clamps(builder: &mut Builder, hung: &HungSpan, (substance, wear): (Substance, Wear)) {
    let material = Material::Fitting(substance, wear);
    for fitting in &hung.shape.fittings {
        let (at, along) = (fitting.at, fitting.along);
        let up = |by: f64| at + DVec3::Y * by;
        match fitting.clamp {
            Clamp::Rope | Clamp::Stitch => {
                builder.level_block(material, up(-0.015), along, [0.05, 0.03, 0.06])
            }
            Clamp::Contact => builder.level_block(material, up(0.015), along, [0.04, 0.025, 0.05]),
            Clamp::Junction => builder.level_block(material, at, along, [0.08, 0.035, 0.05]),
            Clamp::Link => builder.level_block(material, at, along, [0.05, 0.03, hung.line.stack + 0.04]),
            Clamp::Spacer(spread) => {
                let side = DVec3::new(along.z, 0.0, -along.x) * (0.5 * spread);
                builder.level_block(material, up(0.012), along, [0.03, spread + 0.03, 0.006]);
                for sign in [-1.0, 1.0] {
                    builder.level_block(material, at + side * sign, along, [0.04, 0.022, 0.03]);
                }
            }
        }
    }
}

/// A piece of contact wire over the lower one of two which cross, the upper one going between them.
fn hold_together(
    builder: &mut Builder,
    limiter: &Limiter,
    radius: f64,
    (substance, wear): (Substance, Wear),
) {
    let lift = LIMITER_GAP + 2.0 * radius;
    let along = limiter.along;
    let ends = [limiter.at, limiter.last.unwrap_or(limiter.at)];
    let [from, to] = [ends[0] - along, ends[1] + along].map(|end| end + DVec3::Y * lift);
    builder.tube(Material::Wire(substance, wear), from, to, radius, 6);
    for at in [ends[0] - along * 0.9, ends[1] + along * 0.9] {
        let size = [0.08, 0.04, lift + 2.0 * radius];
        builder.level_block(
            Material::Fitting(substance, wear),
            at + DVec3::Y * (0.5 * lift),
            along,
            size,
        );
    }
}

/// The points of a rope which hangs between two places by a weight and a tension.
pub(super) fn hanging_rope(ends: [DVec3; 2], weight: f64, tension: f64) -> Vec<DVec3> {
    let length = ends[0].distance(ends[1]);
    let sag = weight * length * length / (8.0 * tension.max(1.0));
    let parts = ((sag / ROPE_STEP).sqrt() * 4.0).ceil().clamp(2.0, 24.0) as u32;
    (0..=parts)
        .map(|part| {
            let t = f64::from(part) / f64::from(parts);
            ends[0].lerp(ends[1], t) - DVec3::Y * (4.0 * sag * t * (1.0 - t))
        })
        .collect()
}
