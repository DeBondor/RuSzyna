// SPDX-License-Identifier: MPL-2.0
//! What was built along the line by a description and not by models: poles, brackets, portals and tensioners of the lines by types, poles
//! of power lines, and the new roads with their junctions. It is made in squares, each in the detail its distance asks for.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use rsz_core::InstanceId;
use rsz_core::glam::{DMat4, DQuat, DVec3, Vec3};
use rsz_render::frame::{Instance, Lamp, LampShape};
use rsz_render::mesh::MeshVertex;
use rsz_render::{MaterialId, ModelId, PreparedModel, Resources, SectionId};
use rsz_track::catenary::Detail;
use rsz_track::catenary::powerline::Light;
use rsz_track::catenary::solid::{Material, Shape};
use rsz_track::road::{Cover, RoadMesh, RoadPoint, StopLine, crosswalk, stop_lines};

use crate::content::Content;
use crate::stage::book::{Book, Use};
use crate::stage::lights::Around;
use crate::stage::line::lamps::{Body, OnPole, PoleLights, SquareLamps};
use crate::stage::line::wires::of_solid;
use crate::stage::line::{dust, levers};
use crate::world::scene::ModelChange;

/// The side of the squares, metres.
const SIDE: f64 = 120.0;
/// So much farther away a square keeps the detail it has.
const SLACK: f64 = 1.15;
/// How much stronger than their numbers the lights of models shine, as `rsz_render` has it.
const POINT_STRENGTH: f32 = 10.0;

/// Something which was built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Item {
    Pole(usize),
    /// A suspension: its bracket, its stays and what else hangs on it.
    Suspension(usize),
    Anchor(usize),
    Gantry(usize),
    /// What isn't a wire on a span: insulators and clamps.
    Span(usize),
    Rope(usize),
    Holder(usize),
    PowerPole(usize),
    Road(usize),
    Junction(usize),
    /// What is painted at a level crossing or a pedestrian one, by the number among the points on the roads.
    Crossing(usize),
}

/// How far each detail goes, metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    /// Every part.
    pub near: f64,
    /// The larger ones.
    pub middle: f64,
    /// What is seen from afar.
    pub far: f64,
}

/// A square.
struct Square {
    centre: DVec3,
    radius: f64,
    items: Vec<Item>,
    shown: Option<(Detail, Vec<ModelId>, SectionId)>,
    asked: Option<(Detail, u32)>,
    lamps: SquareLamps,
}

/// The squares. Which there are never changes.
#[derive(Default)]
pub struct Built {
    squares: Vec<Square>,
    version: u32,
    solids: HashMap<String, MaterialId>,
    colours: HashMap<[u32; 3], MaterialId>,
    lights: PoleLights,
    /// The player wants dust on the parts of the lines.
    dusty: bool,
    /// The poles of power lines events name, by the numbers they have for them.
    named: BTreeMap<InstanceId, usize>,
    /// Those of them which events hide.
    hidden: BTreeSet<usize>,
}

/// The shapes of a square: with shadows and without.
pub struct Part {
    origin: DVec3,
    solids: Vec<Shape>,
    roads: Vec<RoadMesh>,
    /// The lamps on the poles.
    lamps: Vec<OnPole>,
}

fn sphere(points: impl Iterator<Item = DVec3>) -> Option<(DVec3, DVec3)> {
    points
        .filter(|point| point.is_finite())
        .fold(None, |known, point| match known {
            None => Some((point, point)),
            Some((low, high)) => Some((low.min(point), high.max(point))),
        })
}

