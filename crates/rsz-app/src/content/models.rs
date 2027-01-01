// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/MdlMngr.cpp in where models are looked for, model/Model3d.cpp (instance_parts)
//! The models: found, read on any thread, and what the game has to know of them once their triangles are on the card.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

use rsz_core::glam::Vec3;
use rsz_model::eu07m::{LightVertex, Rigged, RiggedError};
use rsz_model::rig::{Pose, Rig};
use rsz_model::{Aabb, Animation, Kind, LoadOptions, Model, Submodel, SubmodelId, Surface};
use rsz_render::PreparedModel;
use rsz_render::material::ModelMaterials;
use rsz_render::mesh::PrepareOptions;
use rsz_text::Diagnostics;
use rsz_vfs::Vfs;

use crate::content::Making;
use crate::content::behaviour::{self, Behaviour};
use crate::content::knob::Seat;
use crate::content::materials::{MaterialSpec, Materials};
use crate::content::trees::{self, Look};

/// How many lights a model of the scenery can have.
pub const LIGHTS: usize = 8;
/// The names of the parts a model has for winter, spring, summer and autumn.
pub const SEASONS: [&str; 4] = [
    "winter_variant",
    "spring_variant",
    "summer_variant",
    "autumn_variant",
];
/// How high the part of a trunk is which one can bump into, metres.
const WITHIN_REACH: f32 = 3.0;
/// Models kept for whoever asks for their triangles again, by the bytes of these.
const KEPT_BYTES: usize = 256 << 20;

/// Where the file of a model of the scenery is, without its extension: that of the format EU07M goes first, then the binary one, wherever
/// they are.
pub fn model_file(files: &Vfs, name: &str) -> Option<String> {
    let name = name.replace('\\', "/").to_lowercase();
    let name = name.trim_start_matches('/');
    let stem = name
        .strip_suffix(".t3d")
        .or_else(|| name.strip_suffix(".e3d"))
        .or_else(|| name.strip_suffix(".ng3d"))
        .unwrap_or(name);
    if stem.is_empty() || stem == "notload" || stem == "none" {
        return None;
    }
    for extension in ["ng3d", "e3d", "t3d"] {
        for path in [stem.to_owned(), format!("models/{stem}")] {
            if files.find(&format!("{path}.{extension}")).is_some() {
                return Some(path);
            }
        }
    }
    None
}

/// The folder the materials of a model of the scenery are looked for in: that of its name, among the textures.
pub fn material_folder(name: &str) -> String {
    let name = name.replace('\\', "/").to_lowercase();
    let name = name.trim_start_matches('/');
    match name.rfind('/') {
        Some(slash) => format!("textures/{}", &name[..=slash]),
        None => "textures/".to_owned(),
    }
}

/// What the game knows of a model without its triangles.
#[derive(Clone, Debug)]
pub struct ModelInfo {
    /// The tree of the submodels, with the same numbers, but without triangles.
    pub tree: Model,
    /// The lit part and the dark part of each light.
    pub lights: [[Option<u32>; 2]; LIGHTS],
    /// How many lights it has, counting up to the last one.
    pub light_count: usize,
    /// The parts for winter, spring, summer and autumn.
    pub seasons: [Option<u32>; 4],
    /// The displays of texts.
    pub displays: Vec<SubmodelId>,
    /// Something in it moves with the time of the day.
    pub has_clock: bool,
    /// The box around it at rest.
    pub bounds: Option<Aabb>,
    /// Its clips and channels, without the weights of its corners, if it has any.
    pub rig: Option<Arc<Rig>>,
    /// The parts of lamps which share a mesh with others: the light, whether it is the lit part, and its number in the renderer. They
    /// are known once the model is ready for the card.
    pub shared_lamps: Vec<(u8, bool, u32)>,
    /// The knobs whose definition knows no axis of theirs, by the submodels they are called by: which submodel turns, and how it sits.
    pub knobs: Vec<(SubmodelId, (SubmodelId, Seat))>,
    /// The buttons whose definition would push them out of sight, and how far they go in instead, in their own frame.
    pub buttons: Vec<(SubmodelId, f32)>,
    /// What its components do, if it has any which do something.
    pub behaviour: Option<Arc<Behaviour>>,
}

