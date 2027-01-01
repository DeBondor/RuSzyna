// SPDX-License-Identifier: MPL-2.0
//! The vehicles as they are drawn: their models with what moves, their lamps, and the forms people walk in.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::Instant;

use rsz_core::glam::{DMat4, DVec3, Mat4, Vec3};
use rsz_core::{Frame, Pose, VehicleId};
use rsz_model::rig::Animator;
use rsz_model::{Motion, Submodel, SubmodelId};
use rsz_render::frame::{Instance, Lamp, LampShape, Shelter, SubmodelState, Surrounding};
use rsz_render::{MaterialId, ModelId, Renderer};
use rsz_scenery::Name;
use rsz_vehicle::own_wipers::has_own;
use rsz_vfs::UserDir;
use rsz_walk::VehicleWalk;
use rsz_weather::Season;
use rustc_hash::FxHashMap;

use crate::content::Content;
use crate::content::behaviour::Hang;
use crate::content::materials::MaterialSpec;
use crate::content::models::{ModelInfo, model_file};
use crate::content::vehicle::VehicleKind;
use crate::stage::book::Book;
use crate::stage::effects::known::Known;
use crate::stage::objects::surroundings;
use crate::stage::{Source, cone, ids, rooms};
use crate::world::scene::{Below, PartState, Scene, SceneLamp, VehicleModel, VehicleScene};
use crate::world::works::SectionScene;

/// Vehicles are drawn this near, metres.
const SEEN: f64 = 5000.0;
/// Over the last of them they fade, metres.
const FADES: f64 = 400.0;
/// The detailed cabs are, metres from the middle of the vehicle, and over so many more they fade into the simple ones.
const CABS: f64 = 30.0;
const CAB_FADES: f64 = 6.0;
/// The wipers of other vehicles are seen to move this near, metres.
const WIPERS: f64 = 120.0;
/// The boxes without rain are given for vehicles this near, metres.
const SHELTERS: f64 = 60.0;
/// The seasons of [`ModelInfo::seasons`].
const SEASONS: [Season; 4] = [Season::Winter, Season::Spring, Season::Summer, Season::Autumn];
/// The version of the kept forms: another one makes them anew.
const FORMS: u32 = 3;

/// What swings goes on by no more than this after it wasn't drawn for a while, s.
const LONGEST_SWING: f64 = 0.1;

struct Look {
    model: ModelId,
    season: Season,
    parts: Arc<[PartState]>,
    sections: Arc<[SectionScene]>,
    load: f32,
    sign: Option<(u32, bool)>,
    cabs: bool,
    /// Where the wipers found in the model were on their way.
    wipers: [f32; 2],
    pose: Option<Arc<[Mat4]>>,
    states: Arc<[SubmodelState]>,
    complete: bool,
    /// What swings in it, and the moment of it.
    hang: Hang,
    at: f64,
}

type Skins = [Option<MaterialId>; 4];
/// The materials of a livery as they were found.
type Specs = [Option<Arc<MaterialSpec>>; 4];
/// The models of a kind of vehicles.
type Models = Arc<[(VehicleModel, ModelId)]>;

/// A kind of vehicles as it is drawn.
struct Drawn {
    /// It keeps the address its own.
    _kind: Arc<VehicleKind>,
    models: Models,
    skins: Skins,
    /// The models of the loads some vehicle of it had, by their names. Nothing for a load without one.
    loads: Vec<(Option<Name>, Option<ModelId>)>,
}

/// Which looks the materials of a vehicle have, where there are several: the same for its name in each game of a seed (`hash_string`).
fn variant_of(name: &str, seed: u32) -> u32 {
    name.bytes().fold(2_166_136_261 ^ seed, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(16_777_619)
    })
}

