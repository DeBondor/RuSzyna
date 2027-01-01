// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/locallights.cpp (model_bounds, section), model/Model3d.cpp (find_smoke_sources)
//! What the effects have to know of a model, worked out once while it is read: where it smokes, its rooms, its glass and its blades.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rsz_core::glam::{Mat4, Vec3};
use rsz_model::{Aabb, Kind, Model, Motion, Submodel, SubmodelId, Surface};
use rsz_render::windscreen::{Glass, Panes, is_glass};

use super::wipers::{Moving, Wipers};
use crate::content::materials::{MaterialSpec, Materials};
use crate::content::models::LoadedModel;
use crate::content::vehicle::VehicleKind;

/// The end of the name of a material which stands for the same one with rain on it.
pub const WET: &str = "\u{1}wet";
/// The end of the name of one whose holes aren't in the part which is seen.
pub const WHOLE: &str = "\u{1}whole";
/// The materials [`rsz_render::windscreen::split_glass`] makes begin with this.
pub const SKIN_GLASS: &str = "glass of skin ";
/// Lamps which shine down at least this steeply light the ground: the cosine of the angle.
const DOWN: f32 = 0.7;
/// The sheets of a window are no farther apart, metres.
const SHEETS: f32 = 0.1;
/// The most sources of smoke of a model.
const MOST_SOURCES: usize = 32;

/// How far before the fire of a steam locomotive its light comes from, metres.
const BEFORE_FIRE: f32 = 0.3;

/// A room of the simple interior, or a whole model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    /// The middle of its box in the frame of the model.
    pub centre: Vec3,
    /// From the middle to the walls.
    pub half: Vec3,
    /// It has light points of its own.
    pub has_lights: bool,
}

/// The blade of a wiper: a line in the frame of its submodel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BladeLine {
    /// Of the blade.
    pub submodel: SubmodelId,
    /// Its ends.
    pub ends: [Vec3; 2],
}

/// What is known of a model.
#[derive(Clone, Debug, Default)]
pub struct Known {
    /// The names of the sources of smoke, in lower case, and where they are.
    pub smoke: Vec<(String, Vec3)>,
    /// Where the fire of a steam locomotive is, if it is in this model.
    pub fire: Option<Vec3>,
    /// All of it as a room.
    pub whole: Option<Room>,
    /// The rooms of the simple interior, by the names of their submodels in lower case.
    pub rooms: HashMap<String, Room>,
    /// Light points which shine down: their places and directions, and the number of the light of the model they belong to.
    pub lamps: Vec<(Vec3, Vec3, Option<usize>)>,
    /// The blades of the wipers of a vehicle.
    pub blades: Vec<BladeLine>,
    /// A vehicle has glass on which rain could lie.
    pub has_glass: bool,
    /// The wipers found in the models of a vehicle whose definition names none, once they were looked for.
    pub wipers: Option<Arc<Wipers>>,
    /// The submodels of this model which are pieces of them.
    pub moving: Vec<Moving>,
}

impl Known {
    /// Of a model of the scenery.
    pub fn of_scenery(model: &Model) -> Self {
        Self {
            smoke: smoke_of(model),
            lamps: lamps_of(model),
            ..Self::default()
        }
    }

    /// Of a model of a vehicle.
    pub fn of_vehicle(model: &Model, kind: &VehicleKind) -> Self {
        let rest = model.rest_transforms();
        let rooms = model.iter().filter(|(_, submodel)| is_room(&submodel.name));
        let rooms = rooms.filter_map(|(id, submodel)| {
            let bounds = model.branch_bounds(id)?;
            Some((submodel.name.to_lowercase(), room(model, Some(id), bounds)))
        });
        let wipers = &kind.def.mmd.models.wipers;
        let blades = wipers.iter().filter_map(|wiper| wiper.blade.as_deref());
        Self {
            smoke: smoke_of(model),
            fire: kind.def.mmd.models.fire.as_ref().and_then(|name| {
                let fire = model.branch_bounds(model.find(name)?)?.centre();
                // a little before it, or the fire itself would stand in its light
                let way = model.bounds()?.centre() - fire;
                Some(fire + way.clamp_length_max(BEFORE_FIRE)).filter(|place| place.is_finite())
            }),
            whole: model.bounds().map(|bounds| room(model, None, bounds)),
            rooms: rooms.collect(),
            lamps: Vec::new(),
            blades: blades
                .filter_map(|name| blade_of(model, model.find(name)?, &rest))
                .take(4)
                .collect(),
            has_glass: model.iter().any(|(_, submodel)| is_glass(submodel)),
            wipers: None,
            moving: Vec::new(),
        }
    }