fn moves_by_time(animation: Animation) -> bool {
    !matches!(animation, Animation::None | Animation::Billboard)
}

impl ModelInfo {
    /// Of a model.
    pub fn of(model: &Model) -> Self {
        let find = |name: &str| model.find(name).map(|id| id.index() as u32);
        let mut lights = [[None; 2]; LIGHTS];
        for (number, light) in lights.iter_mut().enumerate() {
            *light = [
                find(&format!("Light_On{number:02}")),
                find(&format!("Light_Off{number:02}")),
            ];
        }
        let count = lights.iter().rposition(|light| light.iter().any(Option::is_some));
        let mut tree = Model::default();
        let mut ids: Vec<SubmodelId> = Vec::with_capacity(model.len());
        for (_, submodel) in model.iter() {
            let kind = match &submodel.kind {
                Kind::Mesh(_) | Kind::Stars(_) => Kind::Group,
                other => other.clone(),
            };
            // a parent comes before what hangs on it
            let parent = submodel
                .parent()
                .and_then(|parent| ids.get(parent.index()).copied());
            let mut bare = Submodel::new(submodel.name.clone(), kind);
            bare.animation = submodel.animation;
            bare.animated = submodel.animated;
            bare.transform = submodel.transform;
            bare.visible = submodel.visible;
            ids.push(tree.add(parent, bare));
        }
        let has_clock = tree.iter().any(|(_, submodel)| moves_by_time(submodel.animation));
        let displays = tree
            .iter()
            .filter(|(_, submodel)| submodel.kind == Kind::Text)
            .map(|(id, _)| id)
            .collect();
        Self {
            lights,
            light_count: count.map_or(0, |last| last + 1),
            seasons: SEASONS.map(find),
            displays,
            has_clock,
            bounds: model.bounds(),
            tree,
            rig: None,
            shared_lamps: Vec::new(),
            knobs: Vec::new(),
            buttons: Vec::new(),
            behaviour: None,
        }
    }

    /// The same of a model with what moves it, and with the lamps whose corners share a mesh with others.
    pub fn rigged(rigged: &Rigged) -> Self {
        let mut info = Self::of(&rigged.model);
        if !rigged.rig.clips.is_empty() || !rigged.rig.channels.is_empty() {
            let mut rig = rigged.rig.clone();
            // the weights of the corners are for the card alone
            rig.skins = Vec::new();
            rig.skeletons = Vec::new();
            info.rig = Some(Arc::new(rig));
        }
        let slots = rigged.light_vertices.iter().flat_map(|(_, corners)| corners);
        let last = slots.filter_map(|corner| match corner {
            LightVertex::Lit(slot) | LightVertex::Dark(slot) => Some(usize::from(*slot) + 1),
            LightVertex::Always => None,
        });
        let count = last.filter(|count| *count <= LIGHTS).max().unwrap_or(0);
        info.light_count = info.light_count.max(count);
        if let Some(behaviour) = Behaviour::of(rigged, &info.tree) {
            info.light_count = info.light_count.max(behaviour.lamp_count().min(LIGHTS));
            info.behaviour = Some(Arc::new(behaviour));
        }
        info
    }

    /// With the parts of lamps the model for the card has. Nothing if there are none.
    pub fn with_lamps_of(&self, model: &PreparedModel) -> Option<Self> {
        let mut states = Vec::new();
        let mut found = Vec::new();
        for slot in 0..self.light_count.min(LIGHTS) as u8 {
            model.light(slot, true, &mut states);
            let parts = states.drain(..);
            found.extend(parts.map(|part| (slot, part.visible == Some(true), part.submodel)));
        }
        (!found.is_empty()).then(|| Self {
            shared_lamps: found,
            ..self.clone()
        })
    }

