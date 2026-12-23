// SPDX-License-Identifier: MPL-2.0
//! The vehicles as they are drawn: their models with what moves, their lamps, and the forms people walk in.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::Instant;

use rsz_core::glam::{DVec3, Mat4, Vec3};
use rsz_core::{Frame, Pose, VehicleId};
use rsz_model::{Model, Motion, Submodel, SubmodelId};
use rsz_render::frame::{Instance, Lamp, LampShape, Shelter, SubmodelState, Surrounding};
use rsz_render::{MaterialId, ModelId, Renderer};
use rsz_vfs::UserDir;
use rsz_walk::VehicleWalk;

use crate::content::Content;
use crate::content::models::ModelInfo;
use crate::content::vehicle::VehicleKind;
use crate::stage::book::Book;
use crate::stage::objects::surroundings;
use crate::stage::{Source, cone, ids};
use crate::world::scene::{Below, PartState, Scene, SceneLamp, VehicleModel, VehicleScene};

/// Vehicles are drawn this near, metres.
const SEEN: f64 = 5000.0;
/// The detailed cabs are, metres from the middle of the vehicle.
const CABS: f64 = 30.0;
/// The boxes without rain are given for vehicles this near, metres.
const SHELTERS: f64 = 60.0;
/// The version of the kept forms: another one makes them anew.
const FORMS: u32 = 1;

struct Look {
    parts: Arc<[PartState]>,
    cabs: bool,
    pose: Option<Arc<[Mat4]>>,
    states: Arc<[SubmodelState]>,
    complete: bool,
}

type Skins = [Option<MaterialId>; 4];
/// A kind of vehicles with its models and its skin.
type Drawn = (Arc<VehicleKind>, Vec<(VehicleModel, ModelId)>, Skins);

/// What is kept of the vehicles from picture to picture.
#[derive(Default)]
pub struct Trains {
    /// The models and the skin of each kind, by its address, and the kind, which keeps the address its own.
    kinds: HashMap<usize, Drawn>,
    looks: HashMap<(VehicleId, VehicleModel), Look>,
}

/// What a round needs of the stage.
pub(super) struct View<'v> {
    pub content: &'v Content,
    pub infos: &'v HashMap<ModelId, Arc<ModelInfo>>,
    pub sources: &'v mut HashMap<ModelId, Source>,
    pub book: &'v mut Book,
    pub scene: &'v Scene,
    pub eye: DVec3,
}

impl Trains {
    fn models(
        &mut self,
        renderer: &mut Renderer,
        view: &mut View<'_>,
        kind: &Arc<VehicleKind>,
    ) -> (Vec<(VehicleModel, ModelId)>, Skins) {
        let address = Arc::as_ptr(kind) as usize;
        if let Some((_, models, skins)) = self.kinds.get(&address) {
            return (models.clone(), *skins);
        }
        let specs = kind
            .skin
            .as_deref()
            .map(|skin| view.content.materials.skins(&kind.folder, skin));
        let skins = specs.map_or([None; 4], |specs| {
            view.book.skins(&mut renderer.resources, &specs)
        });
        let models: Vec<_> = kind
            .models
            .iter()
            .map(|(which, path)| {
                let id = renderer.resources.model(path);
                view.sources
                    .entry(id)
                    .or_insert_with(|| Source::Vehicle(Arc::clone(kind), path.as_str().into()));
                (*which, id)
            })
            .collect();
        self.kinds
            .insert(address, (Arc::clone(kind), models.clone(), skins));
        (models, skins)
    }