impl Built {
    /// Sorts what a scenery has.
    pub fn new(content: &Content) -> Self {
        let mut found: Vec<(Item, Vec<DVec3>)> = Vec::new();
        if let Some(line) = &content.structures.line {
            let catenary = &line.catenary;
            let poles = line.poles.instances.iter().enumerate();
            found.extend(poles.map(|(index, pole)| (Item::Pole(index), vec![pole.at])));
            for (index, held) in catenary.suspensions.iter().enumerate() {
                let places = held.entry.at.into_iter();
                let mast = held.entry.pole.as_ref().map(|pole| pole.at);
                found.push((Item::Suspension(index), places.chain(mast).collect()));
            }
            for (index, anchor) in catenary.anchors.iter().enumerate() {
                let places = anchor.device.iter().map(|device| device.foot);
                found.push((Item::Anchor(index), places.collect()));
            }
            for (index, (_, gantry)) in catenary.gantries.iter().enumerate() {
                found.push((Item::Gantry(index), gantry.points.to_vec()));
            }
            for (index, span) in catenary.spans.iter().enumerate() {
                found.push((Item::Span(index), span.traction.contact.to_vec()));
            }
            for (index, rope) in line.ropes.spans.iter().enumerate() {
                found.push((Item::Rope(index), rope.ends.to_vec()));
            }
            for (index, holder) in line.ropes.holders.iter().enumerate() {
                found.push((Item::Holder(index), vec![holder.top]));
            }
        }
        for (index, pole) in content.structures.power.poles.iter().enumerate() {
            found.push((Item::PowerPole(index), vec![pole.what.at]));
        }
        for (index, road) in content.roads.roads().iter().enumerate() {
            let axis = &road.definition.axis;
            // a bend stays between its control points
            let places = [
                axis.start,
                axis.start + axis.control1,
                axis.end + axis.control2,
                axis.end,
            ];
            found.push((Item::Road(index), places.to_vec()));
        }
        for (index, junction) in content.roads.junctions().iter().enumerate() {
            let arms = junction.definition.arms.iter().map(|arm| arm.position);
            found.push((Item::Junction(index), arms.collect()));
        }
        for index in 0..content.roads.points().len() {
            let lines = stops(content, index);
            let mut places: Vec<_> = lines.iter().map(|line| line.position).collect();
            if people_cross(content, index).is_some() {
                places.push(content.roads.points()[index].position);
            }
            if !places.is_empty() {
                found.push((Item::Crossing(index), places));
            }
        }
        let mut squares: BTreeMap<(i64, i64), (DVec3, DVec3, Vec<Item>)> = BTreeMap::new();
        for (item, places) in found {
            let Some((low, high)) = sphere(places.into_iter()) else {
                continue;
            };
            let middle = (low + high) * 0.5;
            let key = ((middle.x / SIDE).floor() as i64, (middle.z / SIDE).floor() as i64);
            let square = squares.entry(key).or_insert((low, high, Vec::new()));
            (square.0, square.1) = (square.0.min(low), square.1.max(high));
            square.2.push(item);
        }
        let square = |(low, high, items): (DVec3, DVec3, Vec<Item>)| Square {
            centre: (low + high) * 0.5,
            radius: low.distance(high) * 0.5 + 6.0,
            items,
            shown: None,
            asked: None,
            lamps: SquareLamps::default(),
        };
        let power = &content.structures.power;
        let mut named = BTreeMap::new();
        for (index, pole) in power.poles.iter().enumerate() {
            let number = (pole.name.as_deref()).and_then(|name| content.structures.pole_names.get(name));
            if let Some(number) = number {
                // of two with a name the first one has it
                named.entry(content.pole_number(*number)).or_insert(index);
            }
        }
        let poles = power.poles.iter();
        Self {
            named,
            squares: squares.into_values().map(square).collect(),
            lights: PoleLights::new(poles.map(|pole| pole.what.lights)),
            ..Self::default()
        }
    }

    /// What is to be made with the camera at a place: the square, its detail, a number to bring back and how far away it is. What is too
    /// far is taken off the card.
    pub fn plan(
        &mut self,
        reach: Reach,
        dusty: bool,
        eye: DVec3,
        drop: &mut Vec<(Vec<ModelId>, SectionId)>,
    ) -> Vec<(usize, Detail, u32, f32)> {
        let mut build = Vec::new();
        if self.dusty != dusty {
            self.dusty = dusty;
            self.solids.clear();
            // what stands is made anew with it, or without
            for number in 0..self.squares.len() {
                if let Some((detail, version)) = self.again(number) {
                    build.push((number, detail, version, 0.0));
                }
            }
        }
        for (number, square) in self.squares.iter_mut().enumerate() {
            let away = (square.centre.distance(eye) - square.radius).max(0.0);
            let now = square
                .asked
                .map(|(detail, _)| detail)
                .or(square.shown.as_ref().map(|(detail, ..)| *detail));
            let limits = [
                (Detail::Near, reach.near),
                (Detail::Middle, reach.middle),
                (Detail::Far, reach.far),
            ];
            let wanted = limits.into_iter().find(|(detail, limit)| {
                let slack = if now.is_some_and(|now| now <= *detail) {
                    SLACK
                } else {
                    1.0
                };
                away < limit * slack
            });
            match wanted {
                None => {
                    square.asked = None;
                    drop.extend(square.shown.take().map(|(_, models, section)| (models, section)));
                    drop.extend(square.lamps.take().map(|section| (Vec::new(), section)));
                }
                Some((detail, _)) if now != Some(detail) => {
                    self.version += 1;
                    square.asked = Some((detail, self.version));
                    build.push((number, detail, self.version, away as f32));
                }
                Some(_) => {}
            }
        }
        build
    }