    /// Where its submodels are with some clips at a share of their lengths: nothing for those the clips don't move.
    pub fn at_clips<'c>(&self, clips: impl Iterator<Item = (&'c str, f32)>) -> Option<Pose> {
        let rig = self.rig.as_ref()?;
        let mut pose = None;
        for (name, share) in clips {
            if let Some(clip) = rig.clip(name).and_then(|number| rig.clips.get(number)) {
                let pose = pose.get_or_insert_with(|| Pose::new(&self.tree));
                clip.apply(share * clip.duration, 1.0, None, pose, rig.rest());
            }
        }
        pose
    }

    /// Whether it moves without any event: by clips which play on their own, or by channels, which have a value from the start.
    pub fn moves_by_itself(&self) -> bool {
        self.rig
            .as_ref()
            .is_some_and(|rig| !rig.channels.is_empty() || rig.clips.iter().any(|clip| clip.autoplay))
    }

    /// Whether nothing changes in it but the leaves the wind sways, all of a kind alike.
    pub fn only_sways(&self) -> bool {
        let sways = |animation| matches!(animation, Animation::Wind);
        let calm = Self {
            has_clock: false,
            tree: Model::default(),
            ..self.clone()
        };
        let mut moving = self.tree.iter().map(|(_, submodel)| submodel.animation);
        self.has_clock && calm.is_still() && moving.all(|own| sways(own) || !moves_by_time(own))
    }

    /// Whether nothing the game does changes how it looks, so that it is drawn with the scenery which stands still.
    pub fn is_still(&self) -> bool {
        self.light_count == 0
            && self.displays.is_empty()
            && !self.has_clock
            && !self.moves_by_itself()
            && self.behaviour.is_none()
            && self.seasons.iter().all(Option::is_none)
    }

    /// The submodels the game shows, hides or lights.
    fn alone(&self) -> HashSet<u32> {
        let mut alone: HashSet<u32> = self.lights.iter().flatten().flatten().copied().collect();
        alone.extend(self.seasons.iter().flatten());
        alone.extend(self.behaviour.iter().flat_map(|behaviour| behaviour.alone()));
        for display in &self.displays {
            alone.extend(self.tree.branch(*display).map(|id| id.index() as u32));
        }
        alone
    }
}

/// The triangles of a model with the bones, clips and channels which move it, if its file has any: that is so for the format EU07M.
#[derive(Clone)]
pub struct SharedModel(Arc<Rigged>);

impl SharedModel {
    /// With what moves it.
    pub fn rigged(&self) -> &Rigged {
        &self.0
    }

    /// The model, to be changed: a copy of its own if somebody else has it as well.
    pub fn to_change(&mut self) -> &mut Model {
        &mut Arc::make_mut(&mut self.0).model
    }
}

impl From<Rigged> for SharedModel {
    fn from(rigged: Rigged) -> Self {
        Self(Arc::new(rigged))
    }
}

impl std::ops::Deref for SharedModel {
    type Target = Model;

    fn deref(&self) -> &Model {
        &self.0.model
    }
}

/// A model read, with the files of its materials.
#[derive(Clone)]
pub struct LoadedModel {
    /// With its triangles.
    pub model: SharedModel,
    /// Without them.
    pub info: Arc<ModelInfo>,
    /// What the names of the materials in it stand for.
    pub materials: Vec<(String, Option<Arc<MaterialSpec>>)>,
    /// Of a tree, which sways: the names of the materials of its leaves. Nothing for all else.
    pub leaves: Option<HashSet<String>>,
    /// The names of the materials cut out of their textures: leaves, wire fences. Only of the scenery.
    pub cut_out: HashSet<String>,
    /// Of a generated tree: how each of its materials is drawn.
    pub grown: Option<Arc<HashMap<String, Look>>>,
}

