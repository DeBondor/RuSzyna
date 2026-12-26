// SPDX-License-Identifier: MPL-2.0
//! The wipers which are in the models of vehicles whose definitions name none.
//!
//! Nearly every model has them, but mostly as a part of something larger: a submodel of "details", or the whole body. The original leaves them
//! where they are, still. Here they are recognised by their shape: something long and thin which lies on the outside of the glass, and an arm
//! which goes from it over the edge. What is found turns at the end of the arm, or goes along with two rods, as the wipers of the definitions
//! which have some do. [`super::arms`] is only for the few models which have none at all.

mod look;
mod shape;
mod sweep;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use rsz_core::End;
use rsz_core::glam::{Mat4, Vec3};
use rsz_model::{Animation, Geometry, Kind, Model, Motion, SubmodelId};
use rsz_text::Diagnostics;
use rsz_vehicle::own_wipers::has_own;
use rsz_vfs::Vfs;

use super::glass::GlassOfCab;
use super::known::dress_glass;
use crate::content::materials::Materials;
use crate::content::models::{LoadedModel, ModelShelf};
use crate::content::vehicle::VehicleKind;
use crate::world::scene::VehicleModel;

/// The name of the submodels the pieces of a wiper become.
pub const PART: &str = "\u{1}wiper of the model";

/// The way of a wiper is kept as so many steps.
const PLACES: usize = 24;

/// Some triangles of a submodel, which move as one.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// Which of the models given.
    pub model: usize,
    /// The submodel they are of.
    pub submodel: SubmodelId,
    /// Their numbers in it, in order.
    pub triangles: Vec<u32>,
    /// Where they are at places evenly along the way, in the frame of the model.
    way: Vec<Mat4>,
}

/// A wiper of a model.
#[derive(Clone, Debug, PartialEq)]
pub struct Wiper {
    /// The end of the vehicle it is at.
    pub end: End,
    /// What it is made of.
    pub pieces: Vec<Piece>,
    /// Where it turns, in the frame of the model.
    pub pivot: Vec3,
    /// How far it turns, radians, to the left as seen from outside.
    pub turn: f32,
    /// Its blade stays as it is while two rods carry it over the glass.
    pub has_rods: bool,
    /// The line it wipes at places evenly along the way.
    lines: Vec<[Vec3; 2]>,
}

/// The place between two of [`PLACES`] a wiper is at. It begins and ends softly, as the wipers of the content do.
fn between(along: f32) -> (usize, f32) {
    let along = along.clamp(0.0, 1.0);
    let place = along * along * (3.0 - 2.0 * along) * PLACES as f32;
    let from = (place as usize).min(PLACES - 1);
    (from, place - from as f32)
}

impl Piece {
    /// Its movement at a place on the way: 0 where the model has it, 1 at the far end.
    pub fn at(&self, along: f32) -> Mat4 {
        let (from, share) = between(along);
        match (self.way.get(from), self.way.get(from + 1)) {
            // they are so near to each other that a straight line is no different from an arc
            (Some(from), Some(to)) => *from * (1.0 - share) + *to * share,
            _ => Mat4::IDENTITY,
        }
    }
}

impl Wiper {
    /// The line it wipes, in the frame of the model.
    pub fn blade(&self, along: f32) -> [Vec3; 2] {
        let (from, share) = between(along);
        match (self.lines.get(from), self.lines.get(from + 1)) {
            (Some(from), Some(to)) => [from[0].lerp(to[0], share), from[1].lerp(to[1], share)],
            _ => [Vec3::ZERO; 2],
        }
    }

    /// Whether the blade goes over a place on the glass.
    pub fn wipes(&self, place: Vec3) -> bool {
        let is_in = |[a, b, c]: [Vec3; 3]| {
            let normal = (b - a).cross(c - a);
            let whole = normal.length_squared();
            let (u, v) = (
                normal.dot((b - a).cross(place - a)) / whole,
                normal.dot((place - a).cross(c - a)) / whole,
            );
            let away = (place - a).dot(normal) / whole.sqrt();
            whole > 1e-9 && u >= -0.02 && v >= -0.02 && u + v <= 1.02 && away.abs() < 0.2
        };
        self.lines.windows(2).any(|lines| {
            let [[a, b], [c, d]] = [lines[0], lines[1]];
            is_in([a, b, c]) || is_in([b, d, c])
        })
    }
}