/// What is kept of the vehicles from picture to picture.
#[derive(Default)]
pub struct Trains {
    /// By their addresses.
    kinds: FxHashMap<usize, Drawn>,
    /// The liveries of the others: nothing while they are read.
    liveries: HashMap<usize, (Arc<VehicleKind>, Option<Specs>)>,
    unread: Vec<Arc<VehicleKind>>,
    looks: FxHashMap<(VehicleId, VehicleModel), Look>,
    /// The vehicles there were in the last picture, in the order of their numbers.
    there: Vec<VehicleId>,
    /// The models of the bodies with wet glass and with wipers which can move, once they are on the card: of the vehicle whose cab the player is
    /// in, and of those around whose wipers work.
    bodies: FxHashMap<VehicleId, ModelId>,
    /// Such bodies are asked for before they are drawn: each once.
    asked: HashSet<ModelId>,
    /// The models of the adapters of couplers, by their names. Nothing for one whose file isn't there.
    adapters: HashMap<Name, Option<ModelId>>,
    wanted: Vec<ModelId>,
}

/// What a round needs of the stage.
pub(super) struct View<'v> {
    pub content: &'v Content,
    pub infos: &'v HashMap<ModelId, Arc<ModelInfo>>,
    pub sources: &'v mut HashMap<ModelId, Source>,
    pub book: &'v mut Book,
    pub scene: &'v Scene,
    pub eye: DVec3,
    /// The vehicle whose glass gets wet.
    pub wet: Option<VehicleId>,
    pub known: &'v HashMap<ModelId, Arc<Known>>,
}

/// How much of a thing is seen at a distance, when it ends at `far` and fades over the last `over` metres.
fn presence(away: f64, far: f64, over: f64) -> f32 {
    ((far - away) / over).clamp(0.0, 1.0) as f32
}

/// The number of a model of a kind of vehicles for the renderer.
fn model_of(renderer: &mut Renderer, view: &mut View<'_>, kind: &Arc<VehicleKind>, path: &str) -> ModelId {
    let id = renderer.resources.model(&kind.name_of(path));
    view.sources
        .entry(id)
        .or_insert_with(|| Source::Vehicle(Arc::clone(kind), path.into()));
    id
}

impl Trains {
    /// The model of a vehicle, if it was drawn already.
    pub(super) fn model_of(&self, vehicle: &VehicleScene, which: VehicleModel) -> Option<ModelId> {
        if let Some(body) = self
            .bodies
            .get(&vehicle.id)
            .filter(|_| which == VehicleModel::Main)
        {
            return Some(*body);
        }
        let drawn = self.kinds.get(&(Arc::as_ptr(&vehicle.kind) as usize))?;
        let found = drawn.models.iter().find(|(own, _)| *own == which);
        found.map(|(_, model)| *model)
    }

    /// The pose a model of a vehicle was drawn with. Nothing when all of it is at rest.
    pub(super) fn pose_of(&self, vehicle: &VehicleScene, which: VehicleModel) -> Option<&[Mat4]> {
        self.looks.get(&(vehicle.id, which))?.pose.as_deref()
    }

    /// The detailed cab of a vehicle at a place in it: its model, and its number, 1 the front one and 2 the rear one.
    pub(super) fn cab_at(&self, vehicle: &VehicleScene, place: DVec3) -> Option<(VehicleModel, u8)> {
        let own = vehicle.motion.pose.to_local(place);
        let number = if own.z < 0.0 { 2 } else { 1 };
        let models = vehicle.kind.models.iter().map(|(which, _)| *which);
        let cabs = || {
            models
                .clone()
                .filter(|which| matches!(which, VehicleModel::Cab(_)))
        };
        // one model may hold the cabs of both ends
        let which = cabs()
            .find(|which| *which == VehicleModel::Cab(number))
            .or_else(|| cabs().next())?;
        Some((which, number))
    }

    /// The models of a kind and its livery. Nothing until the files of that are read, which other threads do.
    fn models(
        &mut self,
        renderer: &mut Renderer,
        view: &mut View<'_>,
        kind: &Arc<VehicleKind>,
    ) -> Option<(Models, Skins)> {
        let address = Arc::as_ptr(kind) as usize;
        if let Some(drawn) = self.kinds.get(&address) {
            return Some((Arc::clone(&drawn.models), drawn.skins));
        }
        let skins = if kind.skin.is_some() {
            let (_, specs) = self.liveries.entry(address).or_insert_with(|| {
                self.unread.push(Arc::clone(kind));
                (Arc::clone(kind), None)
            });
            let specs = specs.take()?;
            self.liveries.remove(&address);
            view.book.skins(&mut renderer.resources, &specs, [false; 4])
        } else {
            [None; 4]
        };
        let models: Models = kind
            .models
            .iter()
            .map(|(which, path)| (*which, model_of(renderer, view, kind, path)))
            .collect();
        let drawn = Drawn {
            _kind: Arc::clone(kind),
            models: Arc::clone(&models),
            skins,
            loads: Vec::new(),
        };
        self.kinds.insert(address, drawn);
        Some((models, skins))
    }

