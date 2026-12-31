// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/SleeperModels.cpp, world/TrackSleepers.cpp
//! The sleepers and timbers of the models a scenery names for a track (`sleepermodel`, `timbermodel`): how they are measured, and how
//! one is stretched or put together to the length of a beam. A timber is made of the submodels `begin`, `main` and `end`, with `main`
//! repeated between the two ends; those named `plate`, `chair`, `check` and `slide` hold the rails on it.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use rsz_core::glam::{DMat4, DVec2, DVec3, Mat4, dvec2};
use rsz_model::{Model, SubmodelId};
use rsz_scenery::Name;

use super::Mesh;
use super::fastenings::{Role, Seat};
use super::rules::{CHECK_SEATS, FASTENING_GAP, PLATE};
use crate::mesh::Vertex;
use crate::sweep::{FindModel, SweepLook, SweepShape, submodel_shape};

/// The parts of a timber by their names in the model. The first three make the timber, the others hold the rails.
const NAMES: [&str; 7] = ["begin", "main", "end", "plate", "chair", "check", "slide"];
/// The end of the beam on its +x side.
const BEGIN: usize = 0;
const MAIN: usize = 1;
const END: usize = 2;
const PLATES: usize = 3;
const CHAIR: usize = 4;
const CHECK: usize = 5;
const SLIDES: usize = 6;
/// All of the model, after its parts.
const WHOLE: usize = NAMES.len();
/// A model shorter than this has no beam along x.
const SHORTEST: f64 = 0.5;
/// How far away the model is looked at for its middle level, metres.
const MIDDLE_AWAY: f32 = 50.0;
/// The most pieces between the ends of a timber. The original has no such limit.
const MOST_PIECES: f64 = 200.0;
/// How narrow a plate gets between two rails close to each other, as a share of its width.
const NARROWEST: f64 = 0.45;

/// Triangles of a model of a sleeper with one look.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelShape {
    /// The skin and the material of the submodel, as the scenery and the model name them.
    pub look: SweepLook,
    /// The model, as the scenery names it: textures are looked for beside it.
    pub model: Name,
    /// The triangles in the space of the model.
    pub mesh: Mesh,
}

/// A shape of a model of a sleeper in many places.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelPlaces {
    /// What is there.
    pub shape: Arc<ModelShape>,
    /// Where, against the origin of the chunk.
    pub at: Arc<[Mat4]>,
}

/// The models a track has of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Own {
    /// That of its plain sleepers.
    pub plain: Option<usize>,
    /// How far the origin of that lies over the top of the rails, metres.
    pub lift: f64,
    /// How far the ballast under it is raised, metres.
    pub raised: f64,
    /// The scenery names a model for its timbers.
    pub names_timbers: bool,
    /// That one, if it can be used.
    pub timbers: Option<usize>,
}

/// A part of a model, or all of it.
#[derive(Clone, Debug, Default)]
struct Part {
    /// From near and from the middle distance.
    shapes: [Vec<Arc<ModelShape>>; 2],
    /// From where to where along x.
    span: DVec2,
}

impl Part {
    fn length(&self) -> f64 {
        self.span.y - self.span.x
    }

    fn is_there(&self) -> bool {
        self.span.x <= self.span.y
    }
}

/// A model of a sleeper or of a timber, measured.
#[derive(Clone, Debug)]
pub(super) struct BeamModel {
    parts: [Part; NAMES.len() + 1],
    /// It is put together from its parts.
    stretchable: bool,
    span: DVec2,
    /// How high in it the feet of the rails lie.
    seat: f64,
}

/// Where the parts of models are put: by the model and the part.
pub(super) type Put = BTreeMap<(usize, usize), Vec<Mat4>>;

const NOWHERE: DVec2 = DVec2::new(f64::INFINITY, f64::NEG_INFINITY);

/// The corners of the triangles of a submodel through its own transform.
fn corners(model: &Model, id: SubmodelId) -> Vec<DVec3> {
    let Some((submodel, geometry)) = model
        .get(id)
        .and_then(|submodel| Some((submodel, submodel.geometry()?)))
    else {
        return Vec::new();
    };
    let place = submodel.transform.as_dmat4();
    (geometry.indices().iter())
        .filter_map(|index| geometry.vertices().get(*index as usize))
        .map(|vertex| place.transform_point3(vertex.position.as_dvec3()))
        .filter(|corner| corner.is_finite())
        .collect()
}