/// The wipers found in the models of a kind of vehicles.
#[derive(Debug, Default)]
pub struct Wipers {
    /// The paths of the models, by [`Piece::model`].
    models: Vec<String>,
    list: Vec<Wiper>,
}

/// A submodel which is a piece of a wiper.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moving {
    /// Which submodel.
    pub submodel: SubmodelId,
    wiper: usize,
    piece: usize,
    /// Where it is at rest, in the frame of the model.
    rest: Mat4,
}

impl Wipers {
    /// Looks for them in the models of the cabs and of the body. Nothing where the definition has some of its own.
    pub fn of(
        kind: &VehicleKind,
        files: &Vfs,
        materials: &Materials,
        shelf: &ModelShelf,
        diagnostics: &Diagnostics,
    ) -> Self {
        let mut found = Self::default();
        if !has_own(&kind.def) {
            return found;
        }
        let load = |path: &str| kind.load_model(files, materials, shelf, path, diagnostics).ok();
        let main = kind.models.iter().find(|(which, _)| *which == VehicleModel::Main);
        // the colour of the livery says nothing of the shape
        let body = main.and_then(|(_, path)| {
            let skin = [None, None, None, None];
            Some((path, dress_glass(load(path)?, Some(&skin)).model))
        });
        let cabs = &kind.def.mmd.cabs;
        for (number, end, cab) in [(1, End::Front, &cabs.front), (2, End::Rear, &cabs.rear)] {
            let Some(eyes) = cab.as_ref().and_then(|cab| cab.eyes()) else {
                continue;
            };
            let of_cabs = || {
                kind.models
                    .iter()
                    .filter(|(which, _)| matches!(which, VehicleModel::Cab(_)))
            };
            let own = of_cabs().find(|(which, _)| *which == VehicleModel::Cab(number));
            let cab = own.or_else(|| of_cabs().next());
            let cab = cab.and_then(|(_, path)| Some((path, dress_glass(load(path)?, None).model)));
            let glass_of = |model: &Model| {
                Some(GlassOfCab::find(model, |_| None)).filter(|glass| !glass.panes.is_empty())
            };
            let glass = cab.as_ref().and_then(|(_, model)| glass_of(model));
            let Some(glass) = glass.or_else(|| glass_of(&body.as_ref()?.1)) else {
                continue;
            };
            let models: Vec<_> = [&cab, &body].into_iter().flatten().collect();
            let numbers: Vec<usize> = models.iter().map(|(path, _)| found.number_of(path)).collect();
            let models: Vec<&Model> = models.iter().map(|(_, model)| &**model).collect();
            let mut own = look::find(&models, &glass, Vec3::from(eyes), end);
            for piece in own.iter_mut().flat_map(|wiper| &mut wiper.pieces) {
                piece.model = numbers[piece.model];
            }
            found.list.append(&mut own);
        }
        found
    }

    fn number_of(&mut self, path: &str) -> usize {
        self.models
            .iter()
            .position(|known| known == path)
            .unwrap_or_else(|| {
                self.models.push(path.to_owned());
                self.models.len() - 1
            })
    }

    /// Those at an end of the vehicle.
    pub fn at(&self, end: End) -> impl Iterator<Item = &Wiper> {
        self.list.iter().filter(move |wiper| wiper.end == end)
    }