    /// The model of what a vehicle of a kind carries, if it has one. The kind has to be known already.
    fn load(
        &mut self,
        renderer: &mut Renderer,
        view: &mut View<'_>,
        kind: &Arc<VehicleKind>,
        load: Option<&Name>,
    ) -> Option<ModelId> {
        let drawn = self.kinds.get_mut(&(Arc::as_ptr(kind) as usize))?;
        if let Some((_, model)) = drawn.loads.iter().find(|(known, _)| known.as_ref() == load) {
            return *model;
        }
        let path = kind.model_of_load(load.map(|load| &**load));
        let model = path.map(|path| model_of(renderer, view, kind, path));
        drawn.loads.push((load.cloned(), model));
        model
    }

    /// The kinds whose livery is to be read.
    pub(super) fn take_unread(&mut self) -> Vec<Arc<VehicleKind>> {
        std::mem::take(&mut self.unread)
    }

    /// The materials of the livery of a kind were found.
    pub(super) fn set_livery(&mut self, kind: Arc<VehicleKind>, specs: Specs) {
        self.liveries
            .insert(Arc::as_ptr(&kind) as usize, (kind, Some(specs)));
    }

    /// The models of the cabs of a vehicle, each with the pose and the states it was drawn with.
    pub(super) fn cabs<'t>(
        &'t self,
        vehicle: &'t VehicleScene,
    ) -> impl Iterator<Item = (ModelId, Option<&'t [Mat4]>, &'t [SubmodelState])> {
        let address = Arc::as_ptr(&vehicle.kind) as usize;
        let models = self.kinds.get(&address).map(|drawn| &*drawn.models);
        let cabs = models.unwrap_or_default().iter();
        cabs.filter(|(which, _)| matches!(which, VehicleModel::Cab(_)))
            .filter_map(|(which, model)| {
                let look = self.looks.get(&(vehicle.id, *which))?;
                Some((*model, look.pose.as_deref(), &*look.states))
            })
    }

    /// The models to be read although nothing draws them yet.
    pub(super) fn take_wanted(&mut self) -> Vec<ModelId> {
        std::mem::take(&mut self.wanted)
    }

    /// The body of a vehicle with glass on which rain lies and wipers which can move. It wears the livery of its vehicle, so it is a model of its
    /// own; until it is there the usual one is drawn. `had`: it was drawn so in the last picture.
    fn wet_body(
        &mut self,
        renderer: &mut Renderer,
        view: &mut View<'_>,
        vehicle: &VehicleScene,
        body: ModelId,
        had: bool,
    ) -> Option<ModelId> {
        let kind = &vehicle.kind;
        let has_wipers = has_own(&kind.def);
        let away = vehicle.motion.pose.position.distance(view.eye);
        let works = had || vehicle.works.wipers.iter().any(|(along, _)| *along > 0.0);
        let is_wet = view.wet == Some(vehicle.id) && (has_wipers || view.known.get(&body)?.has_glass);
        if !is_wet && !(has_wipers && works && away < WIPERS) {
            return None;
        }
        let (_, path) = kind
            .models
            .iter()
            .find(|(which, _)| *which == VehicleModel::Main)?;
        let skin = kind.skin.as_deref().unwrap_or_default();
        let id = renderer
            .resources
            .model(&format!("{}|{skin}|wet", kind.name_of(path)));
        view.sources
            .entry(id)
            .or_insert_with(|| Source::Body(Arc::clone(kind), path.as_str().into()));
        if view.infos.contains_key(&id) && renderer.resources.model_ball(id).is_some() {
            return Some(id);
        }
        if self.asked.insert(id) {
            self.wanted.push(id);
        }
        None
    }

    /// Adds what is seen of the vehicles.
    pub(super) fn add(
        &mut self,
        renderer: &mut Renderer,
        mut view: View<'_>,
        instances: &mut Vec<Instance>,
        lamps: &mut Vec<Lamp>,
        shelters: &mut Vec<Shelter>,
    ) {
        let scene = view.scene;
        let there = scene.vehicles.iter().map(|vehicle| vehicle.id);
        if !there.clone().eq(self.there.iter().copied()) {
            self.there.clear();
            self.there.extend(there);
            self.looks.retain(|(id, _), _| scene.vehicle(*id).is_some());
        }
        let riding = scene.player.map(|player| player.frame);
        let last = std::mem::take(&mut self.bodies);
        for vehicle in &scene.vehicles {
            let pose = vehicle.motion.pose;
            let away = pose.position.distance(view.eye);
            if away > SEEN || !pose.position.is_finite() {
                continue;
            }
            let Some((models, skins)) = self.models(renderer, &mut view, &vehicle.kind) else {
                continue;
            };
            let load = vehicle.works.load.kind.as_ref();
            let load = self.load(renderer, &mut view, &vehicle.kind, load);
            let load = load.map(|model| (VehicleModel::Load, model));
            let rides = riding == Some(Frame::Vehicle(vehicle.id));
            // a cab is there before the simple one goes
            let near = away < CABS || rides;
            let cab_presence = if rides {
                1.0
            } else {
                presence(away, CABS + CAB_FADES, CAB_FADES)
            };
            let whole = presence(away, SEEN, FADES);
            let variant = variant_of(&vehicle.name, view.content.seed as u32);
            let main = models.iter().find(|(which, _)| *which == VehicleModel::Main);
            let had = last.get(&vehicle.id);
            let wet =
                main.and_then(|(_, body)| self.wet_body(renderer, &mut view, vehicle, *body, had.is_some()));
            if let Some(body) = wet {
                self.bodies.insert(vehicle.id, body);
            }
            if had != wet.as_ref() {
                // the numbers of its submodels may be others
                self.looks.remove(&(vehicle.id, VehicleModel::Main));
            }
            for (which, model) in models.iter().chain(&load) {
                let model = &wet.filter(|_| *which == VehicleModel::Main).unwrap_or(*model);
                let is_cab = matches!(which, VehicleModel::Cab(_));
                if is_cab && cab_presence <= 0.0 {
                    continue;
                }
                let load = &vehicle.works.load;
                if matches!(which, VehicleModel::Load) && load.kind.is_some() && load.share <= 0.0 {
                    continue;
                }
                let number = match which {
                    VehicleModel::Main => 0,
                    VehicleModel::Interior => 1,
                    VehicleModel::Load => 2,
                    VehicleModel::Cab(cab) => 3 + u64::from(*cab),
                    VehicleModel::Attachment(place) => 256 + u64::from(*place),
                };
                let id = ids::VEHICLE | u64::from(vehicle.id.0) << 10 | number;
                let (pose_of_parts, states) = self.look(&view, vehicle, *which, *model, near);
                let mut transform = pose.matrix();
                if matches!(which, VehicleModel::Load) && load.offset != 0.0 {
                    transform *= DMat4::from_translation(DVec3::Y * f64::from(load.offset));
                }
                instances.push(Instance {
                    pose: pose_of_parts,
                    states,
                    skins,
                    place: match which {
                        VehicleModel::Cab(_) | VehicleModel::Interior => Surrounding::Inside,
                        _ => Surrounding::Open,
                    },
                    presence: if is_cab { cab_presence } else { whole },
                    variant,
                    ..Instance::new(id, *model, transform)
                });
            }
            for (number, adapter) in (0_u64..).zip(&vehicle.works.adapters) {
                let known = self
                    .adapters
                    .entry(Arc::clone(&adapter.model))
                    .or_insert_with(|| {
                        let path = model_file(&view.content.files, &adapter.model)?;
                        let model = renderer.resources.model(&path);
                        let source = || Source::Vehicle(Arc::clone(&vehicle.kind), path.as_str().into());
                        view.sources.entry(model).or_insert_with(source);
                        Some(model)
                    });
                let Some(model) = *known else { continue };
                let id = ids::VEHICLE | u64::from(vehicle.id.0) << 10 | 0x200 | number;
                let turn = if adapter.place.z < 0.0 {
                    std::f64::consts::PI
                } else {
                    0.0
                };
                let place = DMat4::from_translation(adapter.place) * DMat4::from_rotation_y(turn);
                instances.push(Instance {
                    skins,
                    variant,
                    ..Instance::new(id, model, pose.matrix() * place)
                });
            }
            if renderer.settings().look.headlight_picture {
                headlights(&vehicle.lamps, &vehicle.kind, &pose, lamps);
            } else {
                lamps.extend(vehicle.lamps.iter().filter_map(|own| lamp(own, &pose)));
            }
            if away < SHELTERS {
                shelters.push(shelter(&vehicle.kind, &pose));
            }
        }
    }

    /// The pose and the states of a model of a vehicle, made anew only when something of them changed.
    fn look(
        &mut self,
        view: &View<'_>,
        vehicle: &VehicleScene,
        which: VehicleModel,
        model: ModelId,
        cabs: bool,
    ) -> (Option<Arc<[Mat4]>>, Arc<[SubmodelState]>) {
        let works = &vehicle.works;
        let key = (vehicle.id, which);
        let known = view.known.get(&model).filter(|known| !known.moving.is_empty());
        let along = |end: usize| {
            works
                .wipers
                .get(end)
                .filter(|_| known.is_some())
                .map_or(0.0, |(along, _)| *along)
        };
        let wipers = [along(0), along(1)];
        if let Some(known) = self.looks.get(&key)
            && known.complete
            && known.model == model
            && known.season == view.scene.weather.season
            && known.cabs == cabs
            && Arc::ptr_eq(&known.parts, &vehicle.parts)
            && Arc::ptr_eq(&known.sections, &works.sections)
            && known.load == works.load.share
            && known.sign == works.sign
            && known.wipers == wipers
            && (!cabs || !swings(view, model))
        {
            return (known.pose.clone(), Arc::clone(&known.states));
        }
        let info = view.infos.get(&model);
        let now = view.scene.moment;
        let mut hang = Hang::default();
        if swings(view, model) {
            let mut dt = 0.0;
            if let Some(old) = self.looks.get_mut(&key).filter(|old| old.model == model) {
                dt = (now - old.at).clamp(0.0, LONGEST_SWING) as f32;
                hang = std::mem::take(&mut old.hang);
            }
            let motion = &vehicle.motion;
            hang.pass(&motion.pose.matrix(), motion.acceleration, dt);
        }
        let (pose, states) = match info {
            Some(info) => {
                let moved = known.into_iter().flat_map(|known| known.moved(wipers));
                look_of(info, which, vehicle, view.scene, cabs, moved, &mut hang)
            }
            None => (None, Vec::new()),
        };
        let look = Look {
            model,
            season: view.scene.weather.season,
            parts: Arc::clone(&vehicle.parts),
            sections: Arc::clone(&works.sections),
            load: works.load.share,
            sign: works.sign,
            cabs,
            wipers,
            pose,
            states: states.into(),
            complete: info.is_some(),
            hang,
            at: now,
        };
        let both = (look.pose.clone(), Arc::clone(&look.states));
        self.looks.insert(key, look);
        both
    }
}