/// The span along x and the top of some corners.
fn reach(corners: &[DVec3]) -> (DVec2, f64) {
    corners
        .iter()
        .fold((NOWHERE, f64::NEG_INFINITY), |(span, top), corner| {
            (
                dvec2(span.x.min(corner.x), span.y.max(corner.x)),
                top.max(corner.y),
            )
        })
}

/// The highest some triangles reach over the origin of the plan.
fn surface_at_origin(corners: &[DVec3]) -> Option<f64> {
    let heights = corners.as_chunks::<3>().0.iter().filter_map(|[a, b, c]| {
        let (ab, ac) = (*b - *a, *c - *a);
        let area = ab.x * ac.z - ac.x * ab.z;
        if area.abs() < 1e-9 {
            return None;
        }
        let u = (-a.x * ac.z + ac.x * a.z) / area;
        let v = (-ab.x * a.z + a.x * ab.z) / area;
        let inside = u >= -1e-5 && v >= -1e-5 && u + v <= 1.0 + 1e-5;
        inside.then_some(a.y + u * ab.y + v * ac.y)
    });
    heights.reduce(f64::max)
}

/// Each corner once.
fn welded(shape: &SweepShape) -> Mesh {
    let mut mesh = Mesh::default();
    let mut known: HashMap<[u32; 8], u32> = HashMap::new();
    for corner in &shape.vertices {
        let position = corner.position.as_vec3();
        let [x, y, z] = position.to_array();
        let [nx, ny, nz] = corner.normal.to_array();
        let key = [x, y, z, nx, ny, nz, corner.uv.x, corner.uv.y].map(f32::to_bits);
        let next = mesh.vertices.len() as u32;
        let index = *known.entry(key).or_insert(next);
        if index == next {
            mesh.vertices.push(Vertex {
                position,
                normal: corner.normal,
                uv: corner.uv,
            });
        }
        mesh.indices.push(index);
    }
    mesh
}

/// What is seen of some submodels and of all below them from a distance.
fn shapes(
    model: &Model,
    tops: &[SubmodelId],
    away: f32,
    name: &Name,
    skin: Option<&Arc<str>>,
) -> Vec<Arc<ModelShape>> {
    let mut joined: Vec<SweepShape> = Vec::new();
    let mut waiting: Vec<(SubmodelId, DMat4)> = tops.iter().rev().map(|id| (*id, DMat4::IDENTITY)).collect();
    while let Some((id, above)) = waiting.pop() {
        let Some(submodel) = model.get(id).filter(|submodel| submodel.visible) else {
            continue;
        };
        let own = above * submodel.transform.as_dmat4();
        waiting.extend(submodel.children().iter().rev().map(|child| (*child, own)));
        if !submodel.drawn_at(away * away) {
            continue;
        }
        let Some(shape) = submodel_shape(model, id, own, skin) else {
            continue;
        };
        match joined.iter_mut().find(|other| other.look == shape.look) {
            Some(other) => other.vertices.extend(shape.vertices),
            None => joined.push(shape),
        }
    }
    joined
        .into_iter()
        .map(|shape| {
            Arc::new(ModelShape {
                mesh: welded(&shape),
                look: shape.look,
                model: name.clone(),
            })
        })
        .collect()
}

impl BeamModel {
    /// Measures a model. None: it has no beam along x.
    pub fn new(model: &Model, name: &Name, skin: Option<&Arc<str>>) -> Option<Self> {
        let part = |tops: &[SubmodelId], span: DVec2| {
            let near = shapes(model, tops, 0.0, name, skin);
            let middle = shapes(model, tops, MIDDLE_AWAY, name, skin);
            // a model which isn't seen from so far at all is drawn as it is near: here the distance has its own rules
            let middle = if middle.is_empty() { near.clone() } else { middle };
            Part {
                shapes: [near, middle],
                span,
            }
        };
        let found = NAMES.map(|name| model.find(name));
        let on_top = |id: &Option<SubmodelId>| id.is_some_and(|id| model.roots().contains(&id));
        let mut result = Self {
            parts: std::array::from_fn(|_| Part {
                span: NOWHERE,
                ..Part::default()
            }),
            stretchable: found[..=END].iter().all(on_top),
            span: NOWHERE,
            seat: f64::NEG_INFINITY,
        };
        if result.stretchable {
            let mut plate = Vec::new();
            for (index, id) in found.into_iter().enumerate() {
                let Some(id) = id else { continue };
                let corners = corners(model, id);
                let (span, top) = reach(&corners);
                result.parts[index] = part(&[id], span);
                if index <= END {
                    result.span = dvec2(result.span.x.min(span.x), result.span.y.max(span.y));
                    result.seat = result.seat.max(top);
                } else if index == PLATES {
                    plate = corners;
                }
            }
            result.seat = surface_at_origin(&plate).map_or(result.seat, |plate| plate.max(result.seat));
            result.stretchable = result.parts[MAIN].length() > 0.0;
        }
        if !result.stretchable {
            let nearest = model.roots().iter().filter(|id| {
                let submodel = model.get(**id);
                submodel.is_some_and(|submodel| submodel.min_distance_squared <= 0.0)
            });
            let corners: Vec<DVec3> = nearest.flat_map(|id| corners(model, *id)).collect();
            (result.span, result.seat) = reach(&corners);
        }
        result.parts[WHOLE] = part(model.roots(), result.span);
        (result.length() >= SHORTEST && result.length().is_finite() && result.seat.is_finite())
            .then_some(result)
    }