    /// Where the pieces of the wipers of the model are, with those of each end at a place on their way.
    pub fn moved(&self, along: [f32; 2]) -> impl Iterator<Item = (SubmodelId, Motion)> + '_ {
        let wipers = self.wipers.as_deref();
        let own = self.moving.iter();
        own.filter_map(move |own| Some((own.submodel, wipers?.motion(own, along)?)))
    }

    /// Nothing of it is of any use.
    pub fn is_empty(&self) -> bool {
        self.smoke.is_empty() && self.whole.is_none() && self.lamps.is_empty()
    }
}

/// Whether a submodel is a room of the simple interior, as the vehicles look for them.
fn is_room(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["cab", "corridor", "korytarz", "compartment", "przedzial"]
        .iter()
        .any(|start| {
            name.strip_prefix(start)
                .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()))
        })
}

fn room(model: &Model, top: Option<SubmodelId>, bounds: Aabb) -> Room {
    let is_light = |submodel: &Submodel| matches!(submodel.kind, Kind::Light(_));
    let has_lights = match top {
        Some(top) => model.branch(top).any(|id| model.get(id).is_some_and(is_light)),
        None => model.iter().any(|(_, submodel)| is_light(submodel)),
    };
    Room {
        centre: bounds.centre(),
        half: bounds.size() * 0.5,
        has_lights,
    }
}

fn smoke_of(model: &Model) -> Vec<(String, Vec3)> {
    let sources = model.smoke_sources().into_iter().take(MOST_SOURCES);
    sources
        .filter(|(_, place)| place.is_finite())
        .map(|(name, place)| (name.to_lowercase(), place))
        .collect()
}

fn lamps_of(model: &Model) -> Vec<(Vec3, Vec3, Option<usize>)> {
    let rest = model.rest_transforms();
    let number_of = |mut at: Option<SubmodelId>| {
        while let Some(submodel) = at.and_then(|id| model.get(id)) {
            let name = submodel.name.to_ascii_lowercase();
            if let Some(number) = name.strip_prefix("light_on") {
                return number.get(..2).unwrap_or(number).parse::<usize>().ok();
            }
            at = submodel.parent();
        }
        None
    };
    let lights = model
        .iter()
        .filter(|(_, submodel)| matches!(submodel.kind, Kind::Light(_)));
    lights
        .filter_map(|(id, submodel)| {
            let place = rest.get(id.index())?;
            let way = place.transform_vector3(Vec3::NEG_Z).try_normalize()?;
            let lights_ground = way.y <= -DOWN && place.w_axis.is_finite();
            lights_ground.then(|| (place.w_axis.truncate(), way, number_of(submodel.parent())))
        })
        .take(8)
        .collect()
}

/// The long axis of the box of a blade, or of the first mesh which hangs on it.
fn blade_of(model: &Model, blade: SubmodelId, rest: &[Mat4]) -> Option<BladeLine> {
    let (id, geometry) = model
        .branch(blade)
        .find_map(|id| Some((id, model.get(id)?.geometry()?)))?;
    let bounds = geometry.bounds()?;
    let (centre, size) = (bounds.centre(), bounds.size());
    let mut half = Vec3::ZERO;
    let axis = size.max_position();
    half[axis] = size[axis] * 0.5;
    let from_mesh = rest.get(blade.index())?.inverse() * *rest.get(id.index())?;
    let ends = [centre - half, centre + half].map(|end| from_mesh.transform_point3(end));
    (ends[0].is_finite() && ends[1].is_finite() && ends[0].distance(ends[1]) > 0.1).then_some(BladeLine {
        submodel: blade,
        ends,
    })
}

/// Whether a material was made for the glass of a windscreen.
fn is_made_for_glass(spec: &MaterialSpec) -> bool {
    let shader = spec.material.shader.as_deref();
    shader.is_some_and(|shader| shader.to_ascii_lowercase().ends_with("_windscreen"))
}