/// Whether something swings in a model.
fn swings(view: &View<'_>, model: ModelId) -> bool {
    let behaviour = view.infos.get(&model).and_then(|info| info.behaviour.as_ref());
    behaviour.is_some_and(|behaviour| behaviour.swings())
}

/// The pose of a model of a vehicle and the states of its submodels. `hang` has what swings in it. `moved`: what moves in it besides the parts of the vehicle.
pub(crate) fn look_of(
    info: &ModelInfo,
    which: VehicleModel,
    vehicle: &VehicleScene,
    scene: &Scene,
    cabs: bool,
    moved: impl IntoIterator<Item = (SubmodelId, Motion)>,
    hang: &mut Hang,
) -> (Option<Arc<[Mat4]>>, Vec<SubmodelState>) {
    let mut motions: HashMap<SubmodelId, Motion> = moved.into_iter().collect();
    let mut states: HashMap<u32, SubmodelState> = HashMap::new();
    let of_this = || vehicle.parts.iter().filter(|part| part.model == which);
    let clips = info
        .rig
        .as_ref()
        .and_then(|_| info.at_clips(of_this().filter_map(|part| Some((&*part.submodel, part.clip?)))));
    for part in of_this().filter(|part| part.clip.is_none()) {
        // of several of one name the original knows the first
        if let Some(id) = info.tree.find(&part.submodel) {
            if part.motion != Motion::None {
                motions.insert(id, pushed(info, id, part.motion));
            }
            move_below(info, id, &part.below, &mut motions);
            if part.visible.is_none() && part.emission.is_none() {
                continue;
            }
            let number = id.index() as u32;
            let state = states.entry(number).or_insert_with(|| SubmodelState {
                submodel: number,
                ..SubmodelState::default()
            });
            state.visible = part.visible.or(state.visible);
            state.emission = part.emission.or(state.emission);
        }
    }
    if cabs && matches!(which, VehicleModel::Main | VehicleModel::Interior) {
        // the simple cabs make room for the detailed ones
        for (cab, _) in &vehicle.kind.models {
            let VehicleModel::Cab(cab) = cab else { continue };
            for id in info.tree.find_all(&format!("cab{cab}")) {
                let number = id.index() as u32;
                let state = states.entry(number).or_insert_with(|| SubmodelState {
                    submodel: number,
                    ..SubmodelState::default()
                });
                state.visible = Some(false);
            }
        }
    }
    if let Some((sign, lit)) = vehicle.works.sign.filter(|_| which == VehicleModel::Main) {
        let state = states.entry(sign).or_insert_with(|| SubmodelState {
            submodel: sign,
            ..SubmodelState::default()
        });
        state.emission = Some(if lit { 1.0 } else { 0.0 });
    }
    if which == VehicleModel::Main {
        for (part, of) in info.seasons.iter().zip(SEASONS) {
            let Some(part) = *part else { continue };
            let state = states.entry(part).or_insert_with(|| SubmodelState {
                submodel: part,
                ..SubmodelState::default()
            });
            state.visible = Some(of == scene.weather.season);
        }
    }
    if matches!(which, VehicleModel::Interior | VehicleModel::Load) {
        rooms::light(info, vehicle, &mut states);
    }
    if which == VehicleModel::Load {
        rooms::fill(info, vehicle, &mut states);
    }
    let hangs = info.behaviour.as_ref().filter(|own| own.has_springs());
    let pose = (!motions.is_empty() || clips.is_some() || hangs.is_some()).then(|| {
        let motion = |id| {
            let by_clip = clips.as_ref().map(|clips| clips.motion(id)).unwrap_or_default();
            if by_clip == Motion::None {
                motions.get(&id).copied().unwrap_or_default()
            } else {
                by_clip
            }
        };
        let now = surroundings(scene);
        let pose = match hangs {
            Some(behaviour) => behaviour.pose(&info.tree, &now, motion, hang),
            None => info.tree.pose(&now, motion),
        };
        pose.into()
    });
    let mut states: Vec<_> = states.into_values().collect();
    if let Some(behaviour) = &info.behaviour {
        // nothing of a vehicle sets a channel, as in the original
        behaviour.show(&Animator::default(), &|_, state| state == 1.0, &mut states);
    }
    states.sort_by_key(|state| state.submodel);
    (pose, states)
}