impl LoadedModel {
    /// Of a model without materials.
    #[cfg(test)]
    pub(crate) fn of_model(model: Model) -> Self {
        Self {
            info: Arc::new(ModelInfo::of(&model)),
            model: SharedModel(Arc::new(Rigged {
                rig: Rig::new(&model),
                model,
                components: Vec::new(),
                light_vertices: Vec::new(),
            })),
            materials: Vec::new(),
            leaves: None,
            cut_out: HashSet::new(),
            grown: None,
        }
    }

    /// The same materials on another model.
    pub fn with_model(self, rigged: Rigged) -> Self {
        Self {
            info: Arc::new(ModelInfo::rigged(&rigged)),
            model: rigged.into(),
            ..self
        }
    }

    /// Hangs something which can move on a submodel, in the model and in what is known of it alike.
    ///
    /// # Panics
    /// As [`Model::add`] does.
    pub fn add(&mut self, parent: SubmodelId, submodel: Submodel) -> SubmodelId {
        let mut bare = Submodel::new(submodel.name.clone(), Kind::Group);
        (bare.animated, bare.visible) = (submodel.animated, submodel.visible);
        bare.transform = submodel.transform;
        Arc::make_mut(&mut self.info).tree.add(Some(parent), bare);
        self.model.to_change().add(Some(parent), submodel)
    }

    /// Lets the submodels of these names, given in lower case, be moved though the file of the model doesn't say that they can: the original does
    /// it for each submodel an event of the scenery turns or shifts.
    pub fn let_move(&mut self, names: &HashSet<String>) {
        let found: Vec<SubmodelId> = names.iter().filter_map(|name| self.model.find(name)).collect();
        if found.iter().all(|id| self.model[*id].animated) {
            return;
        }
        let model = self.model.to_change();
        let info = Arc::make_mut(&mut self.info);
        for id in found {
            model[id].animated = true;
            info.tree[id].animated = true;
            if let Some(behaviour) = &mut info.behaviour {
                Arc::make_mut(behaviour).let_move(id);
            }
        }
    }
}

