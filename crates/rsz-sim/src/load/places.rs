// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/AnimModel.cpp (rotation_scale, Init)
//! What stands where: the models and the sounds of a scenery, by their numbers among the entries of their kind.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rsz_core::glam::{DMat4, DQuat, DVec3, Vec3};
use rsz_scenery::{Entry, Item, Name};
use rsz_track::parted::{Kept, Parted};
use rsz_vfs::Vfs;
use serde::{Deserialize, Serialize};

/// A model of the scenery. Its place in the list is its [`InstanceId`](rsz_core::InstanceId).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModelPlace {
    /// Its name in the scenery.
    pub name: Option<Name>,
    /// The file without its extension; nothing when it isn't there.
    pub path: Option<Arc<str>>,
    /// The folder its materials are looked for in, with a slash at the end.
    pub folder: Arc<str>,
    /// The name of its skin.
    pub skin: Option<Name>,
    /// From the frame of the model to the world.
    pub transform: DMat4,
    /// Its turn about the axes as the scenery has it \[deg\].
    pub angles: Vec3,
    /// It isn't seen nearer than that \[m\].
    pub nearest: f32,
    /// It isn't seen farther than that; infinite for no limit \[m\].
    pub farthest: f32,
    /// The states of its lights as the scenery has them.
    pub lights: Arc<[f32]>,
}

impl ModelPlace {
    /// Where it stands.
    pub fn position(&self) -> DVec3 {
        self.transform.w_axis.truncate()
    }
}

/// Makes the same text one text again.
fn share(known: &mut HashSet<Arc<str>>, text: &mut Arc<str>) {
    match known.get(text) {
        Some(same) => *text = Arc::clone(same),
        None => {
            known.insert(Arc::clone(text));
        }
    }
}

impl Kept for ModelPlace {
    /// A few files stand in a scenery over and over.
    fn share(things: &mut [Self]) {
        let mut known = HashSet::new();
        let dark: Arc<[f32]> = Arc::default();
        for model in things {
            let words = [model.name.as_mut(), model.path.as_mut(), model.skin.as_mut()];
            let words = words.into_iter().flatten().chain([&mut model.folder]);
            words.for_each(|word| share(&mut known, word));
            if model.lights.is_empty() {
                model.lights = Arc::clone(&dark);
            }
        }
    }
}

/// The models of a scenery by their numbers.
pub type Models = Parted<ModelPlace>;

/// A sound of the scenery. Its place in the list is its [`SoundId`](rsz_events::SoundId).
#[derive(Clone, Debug, PartialEq)]
pub struct SoundPlace {
    /// Its name.
    pub name: Option<Name>,
    /// Where it is.
    pub position: DVec3,
    /// How far it is heard \[m\]; negative: everywhere.
    pub range: f64,
    /// The files, one of which is drawn.
    pub files: Vec<Name>,
}

/// The models and the sounds of a scenery.
#[derive(Debug, Default)]
pub struct Places {
    /// By their numbers.
    pub models: Models,
    /// By their numbers.
    pub sounds: Vec<SoundPlace>,
    /// Models whose files aren't there.
    pub missing: Vec<String>,
}

/// The transform of a model: turned about `z` first, then `x`, then `y`.
pub fn transform_of(model: &rsz_scenery::Model) -> DMat4 {
    let angles = model.angles.as_dvec3() * (std::f64::consts::PI / 180.0);
    let turn = DQuat::from_rotation_y(angles.y)
        * DQuat::from_rotation_x(angles.x)
        * DQuat::from_rotation_z(angles.z);
    DMat4::from_scale_rotation_translation(model.scale.as_dvec3(), turn, model.position)
}

/// Where the file of a model of the scenery is, without its extension: that of the format EU07M goes first, then the binary one,
/// wherever they are.
pub(super) fn model_file(files: &Vfs, name: &str) -> Option<String> {
    let name = name.replace('\\', "/").to_lowercase();
    let name = name.trim_start_matches(['/', '#']);
    let stem = name
        .strip_suffix(".t3d")
        .or_else(|| name.strip_suffix(".e3d"))
        .or_else(|| name.strip_suffix(".ng3d"))
        .unwrap_or(name);
    if stem.is_empty() || stem == "notload" || stem == "none" {
        return None;
    }
    let ways = ["ng3d", "e3d", "t3d"].into_iter().flat_map(|ending| {
        [stem.to_owned(), format!("models/{stem}")].map(|path| (format!("{path}.{ending}"), path))
    });
    ways.into_iter()
        .find(|(file, _)| files.find(file).is_some())
        .map(|(_, path)| path)
}

pub(super) fn material_folder(name: &str) -> String {
    let name = name.replace('\\', "/").to_lowercase();
    match name.trim_start_matches('/').rsplit_once('/') {
        Some((folder, _)) => format!("textures/{folder}/"),
        None => "textures/".to_owned(),
    }
}

impl Places {
    /// Of the entries of a scenery, in their order.
    pub fn find(files: &Vfs, entries: &[Entry]) -> Self {
        let mut places = Self::default();
        let mut models = Vec::new();
        let mut known: HashMap<Name, (Option<Arc<str>>, Arc<str>)> = HashMap::new();
        for entry in entries {
            match &entry.item {
                Item::Model(model) => {
                    let (path, folder) = known
                        .entry(model.model.clone())
                        .or_insert_with(|| {
                            let path = model_file(files, &model.model);
                            if path.is_none() && !matches!(&*model.model, "" | "notload" | "none") {
                                places.missing.push(model.model.to_string());
                            }
                            (path.map(Arc::from), material_folder(&model.model).into())
                        })
                        .clone();
                    let farthest = model.node.range_max as f32;
                    models.push(ModelPlace {
                        name: model.node.name.clone(),
                        path,
                        folder,
                        skin: model.skin.clone(),
                        transform: transform_of(model),
                        angles: model.angles,
                        nearest: model.node.range_min.max(0.0) as f32,
                        farthest: if farthest < 0.0 { f32::INFINITY } else { farthest },
                        lights: model.lights.iter().copied().collect(),
                    });
                }
                Item::Sound(sound) => places.sounds.push(SoundPlace {
                    name: sound.node.name.clone(),
                    position: sound.position,
                    range: sound.node.range_max,
                    files: sound.files.clone(),
                }),
                _ => {}
            }
        }
        places.models = models.into();
        places
    }
}