    /// Takes the pieces which are in a model out of what they were a part of, so that they can move. `plain` is the same model as it was before
    /// its glass got wet.
    pub fn free(&self, loaded: &mut LoadedModel, plain: &Model, path: &str) -> Vec<Moving> {
        let Some(number) = self.models.iter().position(|known| known == path) else {
            return Vec::new();
        };
        let wipers = self.list.iter().enumerate();
        let pieces = wipers.flat_map(|(wiper, own)| {
            let pieces = own.pieces.iter().enumerate();
            pieces.map(move |(number, piece)| (wiper, number, piece))
        });
        let pieces: Vec<_> = pieces.filter(|(.., piece)| piece.model == number).collect();
        if pieces.is_empty() {
            return Vec::new();
        }
        let rest = plain.rest_transforms();
        let mut taken: HashMap<SubmodelId, HashSet<u32>> = HashMap::new();
        let mut moving = Vec::new();
        for (wiper, number, piece) in pieces {
            let source = plain.get(piece.submodel);
            let Some((source, geometry)) = source.and_then(|source| Some((source, source.geometry()?)))
            else {
                continue;
            };
            let gone = taken.entry(piece.submodel).or_default();
            // nothing is of two wipers
            let own: Vec<u32> = piece
                .triangles
                .iter()
                .copied()
                .filter(|own| gone.insert(*own))
                .collect();
            let Some(geometry) = some_of(geometry, &own) else {
                continue;
            };
            let mut submodel = source.clone();
            submodel.name = PART.to_owned();
            submodel.kind = Kind::Mesh(geometry);
            submodel.animation = Animation::None;
            submodel.animated = true;
            submodel.transform = Mat4::IDENTITY;
            moving.push(Moving {
                submodel: loaded.add(piece.submodel, submodel),
                wiper,
                piece: number,
                rest: rest[piece.submodel.index()],
            });
        }
        let model = loaded.model.to_change();
        for (id, gone) in taken {
            let Some(geometry) = model.get(id).and_then(|submodel| submodel.geometry()) else {
                continue;
            };
            let count = (geometry.indices().len() / 3) as u32;
            let left: Vec<u32> = (0..count).filter(|own| !gone.contains(own)).collect();
            model[id].kind = some_of(geometry, &left).map_or(Kind::Group, Kind::Mesh);
        }
        moving
    }

    /// The movement of a piece with the wipers of each end at a place on their way. Nothing at rest.
    pub fn motion(&self, moving: &Moving, along: [f32; 2]) -> Option<Motion> {
        let wiper = self.list.get(moving.wiper)?;
        let along = along[wiper.end.index()];
        let piece = wiper.pieces.get(moving.piece).filter(|_| along > 0.0)?;
        Some(Motion::Transform(
            moving.rest.inverse() * piece.at(along) * moving.rest,
        ))
    }
}

/// Some triangles of a mesh, with the corners they need. Nothing if there are none.
fn some_of(geometry: &Geometry, triangles: &[u32]) -> Option<Geometry> {
    let (all, _) = geometry.indices().as_chunks::<3>();
    let mut numbers: HashMap<u32, u32> = HashMap::new();
    let (mut vertices, mut indices, mut user_data) = (Vec::new(), Vec::new(), Vec::new());
    for corner in triangles
        .iter()
        .filter_map(|triangle| all.get(*triangle as usize))
        .flatten()
    {
        let number = *numbers.entry(*corner).or_insert_with(|| {
            vertices.push(geometry.vertices()[*corner as usize]);
            user_data.extend(geometry.user_data().get(*corner as usize));
            vertices.len() as u32 - 1
        });
        indices.push(number);
    }
    if indices.is_empty() {
        return None;
    }
    let own = Geometry::new(vertices, Some(indices))?;
    if user_data.is_empty() {
        Some(own)
    } else {
        own.with_user_data(user_data)
    }
}

/// The wipers of all kinds of vehicles met so far: each is looked for once, by whoever needs it first.
#[derive(Debug, Default)]
pub struct WiperShelf(Mutex<HashMap<String, Arc<OnceLock<Arc<Wipers>>>>>);

impl WiperShelf {
    /// Those of a kind. It takes a moment the first time, so not on the thread which draws.
    pub fn of(
        &self,
        kind: &VehicleKind,
        files: &Vfs,
        materials: &Materials,
        shelf: &ModelShelf,
        diagnostics: &Diagnostics,
    ) -> Arc<Wipers> {
        let eyes = |cab: &Option<rsz_vehicle_def::cab::CabDef>| cab.as_ref().and_then(|cab| cab.eyes());
        let cabs = &kind.def.mmd.cabs;
        let models = kind
            .models
            .iter()
            .map(|(which, path)| (which, kind.name_of(path)));
        let key = format!(
            "{:?} {:?} {:?}",
            models.collect::<Vec<_>>(),
            eyes(&cabs.front),
            eyes(&cabs.rear)
        );
        let own = Arc::clone(
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(key)
                .or_default(),
        );
        Arc::clone(own.get_or_init(|| Arc::new(Wipers::of(kind, files, materials, shelf, diagnostics))))
    }
}

#[cfg(test)]
mod tests;