/// Those of the submodels which are a part of a window of the cab: the weather is on their other side.
fn on_panes(model: &Model, glass: &HashSet<SubmodelId>) -> HashSet<SubmodelId> {
    let panes = Panes::find(model, |id, _| glass.contains(&id).then(Glass::default));
    let mut found = HashSet::new();
    for part in model.parts(|submodel| submodel.visible && submodel.drawn_at(0.0)) {
        if !glass.contains(&part.id) || found.contains(&part.id) {
            continue;
        }
        let vertices = part.geometry.vertices();
        let is_part = part.geometry.indices().as_chunks::<3>().0.iter().any(|corners| {
            let corners = corners.map(|corner| vertices.get(corner as usize).map(|vertex| vertex.position));
            let [Some(a), Some(b), Some(c)] = corners.map(|at| Some(part.transform.transform_point3(at?)))
            else {
                return false;
            };
            let (middle, normal) = ((a + b + c) / 3.0, (b - a).cross(c - a).normalize_or_zero());
            panes.list().iter().any(|pane| {
                let from = middle - pane.centre;
                // a window has two sheets, some centimetres apart
                from.dot(pane.out).abs() < pane.bent + SHEETS
                    && normal.dot(pane.out).abs() > 0.5
                    && from.dot(pane.right).abs() < pane.half.x + 0.05
                    && from.dot(pane.up).abs() < pane.half.y + 0.05
            })
        });
        if is_part {
            found.insert(part.id);
        }
    }
    found
}

/// Gives the glass of a cab materials of its own on which rain, snow and dirt lie. `skin`: also the glass of a body which wears a
/// livery, with the materials of that livery.
pub fn dress_glass(mut loaded: LoadedModel, skin: Option<&[Option<Arc<MaterialSpec>>; 4]>) -> LoadedModel {
    let specs: HashMap<String, Option<Arc<MaterialSpec>>> = loaded.materials.iter().cloned().collect();
    let wet = loaded.model.iter().filter_map(|(id, submodel)| {
        let Surface::Material(name) = &submodel.surface else {
            return None;
        };
        let spec = specs.get(name)?.as_ref()?;
        (is_made_for_glass(spec) || is_glass(submodel)).then(|| (id, name.clone(), Arc::clone(spec)))
    });
    let mut wet: Vec<_> = wet.collect();
    let glass: HashSet<SubmodelId> = wet.iter().map(|(id, ..)| *id).collect();
    let outer = on_panes(&loaded.model, &glass);
    // the glass of a gauge, a lamp or a knob is in the cab, where it is dry
    wet.retain(|(id, _, spec)| is_made_for_glass(spec) || outer.contains(id));
    if wet.is_empty() && skin.is_none() {
        return loaded;
    }
    let model = loaded.model.to_change();
    for (id, name, spec) in wet {
        let name = format!("{name}{WET}");
        model[id].surface = Surface::Material(name.clone());
        if !loaded.materials.iter().any(|(known, _)| *known == name) {
            loaded.materials.push((name, Some(spec)));
        }
    }
    if let Some(skin) = skin {
        for (number, name) in rsz_render::windscreen::split_glass(model) {
            let spec = skin.get(number.index()).cloned().flatten();
            loaded.materials.push((name, spec));
        }
    }
    loaded
}

/// Gives the parts of a model whose piece of the texture has no holes a material which says so, where the texture has some elsewhere. Without it a
/// roof with a window in another corner of its texture would let the snow through, as a tree does.
pub fn mark_whole(mut loaded: LoadedModel, materials: &Materials) -> LoadedModel {
    let specs: HashMap<&str, &Arc<MaterialSpec>> = loaded
        .materials
        .iter()
        .filter_map(|(name, spec)| Some((name.as_str(), spec.as_ref()?)))
        .collect();
    let whole = loaded.model.iter().filter_map(|(id, submodel)| {
        let Surface::Material(name) = &submodel.surface else {
            return None;
        };
        let geometry = submodel.geometry()?;
        let spec = specs.get(name.as_str())?;
        let opacity = materials.opacity(spec)?;
        let vertices = geometry.vertices();
        let is_whole = geometry.indices().as_chunks::<3>().0.iter().all(|corners| {
            let [a, b, c] = corners.map(|corner| vertices.get(corner as usize).map(|vertex| vertex.uv));
            a.zip(b)
                .zip(c)
                .is_none_or(|((a, b), c)| opacity.is_opaque_in([a, b, c]))
        });
        is_whole.then(|| (id, name.clone(), Arc::clone(spec)))
    });
    let whole: Vec<_> = whole.collect();
    if whole.is_empty() {
        return loaded;
    }
    let model = loaded.model.to_change();
    for (id, name, spec) in whole {
        let name = format!("{name}{WHOLE}");
        model[id].surface = Surface::Material(name.clone());
        if !loaded.materials.iter().any(|(known, _)| *known == name) {
            loaded.materials.push((name, Some(spec)));
        }
    }
    loaded
}

