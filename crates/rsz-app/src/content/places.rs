// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/AnimModel.cpp (rotation_scale, Init)
//! What stands where: the models of a scenery with all that is known of them before their files are read.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rayon::prelude::*;
use rsz_core::glam::{DMat4, DQuat, DVec3};
use rsz_scenery::{Action, Animation, Entry, Item, Model, Name};
use rsz_vfs::Vfs;

use crate::content::Making;
use crate::content::models::{material_folder, model_file};
use crate::content::trees::Trees;

/// Whatever is seen from farther than this may be a piece of ground, metres.
const SEEN_FAR: f32 = 1500.0;

/// A model of the scenery. Its number among the models of the entries is its [`InstanceId`](rsz_core::InstanceId).
#[derive(Clone, Debug)]
pub struct ModelPlace {
    /// Its name in the scenery.
    pub name: Option<Name>,
    /// The file without its extension; nothing when it isn't there.
    pub path: Option<Arc<str>>,
    /// The folder its materials are looked for in.
    pub folder: Arc<str>,
    /// The name of its skin.
    pub skin: Option<Name>,
    /// The text on its display, whose name begins with a star.
    pub text: Option<Name>,
    /// From the frame of the model to the world.
    pub transform: DMat4,
    /// It isn't seen nearer than that, metres.
    pub nearest: f32,
    /// It isn't seen farther than that; infinite for no limit.
    pub farthest: f32,
    /// The states of its lights.
    pub lights: Arc<[f32]>,
    /// The colours of its lights, 0 to 1.
    pub colours: Arc<[Option<[f32; 3]>]>,
    /// The lights go on and off gradually.
    pub gradual: bool,
    /// Its squares are ground, seen from any distance.
    pub terrain: bool,
    /// How far it reaches from its place, metres. Known only for those which are seen from any distance; 0 for the rest.
    pub reach: f32,
}

/// The transform of a model: turned about `z` first, then `x`, then `y`.
pub fn transform_of(model: &rsz_scenery::Model) -> DMat4 {
    let angles = model.angles.as_dvec3() * (std::f64::consts::PI / 180.0);
    let turn = DQuat::from_rotation_y(angles.y)
        * DQuat::from_rotation_x(angles.x)
        * DQuat::from_rotation_z(angles.z);
    DMat4::from_scale_rotation_translation(model.scale.as_dvec3(), turn, model.position)
}

/// The models of a scenery, and what of them events move.
#[derive(Debug, Default)]
pub struct Places {
    /// By their numbers.
    pub models: Vec<ModelPlace>,
    /// The submodels events move, in lower case, by the paths of the models.
    pub moved: HashMap<Arc<str>, HashSet<String>>,
    /// Models whose file isn't there.
    pub missing: Vec<String>,
}

fn shared(known: &mut HashSet<Arc<str>>, text: String) -> Arc<str> {
    if let Some(known) = known.get(text.as_str()) {
        return Arc::clone(known);
    }
    let text: Arc<str> = text.into();
    known.insert(Arc::clone(&text));
    text
}

impl Places {
    /// Finds the files of all models of a scenery. Those `trees` knows have none.
    pub fn find(files: &Vfs, entries: &[Entry], trees: Option<&Trees>, making: &Making) -> Self {
        Self::find_with(files, entries, &HashMap::new(), trees, making)
    }

    /// The same with the models of `stand_ins` in the place of those of their numbers, as far as they are among the grown trees.
    pub fn find_with(
        files: &Vfs,
        entries: &[Entry],
        stand_ins: &HashMap<usize, Model>,
        trees: Option<&Trees>,
        making: &Making,
    ) -> Self {
        let mut places = Self::default();
        let mut known: HashSet<Arc<str>> = HashSet::new();
        let mut paths: HashMap<Name, (Option<Arc<str>>, Arc<str>)> = HashMap::new();
        let mut missing: HashSet<Name> = HashSet::new();
        let mut names: HashMap<Name, Vec<usize>> = HashMap::new();
        for entry in entries {
            let Item::Model(model) = &entry.item else { continue };
            let is_grown = |tree: &&Model| trees.is_some_and(|trees| trees.name_of(&tree.model).is_some());
            let model = stand_ins
                .get(&places.models.len())
                .filter(is_grown)
                .unwrap_or(model);
            let (path, folder) = paths
                .entry(model.model.clone())
                .or_insert_with(|| {
                    let path = trees
                        .and_then(|trees| trees.name_of(&model.model))
                        .or_else(|| model_file(files, &model.model))
                        .map(|path| shared(&mut known, path));
                    (path, shared(&mut known, material_folder(&model.model)))
                })
                .clone();
            if path.is_none() && !matches!(&*model.model, "notload" | "none" | "") {
                missing.insert(model.model.clone());
            }
            if let Some(name) = &model.node.name {
                names.entry(name.clone()).or_default().push(places.models.len());
            }
            let text = model.skin.as_ref().filter(|skin| skin.starts_with('*')).cloned();
            places.models.push(ModelPlace {
                name: model.node.name.clone(),
                path,
                folder,
                skin: model.skin.clone().filter(|_| text.is_none()),
                text,
                transform: transform_of(model),
                nearest: if model.terrain {
                    0.0
                } else {
                    model.node.range_min.max(0.0) as f32
                },
                farthest: if model.node.range_max < 0.0 || model.terrain {
                    f32::INFINITY
                } else {
                    model.node.range_max as f32
                },
                lights: model.lights.iter().copied().collect(),
                colours: model
                    .light_colours
                    .iter()
                    .map(|colour| colour.map(|colour| colour.map(|part| f32::from(part) / 255.0)))
                    .collect(),
                gradual: model.light_transition,
                terrain: model.terrain,
                reach: 0.0,
            });
        }
        places.missing = missing.iter().map(ToString::to_string).collect();
        places.missing.sort();
        places.find_moved(entries, &names);
        places.measure(files, trees, making);
        places
    }