    /// How long the beam of it is.
    pub fn length(&self) -> f64 {
        self.span.y - self.span.x
    }

    /// It has fastenings for the rails.
    fn fastened(&self) -> bool {
        self.stretchable && self.parts[PLATES].length() > 0.01
    }

    /// The shapes of a part. `fine`: from near.
    pub fn shapes(&self, part: usize, fine: bool) -> &[Arc<ModelShape>] {
        &self.parts[part].shapes[usize::from(!fine)]
    }

    /// All of them, some more than once.
    pub fn all_shapes(&self) -> impl Iterator<Item = &Arc<ModelShape>> {
        self.parts.iter().flat_map(|part| part.shapes.iter().flatten())
    }

    /// Where the model lies as a plain sleeper: at its own length, as high as the scenery has it. `up`: how far its origin is over the
    /// top of the beam. In the frame of the beam, x along it from its middle and y up.
    pub fn plain(&self, up: f64, put: &mut impl FnMut(usize, DMat4)) {
        let at = DVec3::new(-0.5 * (self.span.x + self.span.y), up, 0.0);
        put(WHOLE, DMat4::from_translation(at));
    }

    /// Where its parts lie in a timber of a length, in the same frame, with the seat where the foot of the rails is.
    pub fn timber(&self, length: f64, put: &mut impl FnMut(usize, DMat4)) {
        let up = PLATE - self.seat;
        let half = 0.5 * length;
        let mut lay = |part: usize, scale: f64, from: f64, place: f64| {
            let shift = DVec3::new(place - scale * from, up, 0.0);
            put(
                part,
                DMat4::from_translation(shift) * DMat4::from_scale(DVec3::new(scale, 1.0, 1.0)),
            );
        };
        if !self.stretchable {
            let scale = length / self.length();
            lay(WHOLE, scale, 0.5 * (self.span.x + self.span.y), 0.0);
            return;
        }
        let [begin, main, end] = [BEGIN, MAIN, END].map(|part| &self.parts[part]);
        // an end may be there by its name only
        let lengths = [begin, end].map(|part| if part.is_there() { part.length() } else { 0.0 });
        let between = length - lengths[0] - lengths[1];
        let scale = if between > 0.01 {
            1.0
        } else {
            length / (lengths[0] + lengths[1]).max(0.01)
        };
        if end.is_there() {
            lay(END, scale, end.span.x, -half);
        }
        if begin.is_there() {
            lay(BEGIN, scale, begin.span.y, half);
        }
        if between > 0.01 {
            let own = main.length().max(0.01);
            let pieces = (between / own).round().clamp(1.0, MOST_PIECES);
            let piece = between / pieces;
            for index in 0..pieces as usize {
                let from = -half + lengths[1] + index as f64 * piece;
                lay(MAIN, piece / own, main.span.x, from);
            }
        }
    }