/// A button goes in no farther than one sees it.
fn pushed(info: &ModelInfo, id: SubmodelId, motion: Motion) -> Motion {
    let most = info.buttons.iter().find(|(button, _)| *button == id);
    match (motion, most) {
        (Motion::Translate(way), Some((_, most))) => Motion::Translate(way.clamp_length_max(*most)),
        _ => motion,
    }
}

/// Turns the submodels below one which have no names to be called by, or a knob where it sits.
fn move_below(info: &ModelInfo, id: SubmodelId, below: &Below, motions: &mut HashMap<SubmodelId, Motion>) {
    let turn = |turns: f32| Motion::Rotate {
        axis: Vec3::Y,
        degrees: turns * 360.0,
    };
    let tree = &info.tree;
    let children = |id| tree.get(id).map(Submodel::children).unwrap_or_default();
    match below {
        Below::Nothing => {}
        Below::Knob(turns) => {
            let own = info.knobs.iter().filter(|(knob, _)| *knob == id);
            motions.extend(own.map(|(_, (piece, seat))| (*piece, seat.turned(*turns))));
        }
        Below::Wiper(turns) => {
            let arm = children(id).first().copied();
            let blade = arm.and_then(|arm| children(arm).first().copied());
            motions.extend([arm, blade].into_iter().flatten().map(|id| (id, turn(*turns))));
        }
        Below::Drums(turns) => {
            for child in children(id) {
                let digit = tree
                    .get(*child)
                    .and_then(|drum| drum.name.chars().next()?.to_digit(10));
                if let Some(turns) = digit.and_then(|digit| turns.get(digit as usize)) {
                    motions.insert(*child, turn(*turns));
                }
            }
        }
    }
}