/// How a model is read.
#[derive(Clone, Copy)]
pub enum Purpose<'p> {
    /// It stands in the scenery.
    Scenery,
    /// The same, as the player wants the scenery made.
    Made(&'p Making),
    /// It is of a vehicle, which moves the submodels of these names.
    Vehicle(&'p (dyn Fn(&str) -> bool + Sync)),
    /// The same, and whether it gets simplified levels to be drawn with from afar.
    VehicleMade(&'p (dyn Fn(&str) -> bool + Sync), bool),
}

/// Reads a model and finds its materials.
pub fn load(
    files: &Vfs,
    materials: &Materials,
    path: &str,
    folder: &str,
    purpose: Purpose<'_>,
    diagnostics: &Diagnostics,
) -> Result<LoadedModel, RiggedError> {
    let options = match purpose {
        Purpose::Scenery => LoadOptions::scenery(),
        Purpose::Made(making) => making.of_scenery(),
        Purpose::Vehicle(moves) => LoadOptions::vehicle(moves),
        Purpose::VehicleMade(moves, simplify) => LoadOptions {
            simplify,
            ..LoadOptions::vehicle(moves)
        },
    };
    let mut rigged = Rigged::load(files, path, &options, diagnostics)?;
    behaviour::make_ready(&mut rigged);
    let model = SharedModel(Arc::new(rigged));
    let mut seen = HashSet::new();
    let names = model.iter().filter_map(|(_, submodel)| match &submodel.surface {
        Surface::Material(name) => Some(name),
        _ => None,
    });
    let found: Vec<(String, Option<Arc<MaterialSpec>>)> = names
        .filter(|name| seen.insert((*name).clone()))
        .map(|name| (name.clone(), materials.find(folder, name)))
        .collect();
    let is_scenery = !matches!(purpose, Purpose::Vehicle(_) | Purpose::VehicleMade(..));
    let cut_out: HashSet<String> = found
        .iter()
        .filter(|(_, spec)| is_scenery && spec.as_ref().is_some_and(|spec| materials.has_holes(spec)))
        .map(|(name, _)| name.clone())
        .collect();
    let leaves = (is_scenery && rsz_render::nature::is_tree(path)).then(|| cut_out.clone());
    Ok(LoadedModel {
        info: Arc::new(ModelInfo::rigged(model.rigged())),
        model,
        materials: found,
        leaves,
        cut_out,
        grown: None,
    })
}

/// Makes a model ready for the card. `alone` tells the submodels something else moves or lights: they aren't joined with others.
pub fn prepare(
    loaded: &LoadedModel,
    named: &ModelMaterials,
    alone: &(dyn Fn(u32, &str) -> bool + Sync),
) -> PreparedModel {
    if loaded.grown.is_some() {
        return PreparedModel::tree(&loaded.model, named);
    }
    let own = loaded.info.alone();
    let stays = |id: SubmodelId, submodel: &Submodel| {
        let number = id.index() as u32;
        own.contains(&number) || alone(number, &submodel.name)
    };
    PreparedModel::rigged(
        loaded.model.rigged(),
        named,
        &PrepareOptions { join: Some(&stays) },
    )
}

/// Triangles one can stand on or bump into, in the frame of a model. What has holes, turns to the camera or is hidden is left out.
pub fn solid_triangles(
    loaded: &LoadedModel,
    materials: &Materials,
    skin: Option<&Arc<MaterialSpec>>,
) -> Vec<([Vec3; 3], Option<Arc<MaterialSpec>>)> {
    if loaded.grown.is_some() {
        let trunk = loaded
            .model
            .parts(|submodel: &Submodel| trees::is_solid(&submodel.name));
        let triangles = trunk.iter().flat_map(|part| part.triangles());
        // nobody gets to its upper half
        let near = triangles.filter(|triangle| triangle.iter().any(|corner| corner.y < WITHIN_REACH));
        return near.map(|triangle| (triangle, None)).collect();
    }
    let specs: HashMap<&str, &Option<Arc<MaterialSpec>>> = loaded
        .materials
        .iter()
        .map(|(name, spec)| (name.as_str(), spec))
        .collect();
    let keep = |submodel: &Submodel| {
        submodel.visible && submodel.drawn_at(0.0) && submodel.animation != Animation::Billboard
    };
    let mut triangles = Vec::new();
    for part in loaded.model.parts(keep) {
        let spec = match part.surface() {
            Surface::Material(name) => specs.get(name.as_str()).copied().cloned().flatten(),
            Surface::Skin(_) => skin.cloned(),
            Surface::Colour => None,
        };
        if spec.as_ref().is_some_and(|spec| materials.has_holes(spec)) {
            continue;
        }
        triangles.extend(part.triangles().map(|triangle| (triangle, spec.clone())));
    }
    triangles
}

struct Shelf {
    models: HashMap<String, LoadedModel>,
    order: VecDeque<(String, usize)>,
    bytes: usize,
    simplify: bool,
}

/// The last models read, so that who needs the triangles for walking doesn't read a file the card has just had.
pub struct ModelShelf(Mutex<Shelf>);

impl Default for ModelShelf {
    fn default() -> Self {
        Self::new(false)
    }
}

impl ModelShelf {
    /// `simplify`: models read for it get simplified levels to be drawn with from afar.
    pub fn new(simplify: bool) -> Self {
        Self(Mutex::new(Shelf {
            models: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            simplify,
        }))
    }

    /// Whether models read for it get simplified levels.
    pub fn simplifies(&self) -> bool {
        self.lock().simplify
    }

    /// A model from the shelf.
    pub fn get(&self, path: &str) -> Option<LoadedModel> {
        self.lock().models.get(path).cloned()
    }

    /// Puts a model on the shelf; the oldest ones make room.
    pub fn put(&self, path: &str, model: &LoadedModel) {
        let bytes = model
            .model
            .iter()
            .filter_map(|(_, submodel)| submodel.geometry())
            .map(|geometry| {
                let levels = geometry.levels().iter();
                let of_levels = levels.map(|level| level.vertices.len() * 48 + level.indices.len() * 4);
                geometry.vertices().len() * 48 + geometry.indices().len() * 4 + of_levels.sum::<usize>()
            })
            .sum::<usize>()
            + 1024;
        let mut shelf = self.lock();
        if shelf.models.insert(path.to_owned(), model.clone()).is_some() {
            return;
        }
        shelf.order.push_back((path.to_owned(), bytes));
        shelf.bytes += bytes;
        while shelf.bytes > KEPT_BYTES && shelf.order.len() > 1 {
            if let Some((oldest, bytes)) = shelf.order.pop_front() {
                shelf.models.remove(&oldest);
                shelf.bytes -= bytes;
            }
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shelf> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_of_materials() {
        assert_eq!(material_folder("bud\\Dom.t3d"), "textures/bud/");
        assert_eq!(material_folder("/dom.t3d"), "textures/");
    }

    #[test]
    fn lights_are_found_by_their_numbers() {
        let mut model = Model::default();
        let root = model.add(None, Submodel::new("lamp", Kind::Group));
        model.add(Some(root), Submodel::new("Light_On00", Kind::Group));
        model.add(Some(root), Submodel::new("Light_Off02", Kind::Group));
        let info = ModelInfo::of(&model);
        assert_eq!(info.light_count, 3);
        assert_eq!(info.lights[0], [Some(1), None]);
        assert_eq!(info.lights[2], [None, Some(2)]);
        assert!(!info.is_still());
        assert_eq!(info.tree.len(), model.len());
        assert_eq!(info.alone().len(), 2);
    }

    #[test]
    fn what_events_move_can_move() {
        let mut model = Model::default();
        let post = model.add(None, Submodel::new("post", Kind::Group));
        let bar = model.add(Some(post), Submodel::new("Bar", Kind::Group));
        let mut loaded = LoadedModel::of_model(model);
        let up = |loaded: &LoadedModel| {
            let motion = |id| (id == bar).then_some(rsz_model::Motion::Translate(Vec3::Y));
            let now = rsz_model::Surroundings {
                time: rsz_model::ClockTime::from_seconds(0.0),
                latitude_degrees: 52.0,
            };
            loaded.info.tree.pose(&now, |id| motion(id).unwrap_or_default())[bar.index()]
                .w_axis
                .y
        };
        assert_eq!(up(&loaded), 0.0);
        loaded.let_move(&HashSet::from(["bar".to_owned()]));
        assert_eq!(up(&loaded), 1.0);
        assert!(loaded.model[bar].animated && !loaded.model[post].animated);
    }

    #[test]
    fn grass_only_sways() {
        let blade = |animation| {
            let mut submodel = Submodel::new("blade", Kind::Group);
            submodel.animation = animation;
            submodel
        };
        let mut model = Model::default();
        model.add(None, blade(Animation::Wind));
        let grass = ModelInfo::of(&model);
        assert!(grass.only_sways() && !grass.is_still());
        model.add(None, blade(Animation::Hours));
        assert!(!ModelInfo::of(&model).only_sways(), "a clock is a clock");
        assert!(!ModelInfo::of(&Model::default()).only_sways());
    }

    #[test]
    fn clips_put_the_bones_at_a_share_of_their_length() {
        use rsz_model::rig::{Clip, ClipPart, Trs, VectorKeys, VectorTrack};

        let mut model = Model::default();
        let arm = model.add(None, Submodel::new("arm", Kind::Group));
        let mut rig = Rig::new(&model);
        let mut part = ClipPart::new(arm, Trs::IDENTITY);
        let keys = VectorKeys::Linear(vec![Vec3::ZERO, Vec3::Y * 3.0]);
        part.translation = VectorTrack::new(vec![0.0, 6.0], keys);
        rig.clips.push(Clip {
            name: "Pant1".into(),
            duration: 6.0,
            parts: vec![part],
            ..Clip::default()
        });
        rig.release(&mut model);
        let rigged = |rig: Rig, light_vertices| Rigged {
            model: model.clone(),
            rig,
            components: Vec::new(),
            light_vertices,
        };
        let info = ModelInfo::rigged(&rigged(rig.clone(), Vec::new()));
        assert!(info.is_still(), "nothing moves it till an event does");
        let pose = info
            .at_clips([("pant1", 0.5)].into_iter())
            .expect("it has the clip");
        let places = info.tree.pose(&Default::default(), |id| pose.motion(id));
        assert_eq!(places[arm.index()].w_axis.truncate(), Vec3::Y * 1.5);
        assert!(info.at_clips([("pant2", 0.5)].into_iter()).is_none());
        rig.clips[0].autoplay = true;
        assert!(!ModelInfo::rigged(&rigged(rig.clone(), Vec::new())).is_still());
        // a lamp which shares a mesh with others is a light all the same
        let corners = vec![LightVertex::Always, LightVertex::Lit(2)];
        let info = ModelInfo::rigged(&rigged(Rig::new(&model), vec![(arm, corners)]));
        assert!(info.light_count == 3 && info.rig.is_none());
    }

    #[test]
    fn a_plain_model_stands_still() {
        let mut model = Model::default();
        model.add(None, Submodel::new("house", Kind::Group));
        assert!(ModelInfo::of(&model).is_still());
    }

    #[test]
    fn models_get_simplified_levels_where_the_player_wants_them() {
        use rsz_model::Conditions;
        use rsz_vfs::{Layer, LayerSource};

        // a flat square of 20 by 20 m in 800 triangles
        let vertices = (0..21 * 21).map(|number| rsz_model::Vertex {
            position: Vec3::new((number % 21) as f32, 0.0, (number / 21) as f32),
            normal: Vec3::Y,
            ..Default::default()
        });
        let squares = (0..400_u32).flat_map(|number| {
            let first = number / 20 * 21 + number % 20;
            [first, first + 21, first + 1, first + 1, first + 21, first + 22]
        });
        let mesh = rsz_model::Geometry::new(vertices.collect(), Some(squares.collect())).expect("a grid");
        let mut plate = Submodel::new("plate", Kind::Mesh(mesh));
        (plate.passes, plate.max_distance_squared) = (rsz_model::Passes::Opaque, 1e6);
        let mut model = Model::default();
        model.add(None, plate);
        let bytes = rsz_model::e3d::write(&model, rsz_model::e3d::Precision::Full).expect("a file");
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::create_dir_all(folder.path().join("models")).expect("a folder in it");
        std::fs::write(folder.path().join("models/plate.e3d"), bytes).expect("the model");
        let layer = Layer::scan(LayerSource::installation(folder.path())).expect("a layer");
        let files = Vfs::new(vec![layer.into()]).expect("one layer");
        let materials = Materials::new(files.clone(), Conditions::default(), Arc::default());
        let levels = |purpose: Purpose<'_>| {
            let loaded = load(
                &files,
                &materials,
                "models/plate",
                "",
                purpose,
                &Diagnostics::default(),
            );
            let loaded = loaded.expect("the model");
            prepare(&loaded, &ModelMaterials::default(), &|_, _| false)
                .levels(0)
                .len()
        };
        let simplified = Making {
            model_simplify: true,
            ..Making::default()
        };
        assert_eq!(levels(Purpose::Made(&Making::default())), 0);
        assert!(levels(Purpose::Made(&simplified)) > 0);
        assert_eq!(
            levels(Purpose::VehicleMade(
                &|_| false,
                ModelShelf::default().simplifies()
            )),
            0
        );
        assert!(
            levels(Purpose::VehicleMade(
                &|_| false,
                ModelShelf::new(true).simplifies()
            )) > 0
        );
    }
}