    /// The fastenings of the rails on a timber, if the model has them. `up`: the way up from the timber.
    pub fn fastenings(&self, seats: &[Seat], up: DVec3, put: &mut impl FnMut(usize, DMat4)) {
        if !self.fastened() {
            return;
        }
        let has = |part: usize| self.parts[part].length() > 0.01;
        for (index, seat) in seats.iter().enumerate() {
            // the +x of a chair goes out from the track, that of the others in
            let turned = seat.role == Role::Stock;
            let inward = if turned { -seat.inward } else { seat.inward };
            let Some(x) = (inward - up * inward.dot(up)).try_normalize() else {
                continue;
            };
            let z = x.cross(up);
            let mut lay = |part: usize, scale: f64, pivot: f64, shift: f64| {
                let place = seat.point + x * shift + up * (PLATE - self.seat + seat.rise);
                let frame = DMat4::from_cols(x.extend(0.0), up.extend(0.0), z.extend(0.0), place.extend(1.0));
                let about = |x: f64| DMat4::from_translation(DVec3::X * x);
                put(
                    part,
                    frame * about(pivot) * DMat4::from_scale(DVec3::new(scale, 1.0, 1.0)) * about(-pivot),
                );
            };
            let plate = self.parts[PLATES].span;
            match seat.role {
                Role::Stock if has(CHAIR) => {
                    lay(CHAIR, 1.0, 0.0, 0.0);
                    // the plate as wide as the foot, between the brace and the slide plate
                    let low = -seat.foot;
                    let high = seat.foot.min(self.parts[CHAIR].span.x);
                    let high = if high > low { high } else { seat.foot };
                    let scale = (high - low) / (plate.y - plate.x);
                    lay(PLATES, scale, 0.0, low - scale * plate.x);
                }
                Role::Checked if has(CHECK) => lay(CHECK, 1.0, 0.5 * CHECK_SEATS, 0.0),
                _ => {
                    // narrowed where it would lie on the plate of the rail beside
                    let beside = [index.checked_sub(1), index.checked_add(1)];
                    let room = (beside.into_iter().flatten())
                        .filter_map(|other| seats.get(other))
                        .map(|other| 0.5 * ((other.at - seat.at).abs() - FASTENING_GAP))
                        .fold(f64::INFINITY, f64::min);
                    let reach = plate.x.abs().max(plate.y.abs());
                    let scale = (room / reach.max(0.01)).clamp(NARROWEST, 1.0);
                    lay(PLATES, scale, 0.0, 0.0);
                }
            }
            if seat.role == Role::Stock && has(SLIDES) {
                let slide = self.parts[SLIDES].span;
                let edge = slide.y.min(-seat.foot);
                if edge > slide.x {
                    let scale = (edge - slide.x) / (slide.y - slide.x);
                    lay(SLIDES, scale, slide.y, edge - slide.y);
                }
            }
        }
    }
}

/// Finds and measures the models of the beams, each once.
pub(super) struct Finder<'a> {
    find: &'a FindModel<'a>,
    known: HashMap<(Name, Option<Name>), Option<usize>>,
    pub models: Vec<BeamModel>,
}

impl<'a> Finder<'a> {
    pub fn new(find: &'a FindModel<'a>) -> Self {
        Self {
            find,
            known: HashMap::new(),
            models: Vec::new(),
        }
    }

    fn get(&mut self, name: &Name, skin: Option<&Name>) -> Option<usize> {
        let key = (name.clone(), skin.cloned());
        if let Some(found) = self.known.get(&key) {
            return *found;
        }
        let given = skin.map(|skin| Arc::from(&**skin));
        let made = (self.find)(name).and_then(|model| BeamModel::new(&model, name, given.as_ref()));
        let index = made.map(|made| {
            self.models.push(made);
            self.models.len() - 1
        });
        self.known.insert(key, index);
        index
    }

    /// The models a track of a scenery names.
    pub fn of(&mut self, track: &rsz_scenery::Track) -> Own {
        let mut own = Own::default();
        if let Some(sleepers) = track.sleepers.as_ref().filter(|own| !own.model.is_empty()) {
            own.plain = self.get(&sleepers.model, sleepers.skin.as_ref());
            let sound = |value: f32| if value.is_finite() { f64::from(value) } else { 0.0 };
            own.lift = sound(sleepers.offset.z);
            own.raised = sound(sleepers.trackbed_height);
        }
        if let Some((model, skin)) = track.timbers.as_ref().filter(|(model, _)| !model.is_empty()) {
            own.names_timbers = true;
            own.timbers = self.get(model, skin.as_ref());
        }
        own
    }
}

/// The places as they go to who draws them.
pub(super) fn places(put: Put, models: &[BeamModel], fine: bool) -> Vec<ModelPlaces> {
    (put.into_iter())
        .flat_map(|((model, part), at)| {
            let at: Arc<[Mat4]> = at.into();
            (models[model].shapes(part, fine).iter()).map(move |shape| ModelPlaces {
                shape: shape.clone(),
                at: at.clone(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_surface_is_found_over_the_origin_only() {
        let flat = |shift: f64| {
            [(-1.0, -1.0), (2.0, -1.0), (-1.0, 2.0)].map(|(x, z)| DVec3::new(x + shift, 0.2 + 0.1 * x, z))
        };
        let found = surface_at_origin(&flat(0.0)).expect("it lies over it");
        assert!((found - 0.2).abs() < 1e-12);
        assert_eq!(surface_at_origin(&flat(5.0)), None);
        assert_eq!(surface_at_origin(&[]), None);
    }
}