    /// Takes over what events did to the poles of power lines, out of the models they changed. The squares to be made again for it.
    pub fn follow(&mut self, models: &BTreeMap<InstanceId, ModelChange>) -> BTreeSet<usize> {
        let mut stale = BTreeSet::new();
        for (id, &pole) in &self.named {
            let change = models.get(id);
            self.lights.change(pole, change);
            let changed = if change.is_some_and(|change| change.hidden) {
                self.hidden.insert(pole)
            } else {
                self.hidden.remove(&pole)
            };
            if changed {
                let has_it = |square: &Square| {
                    (square.items.iter()).any(|item| matches!(item, Item::PowerPole(index) if *index == pole))
                };
                stale.extend(self.squares.iter().position(has_it));
            }
        }
        stale
    }

    /// The square is to be made again: the card threw its triangles out.
    pub fn again(&mut self, number: usize) -> Option<(Detail, u32)> {
        let square = self.squares.get_mut(number)?;
        let detail = square
            .asked
            .map(|(detail, _)| detail)
            .or(square.shown.as_ref().map(|(detail, ..)| *detail))?;
        self.version += 1;
        square.asked = Some((detail, self.version));
        square.asked
    }

    /// The place of a square and what is in it, for [`make`].
    pub fn order(&self, number: usize) -> Option<Order> {
        let square = self.squares.get(number)?;
        Some(Order {
            origin: square.centre,
            items: (square.items.iter())
                .filter(|item| !matches!(item, Item::PowerPole(index) if self.hidden.contains(index)))
                .copied()
                .collect(),
            dusty: self.dusty,
        })
    }

    /// Whether an answer is still wanted.
    pub fn wants(&self, number: usize, version: u32) -> bool {
        let square = self.squares.get(number).and_then(|square| square.asked);
        square.is_some_and(|(_, asked)| asked == version)
    }

    /// A square is on the card now. Returns what was there before.
    pub fn put(
        &mut self,
        number: usize,
        detail: Detail,
        models: Vec<ModelId>,
        section: SectionId,
        lamps: Vec<OnPole>,
    ) -> Option<(Vec<ModelId>, SectionId)> {
        let square = self.squares.get_mut(number)?;
        square.lamps.replace(lamps);
        square.asked = None;
        let old = square.shown.replace((detail, models, section));
        old.map(|(_, models, section)| (models, section))
    }

    /// Lets the lamps go on and off. Of each square whose lamps have a model and aren't on the card as they are now, `put` gets the
    /// instances and gives the section they are in; what it gets besides is the section they were in.
    pub fn light(
        &mut self,
        around: Around,
        dt: f32,
        mut model: impl FnMut(usize, bool) -> ModelId,
        mut put: impl FnMut(Option<SectionId>, Vec<Instance>) -> Option<SectionId>,
    ) {
        for square in &mut self.squares {
            if square.lamps.step(&mut self.lights, around, dt) {
                let mut bodies = Vec::new();
                square.lamps.bodies(&self.lights, |id, body, is_lit| {
                    bodies.push(Instance::new(id, model(body.model, is_lit), body.at));
                });
                let old = square.lamps.put(None);
                let new = put(old, bodies);
                square.lamps.put(new);
            }
        }
    }