/// A lamp of the scene for the renderer. Nothing for one without light.
pub fn lamp(lamp: &SceneLamp, frame: &Pose) -> Option<Lamp> {
    let turned = lamp
        .direction
        .and_then(|direction| (frame.rotation * direction.as_dvec3()).as_vec3().try_normalize());
    let shape = match (lamp.direction, turned) {
        (Some(_), Some(direction)) if lamp.beam => LampShape::Beam {
            direction,
            outer: lamp.angle,
        },
        (Some(_), Some(direction)) => cone(direction, lamp.angle),
        (Some(_), None) => return None,
        (None, _) => LampShape::Point,
    };
    (lamp.colour.max_element() > 0.0).then(|| Lamp {
        position: frame.to_parent(lamp.position),
        colour: lamp.colour,
        range: lamp.range,
        shape,
        shadows: lamp.beam,
        beam: if lamp.beam { 1.0 } else { 0.0 },
        ..Lamp::default()
    })
}

/// The picture of the headlights is thrown from so far behind the middle of the vehicle, metres (`headlight_projector`).
const THROWN_FROM: f64 = 75.0;
/// The lamps of an end are so much stronger together than each by itself is for a plain cone: half of their number (`renderlight.factor`).
const TOGETHER: f32 = 0.5 / (0.45 / 3.0);