    /// The models of the cabs of a vehicle, each with the pose and the states it was drawn with.
    pub(super) fn cabs<'t>(
        &'t self,
        vehicle: &'t VehicleScene,
    ) -> impl Iterator<Item = (ModelId, Option<&'t [Mat4]>, &'t [SubmodelState])> {
        let address = Arc::as_ptr(&vehicle.kind) as usize;
        let models = self.kinds.get(&address).map(|(_, models, _)| models.as_slice());
        let cabs = models.unwrap_or_default().iter();
        cabs.filter(|(which, _)| matches!(which, VehicleModel::Cab(_)))
            .filter_map(|(which, model)| {
                let look = self.looks.get(&(vehicle.id, *which))?;
                Some((*model, look.pose.as_deref(), &*look.states))
            })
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
        self.looks.retain(|(id, _), _| scene.vehicle(*id).is_some());
        let riding = scene.player.map(|player| player.frame);
        for vehicle in &scene.vehicles {
            let pose = vehicle.motion.pose;
            let away = pose.position.distance(view.eye);
            if away > SEEN || !pose.position.is_finite() {
                continue;
            }
            let (models, skins) = self.models(renderer, &mut view, &vehicle.kind);
            let near = away < CABS || riding == Some(Frame::Vehicle(vehicle.id));
            for (which, model) in &models {
                if matches!(which, VehicleModel::Cab(_)) && !near {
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
                let (pose_of_parts, states) = self.look(&view, vehicle, *which, *model, near, &models);
                instances.push(Instance {
                    pose: pose_of_parts,
                    states,
                    skins,
                    place: match which {
                        VehicleModel::Cab(_) | VehicleModel::Interior => Surrounding::Inside,
                        _ => Surrounding::Open,
                    },
                    ..Instance::new(id, *model, pose.matrix())
                });
            }
            lamps.extend(vehicle.lamps.iter().filter_map(|own| lamp(own, &pose)));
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
        models: &[(VehicleModel, ModelId)],
    ) -> (Option<Arc<[Mat4]>>, Arc<[SubmodelState]>) {
        let key = (vehicle.id, which);
        if let Some(known) = self.looks.get(&key)
            && known.complete
            && known.cabs == cabs
            && Arc::ptr_eq(&known.parts, &vehicle.parts)
        {
            return (known.pose.clone(), Arc::clone(&known.states));
        }
        let info = view.infos.get(&model);
        let (pose, states) = match info {
            Some(info) => look_of(info, which, &vehicle.parts, view.scene, cabs, models),
            None => (None, Vec::new()),
        };
        let look = Look {
            parts: Arc::clone(&vehicle.parts),
            cabs,
            pose,
            states: states.into(),
            complete: info.is_some(),
        };
        let both = (look.pose.clone(), Arc::clone(&look.states));
        self.looks.insert(key, look);
        both
    }
}

fn look_of(
    info: &ModelInfo,
    which: VehicleModel,
    parts: &[PartState],
    scene: &Scene,
    cabs: bool,
    models: &[(VehicleModel, ModelId)],
) -> (Option<Arc<[Mat4]>>, Vec<SubmodelState>) {
    let mut motions: HashMap<SubmodelId, Motion> = HashMap::new();
    let mut states: HashMap<u32, SubmodelState> = HashMap::new();
    for part in parts.iter().filter(|part| part.model == which) {
        for id in info.tree.find_all(&part.submodel) {
            if part.motion != Motion::None {
                motions.insert(id, part.motion);
            }
            move_below(&info.tree, id, &part.below, &mut motions);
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
        for (cab, _) in models {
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
    let pose = (!motions.is_empty()).then(|| {
        let pose = info.tree.pose(&surroundings(scene), |id| {
            motions.get(&id).copied().unwrap_or_default()
        });
        pose.into()
    });
    let mut states: Vec<_> = states.into_values().collect();
    states.sort_by_key(|state| state.submodel);
    (pose, states)
}

/// Turns the submodels below one which have no names to be called by.
fn move_below(tree: &Model, id: SubmodelId, below: &Below, motions: &mut HashMap<SubmodelId, Motion>) {
    let turn = |turns: f32| Motion::Rotate {
        axis: Vec3::Y,
        degrees: turns * 360.0,
    };
    let children = |id| tree.get(id).map(Submodel::children).unwrap_or_default();
    match below {
        Below::Nothing => {}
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

fn shelter(kind: &VehicleKind, pose: &Pose) -> Shelter {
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