    /// The lights of the lamps which are on.
    pub fn lamps(&self) -> impl Iterator<Item = Lamp> + '_ {
        self.squares
            .iter()
            .flat_map(|square| square.lamps.lights(&self.lights))
    }

    /// The models of a square for the card: what casts shadows and what doesn't.
    pub fn models(
        &mut self,
        part: &Part,
        book: &mut Book,
        resources: &mut Resources,
        content: &Content,
    ) -> [PreparedModel; 2] {
        let mut models = [PreparedModel::default(), PreparedModel::default()];
        for shape in &part.solids {
            let material = self.solid(resources, shape.material);
            models[0].add_mesh(&corners(&shape.vertices), &shape.indices, material);
        }
        for mesh in &part.roads {
            let material = match &mesh.cover {
                Cover::Colour(colour) => *self
                    .colours
                    .entry(colour.map(f32::to_bits))
                    .or_insert_with(|| book.colour(resources, *colour)),
                Cover::Material(name) => match content.materials.find("textures/", name) {
                    Some(spec) => book.make(resources, &spec, Use::Opaque),
                    None => book.colour(resources, [0.42, 0.40, 0.37]),
                },
            };
            models[usize::from(!mesh.upright)].add_mesh(&corners(&mesh.vertices), &mesh.indices, material);
        }
        models
    }

    fn solid(&mut self, resources: &mut Resources, solid: Material) -> MaterialId {
        *self
            .solids
            .entry(format!("{solid:?}"))
            .or_insert_with(|| of_solid(resources, solid, self.dusty))
    }
}

fn corners(vertices: &[rsz_track::mesh::Vertex]) -> Vec<MeshVertex> {
    let corner = |vertex: &rsz_track::mesh::Vertex| MeshVertex {
        position: vertex.position,
        normal: vertex.normal,
        uv: vertex.uv,
    };
    vertices.iter().map(corner).collect()
}

/// A square to be made.
pub struct Order {
    origin: DVec3,
    items: Vec<Item>,
    /// The corners are to know how high they are over the rails.
    dusty: bool,
}

impl Part {
    /// What it is counted from.
    pub fn origin(&self) -> DVec3 {
        self.origin
    }

    /// How many triangles it has.
    pub fn triangles(&self) -> usize {
        let solids: usize = self.solids.iter().map(|shape| shape.indices.len() / 3).sum();
        solids
            + self
                .roads
                .iter()
                .map(|mesh| mesh.indices.len() / 3)
                .sum::<usize>()
    }

    /// Its lamps.
    pub fn take_lamps(&mut self) -> Vec<OnPole> {
        std::mem::take(&mut self.lamps)
    }
}

/// The lines painted before a level crossing.
fn stops(content: &Content, point: usize) -> &[StopLine] {
    match content.roads.points().get(point).map(|placed| &placed.what) {
        Some(RoadPoint::Crossing(crossing)) if crossing.stop_lines => &crossing.stops,
        _ => &[],
    }
}

/// A pedestrian crossing painted on a road: its place, the way of the road, half its width, and the length of the stripes.
fn people_cross(content: &Content, point: usize) -> Option<(DVec3, DVec3, f64, f64)> {
    let placed = content.roads.points().get(point)?;
    match placed.what {
        RoadPoint::Crosswalk { length, road } => {
            let (along, half) = road?;
            Some((placed.position, along, half, length.into()))
        }
        _ => None,
    }
}

/// A lamp of a pole.
fn lamp(light: &Light, turn: DQuat, foot: DVec3) -> Lamp {
    // as strong as a light point of a model with this power
    let strength = (light.power / 100.0).clamp(0.0, 10.0) as f32 * POINT_STRENGTH;
    let colour = Vec3::from(light.colour.map(|part| (part / 255.0).clamp(0.0, 1.0) as f32));
    Lamp {
        position: foot + turn * light.at,
        colour: colour.powf(2.2) * strength,
        radius: 0.12,
        range: 45.0,
        shape: LampShape::Cone {
            direction: (turn * light.direction).as_vec3().normalize_or(Vec3::NEG_Y),
            inner: (0.5 * light.cone.hotspot).to_radians().clamp(0.05, 1.5) as f32,
            outer: (0.5 * light.cone.falloff).to_radians().clamp(0.06, 1.55) as f32,
        },
        shadows: false,
        beam: 0.15,
    }
}

/// The same shape standing somewhere, against the origin.
fn placed(shapes: &[Shape], at: DMat4, out: &mut Vec<Shape>) {
    let (place, turn) = (at.as_mat4(), rsz_core::glam::Mat3::from_mat4(at.as_mat4()));
    out.extend(shapes.iter().cloned().map(|mut shape| {
        for vertex in &mut shape.vertices {
            vertex.position = place.transform_point3(vertex.position);
            vertex.normal = turn * vertex.normal;
        }
        shape
    }));
}