/// Whether the name of a material in a model stands for one whose holes aren't seen.
pub fn is_whole(name: &str) -> bool {
    name.ends_with(WHOLE)
}

/// Whether the name of a material in a model stands for wet glass.
pub fn is_wet(name: &str) -> bool {
    name.ends_with(WET) || name.starts_with(SKIN_GLASS)
}

#[cfg(test)]
mod tests {
    use rsz_core::glam::Quat;
    use rsz_model::{Geometry, Light, Vertex};

    use super::*;

    fn mesh(name: &str, points: &[Vec3]) -> Submodel {
        let vertices: Vec<Vertex> = points
            .iter()
            .map(|point| Vertex {
                position: *point,
                ..Vertex::default()
            })
            .collect();
        let geometry = Geometry::new(vertices, None).expect("a triangle");
        Submodel::new(name, Kind::Mesh(geometry))
    }

    #[test]
    fn rooms_are_told_by_their_names() {
        assert!(
            ["cab1", "Compartment02", "korytarz1"]
                .iter()
                .all(|name| is_room(name))
        );
        assert!(
            !["cab", "cabin1", "compartments", "cab1_on"]
                .iter()
                .any(|name| is_room(name))
        );
    }

    #[test]
    fn a_lamp_knows_the_light_it_belongs_to() {
        let mut model = Model::default();
        let on = model.add(None, Submodel::new("Light_On01", Kind::Group));
        let mut down = Submodel::new("bulb", Kind::Light(Light::default()));
        down.transform = Mat4::from_rotation_translation(
            Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
            Vec3::new(1.0, 6.0, 0.0),
        );
        model.add(Some(on), down.clone());
        down.transform = Mat4::IDENTITY;
        model.add(None, down);
        let lamps = Known::of_scenery(&model).lamps;
        assert_eq!(lamps.len(), 1, "a light which shines ahead is a signal");
        assert!(lamps[0].0.distance(Vec3::new(1.0, 6.0, 0.0)) < 1e-6 && lamps[0].1.y < -0.99);
        assert_eq!(lamps[0].2, Some(1));
    }

    #[test]
    fn a_window_gets_wet_and_the_glass_of_a_gauge_stays_dry() {
        let mut model = Model::default();
        let square = |middle: Vec3, half: f32| {
            let corner = |x: f32, y: f32| middle + Vec3::new(x, y, 0.0) * half;
            let [a, b, c, d] = [
                corner(-1.0, -1.0),
                corner(1.0, -1.0),
                corner(1.0, 1.0),
                corner(-1.0, 1.0),
            ];
            [a, b, c, a, c, d]
        };
        let window = model.add(None, mesh("szyba", &square(Vec3::new(0.0, 2.5, 3.0), 0.5)));
        let inner = model.add(None, mesh("szyba_wewn", &square(Vec3::new(0.0, 2.5, 2.96), 0.45)));
        let gauge = model.add(None, mesh("szyba_zeg", &square(Vec3::new(0.2, 1.4, 2.5), 0.05)));
        model.add(None, mesh("wall", &square(Vec3::new(0.0, 2.0, -3.0), 1.5)));
        let glass = HashSet::from([window, inner, gauge]);
        assert_eq!(on_panes(&model, &glass), HashSet::from([window, inner]));
    }

    #[test]
    fn a_blade_is_the_long_side_of_its_box() {
        let mut model = Model::default();
        let mut arm = Submodel::new("arm", Kind::Group);
        arm.transform = Mat4::from_translation(Vec3::Y);
        let arm = model.add(None, arm);
        let points = [Vec3::ZERO, Vec3::new(0.0, 0.8, 0.0), Vec3::new(0.02, 0.4, 0.0)];
        let blade = model.add(Some(arm), mesh("blade", &points));
        let line = blade_of(&model, blade, &model.rest_transforms()).expect("a blade");
        assert!((line.ends[1] - line.ends[0]).distance(Vec3::Y * 0.8) < 1e-6);
        let dot = model.add(None, mesh("dot", &points.map(|point| point * 0.01)));
        assert!(blade_of(&model, dot, &model.rest_transforms()).is_none());
    }
}