/// The lamps of a vehicle with those at the head of each end as one, which lights by its picture. The others stay by themselves.
fn headlights(own: &[SceneLamp], kind: &VehicleKind, pose: &Pose, lamps: &mut Vec<Lamp>) {
    lamps.extend(
        own.iter()
            .filter(|own| !own.beam)
            .filter_map(|own| lamp(own, pose)),
    );
    let (width, height) = kind.cross();
    for sign in [1.0, -1.0] {
        let of_end =
            |own: &&SceneLamp| own.beam && own.direction.is_some_and(|way| f64::from(way.z) * sign > 0.0);
        let mut lit = [false; 3];
        let (mut middle, mut count, mut last) = (DVec3::ZERO, 0.0, None);
        for own in own.iter().filter(of_end) {
            // the left one of either end is the one at +x (`looks::headlights`), and lights the left half of the picture
            let place = match own.position.x {
                x if x > 0.1 => 0,
                x if x < -0.1 => 2,
                _ => 1,
            };
            lit[place] = true;
            middle += own.position;
            count += 1.0;
            last = Some(own);
        }
        let Some(last) = last else { continue };
        let middle = DVec3::new(0.0, middle.y / count, middle.z / count);
        let whole = SceneLamp {
            position: middle,
            // it looks a metre down in a kilometre
            direction: Some(Vec3::new(0.0, -0.001, sign as f32)),
            colour: last.colour * TOGETHER,
            ..*last
        };
        lamps.extend(lamp(&whole, pose).map(|lamp| {
            let LampShape::Beam { direction, outer } = lamp.shape else {
                return lamp;
            };
            Lamp {
                shape: LampShape::Headlights {
                    direction,
                    outer,
                    back: (THROWN_FROM + middle.z.abs()) as f32,
                    up: (width.max(height) * 0.5 - middle.y) as f32,
                    lit,
                },
                ..lamp
            }
        }));
    }
}

pub(super) fn shelter(kind: &VehicleKind, pose: &Pose) -> Shelter {
    let (width, height) = kind.cross();
    // the roof and the walls themselves get wet
    let half = Vec3::new(
        width as f32 * 0.5 - 0.12,
        height as f32 * 0.5 - 0.3,
        kind.length() as f32 * 0.5 - 0.4,
    );
    Shelter {
        centre: pose.to_parent(DVec3::new(0.0, height * 0.5, 0.0)),
        rotation: pose.rotation,
        half: half.max(Vec3::splat(0.1)),
    }
}