/// Joins what is made of the same.
fn joined(shapes: Vec<Shape>) -> Vec<Shape> {
    let mut all: Vec<Shape> = Vec::new();
    for shape in shapes {
        match all.iter_mut().find(|known| known.material == shape.material) {
            Some(known) => {
                let first = known.vertices.len() as u32;
                known.vertices.extend(shape.vertices);
                known
                    .indices
                    .extend(shape.indices.iter().map(|corner| first + corner));
            }
            None => all.push(shape),
        }
    }
    all
}

/// Makes a square, on any thread.
pub fn make(content: &Arc<Content>, order: &Order, detail: Detail) -> Part {
    let origin = order.origin;
    let (mut solids, mut roads, mut lamps) = (Vec::new(), Vec::new(), Vec::new());
    let ratio = |name: &str| content.texture_ratio(name);
    let level = detail as usize;
    for item in &order.items {
        let first = solids.len();
        match *item {
            Item::Road(index) => roads.extend(content.roads.road_shape(index, &ratio, origin)),
            Item::Junction(index) => roads.extend(content.roads.junction_shape(index, &ratio, origin)),
            Item::Crossing(index) => {
                roads.extend(stop_lines(stops(content, index), origin));
                if let Some((at, along, half, length)) = people_cross(content, index) {
                    roads.extend(crosswalk(at, along, half, length, origin));
                }
            }
            Item::PowerPole(index) => {
                let power = &content.structures.power;
                let (Some(pole), Some(Some(shape))) = (power.poles.get(index), power.shapes.get(index))
                else {
                    continue;
                };
                if let Some(built) = power.models.get(*shape).map(|built| &built[level]) {
                    let at = DMat4::from_rotation_translation(pole.what.turn(), pole.what.at - origin);
                    placed(&built.shapes, at, &mut solids);
                    if detail != Detail::Far && !built.lights.is_empty() {
                        let lights = built.lights.iter();
                        let hung = content.structures.lamps_of(index);
                        let light_of =
                            |lamp: usize| OnPole::light_of(lamp, hung.iter().any(|hung| hung.lamp == lamp));
                        lamps.push(OnPole {
                            pole: index,
                            lights: (lights.enumerate())
                                .map(|(number, light)| {
                                    (light_of(number), lamp(light, pole.what.turn(), pole.what.at))
                                })
                                .collect(),
                            bodies: (hung.iter())
                                .map(|lamp| Body {
                                    model: lamp.model,
                                    at: lamp.at,
                                    light: light_of(lamp.lamp),
                                })
                                .collect(),
                        });
                    }
                }
            }
            _ => {
                if let Some(line) = &content.structures.line {
                    of_line(line, *item, origin, detail, &mut solids);
                }
            }
        }
        if order.dusty {
            let line = content.structures.line.as_ref();
            dust::write_heights(line, *item, origin, &mut solids[first..]);
        }
    }
    Part {
        origin,
        solids: joined(solids),
        roads,
        lamps,
    }
}

fn of_line(
    line: &crate::content::structures::TypedLine,
    item: Item,
    origin: DVec3,
    detail: Detail,
    out: &mut Vec<Shape>,
) {
    let catenary = &line.catenary;
    match item {
        Item::Pole(index) => {
            let pole = &line.poles.instances[index];
            let at = DMat4::from_rotation_translation(pole.turn, pole.at - origin);
            placed(&line.poles.models[pole.model].shapes[detail as usize], at, out);
        }
        Item::Suspension(index) => {
            out.extend(catenary.bracket(index, origin, detail));
            out.extend(catenary.guy_shape(index, origin, detail));
            if detail != Detail::Far {
                // the blades of the disconnectors are drawn by themselves
                out.extend(levers::fixtures(catenary, index, origin, detail));
            }
        }
        Item::Anchor(index) => out.extend(catenary.device_shape(index, origin, detail)),
        Item::Gantry(index) => out.extend(catenary.gantry_shape(index, origin, detail)),
        Item::Span(index) => {
            // the wires themselves sway, see `wires`
            let shapes = catenary.span_shape(index, &line.shape, origin, detail);
            out.extend(
                shapes
                    .into_iter()
                    .filter(|shape| !matches!(shape.material, Material::Wire(..))),
            );
        }
        Item::Rope(index) if detail != Detail::Far => {
            out.extend(line.ropes.spans[index].shape(origin, detail));
        }
        Item::Holder(index) if detail != Detail::Far => {
            out.extend(line.ropes.holders[index].shape(origin, detail));
        }
        _ => {}
    }
}