    /// Adds models which aren't of the entries of the scenery, behind all others.
    pub fn add(&mut self, others: Self) {
        self.models.extend(others.models);
        self.missing.extend(others.missing);
    }

    /// Looks which models reach far: pieces of ground, viaducts, rows of houses. They are seen when their place isn't. The files are
    /// read for it, which has them in the memory of the system when they are needed.
    fn measure(&mut self, files: &Vfs, trees: Option<&Trees>, making: &Making) {
        let mut paths: Vec<Arc<str>> = self
            .models
            .iter()
            .filter(|model| model.farthest > SEEN_FAR)
            .filter_map(|model| model.path.clone())
            .collect();
        paths.sort();
        paths.dedup();
        let faults = rsz_text::Diagnostics::default();
        let radii: HashMap<Arc<str>, f32> = paths
            .into_par_iter()
            .filter_map(|path| {
                if let Some(radius) = trees.and_then(|trees| trees.radius(&path)) {
                    return Some((path, radius));
                }
                let options = rsz_model::LoadOptions {
                    simplify: false,
                    ..making.of_scenery()
                };
                let model = rsz_model::eu07m::Rigged::load(files, &path, &options, &faults).ok()?;
                let bounds = model.model.bounds()?;
                let radius = bounds.min.abs().max(bounds.max.abs()).length();
                Some((path, radius))
            })
            .collect();
        for model in &mut self.models {
            let radius = model.path.as_ref().and_then(|path| radii.get(path));
            let scale = model
                .transform
                .x_axis
                .length()
                .max(model.transform.y_axis.length());
            model.reach = radius.map_or(0.0, |radius| radius * scale as f32);
        }
    }

    fn find_moved(&mut self, entries: &[Entry], names: &HashMap<Name, Vec<usize>>) {
        for entry in entries {
            let Item::Event(event) = &entry.item else { continue };
            let Action::Animation(animation) = &event.action else {
                continue;
            };
            let submodel = match animation {
                Animation::Rotate { submodel, .. }
                | Animation::Translate { submodel, .. }
                | Animation::Digital { submodel, .. }
                | Animation::File { submodel, .. } => submodel,
                Animation::Clip { .. } | Animation::Channel { .. } => continue,
            };
            let targets = event
                .targets
                .iter()
                .filter_map(|target| names.get(target))
                .flatten();
            for target in targets {
                if let Some(path) = self.models.get(*target).and_then(|model| model.path.clone()) {
                    self.moved
                        .entry(path)
                        .or_default()
                        .insert(submodel.to_lowercase());
                }
            }
        }
    }

    /// Whether events move a submodel of a model.
    pub fn is_moved(&self, path: &str, submodel: &str) -> bool {
        self.moved
            .get(path)
            .is_some_and(|names| names.contains(&submodel.to_lowercase()))
    }
}

/// Which way is ahead for an entry `camera` of a scenery, as the yaw and the pitch of somebody walking. Its angles count from
/// `-z`, and turn to the left and up.
pub fn camera_view(camera: &rsz_scenery::Camera) -> (DVec3, f64, f64) {
    let [pitch, yaw, _] = camera
        .angles
        .to_array()
        .map(|angle| f64::from(angle).to_radians());
    (
        camera.position,
        rsz_walk::person::wrap(yaw + std::f64::consts::PI),
        pitch,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_core::glam::Vec3;

    #[test]
    fn a_model_is_turned_in_the_order_of_the_original() {
        let model = rsz_scenery::Model {
            node: rsz_scenery::Node::default(),
            position: DVec3::new(10.0, 0.0, 0.0),
            angles: Vec3::new(90.0, 90.0, 0.0),
            scale: Vec3::splat(2.0),
            model: "x".into(),
            skin: None,
            lights: Box::default(),
            light_colours: Box::default(),
            light_transition: true,
            terrain: false,
        };
        // z goes down by the turn about x, and stays there about y; y goes to z and from there to x
        let transform = transform_of(&model);
        let point = |x, y, z| transform.transform_point3(DVec3::new(x, y, z));
        assert!((point(0.0, 0.0, 1.0) - DVec3::new(10.0, -2.0, 0.0)).length() < 1e-9);
        assert!((point(0.0, 1.0, 0.0) - DVec3::new(12.0, 0.0, 0.0)).length() < 1e-9);
    }

    #[test]
    fn a_camera_looks_where_its_angles_say() {
        let camera = rsz_scenery::Camera {
            index: 0,
            position: DVec3::ZERO,
            angles: Vec3::new(0.0, 90.0, 0.0),
        };
        let (_, yaw, _) = camera_view(&camera);
        // a quarter turn to the left of -z is -x
        let ahead = rsz_walk::person::look(yaw, 0.0) * DVec3::Z;
        assert!((ahead - DVec3::NEG_X).length() < 1e-6, "{ahead}");
    }
}