/// What tells apart the vehicles whose forms people walk in differ: their files, but neither the skin nor the load.
pub fn form_key(kind: &VehicleKind) -> u64 {
    let mut hasher = DefaultHasher::new();
    (&kind.folder, &kind.type_name).hash(&mut hasher);
    for (which, path) in &kind.models {
        if !matches!(which, VehicleModel::Load) {
            (which, path).hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// How one walks in a kind of vehicles: from the kept forms, or worked out and kept.
pub fn form(content: &Content, kind: &VehicleKind, cache: Option<&UserDir>) -> VehicleWalk {
    let name = format!("walk/{:016x}.bin", mark_of(content, kind));
    if let Some(bytes) = cache
        .filter(|dir| dir.exists(&name))
        .and_then(|dir| dir.read(&name, 256 << 20).ok())
        && let Ok(form) = postcard::from_bytes(&bytes)
    {
        return form;
    }
    let start = Instant::now();
    let (form, report) = kind.build_form(
        &content.files,
        &content.materials,
        &content.shelf,
        &content.diagnostics,
    );
    tracing::info!(
        vehicle = kind.type_name,
        seconds = start.elapsed().as_secs_f32(),
        triangles = report.triangles_out,
        room = report.room_area,
        doors = form.openings.len(),
        seats = form.seats.len(),
        "a vehicle can be walked in"
    );
    if let Some(dir) = cache
        && let Ok(bytes) = postcard::to_stdvec(&form)
        && let Err(error) = dir.write(&name, &bytes)
    {
        tracing::warn!("the form of {} isn't kept: {error}", kind.type_name);
    }
    form
}

/// A number which is another one when any of the files a form is made of is.
fn mark_of(content: &Content, kind: &VehicleKind) -> u64 {
    let mut hasher = DefaultHasher::new();
    FORMS.hash(&mut hasher);
    let own = format!("{}{}", kind.folder, kind.type_name);
    let definitions = ["mmd", "fiz", "walk.toml"].map(|extension| format!("{own}.{extension}"));
    let models = kind
        .models
        .iter()
        .filter(|(which, _)| !matches!(which, VehicleModel::Load))
        .flat_map(|(_, path)| ["e3d", "t3d"].map(|extension| format!("{path}.{extension}")));
    for path in definitions.into_iter().chain(models) {
        let stamp = content.files.find(&path).and_then(|file| file.stamp().ok());
        path.hash(&mut hasher);
        stamp.map(|stamp| (stamp.size, stamp.modified)).hash(&mut hasher);
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_core::glam::DQuat;

    #[test]
    fn the_looks_of_a_vehicle_go_by_its_name() {
        // the numbers of FNV-1a of 32 bits
        assert_eq!(variant_of("", 0), 0x811c_9dc5);
        assert_eq!(variant_of("a", 0), 0xe40c_292c);
        assert_eq!(variant_of("foobar", 0), 0xbf9c_f968);
        assert_ne!(variant_of("foobar", 1), variant_of("foobar", 0));
    }

    #[test]
    fn a_lamp_goes_with_its_vehicle() {
        let own = SceneLamp {
            position: DVec3::new(0.0, 2.0, 8.0),
            direction: Some(Vec3::Z),
            colour: Vec3::ONE,
            range: 100.0,
            angle: 0.3,
            beam: true,
        };
        let frame = Pose {
            position: DVec3::new(50.0, 0.0, 0.0),
            rotation: DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2),
        };
        let lamp_there = lamp(&own, &frame).expect("a lamp");
        assert!((lamp_there.position - DVec3::new(58.0, 2.0, 0.0)).length() < 1e-9);
        let LampShape::Beam { direction, .. } = lamp_there.shape else {
            panic!("a beam")
        };
        assert!((direction - Vec3::X).length() < 1e-6);
        let dark = SceneLamp {
            colour: Vec3::ZERO,
            ..own
        };
        assert!(lamp(&dark, &frame).is_none());
    }
}

#[cfg(test)]
#[path = "trains_tests.rs"]
mod look_tests;
