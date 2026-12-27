// SPDX-License-Identifier: MPL-2.0
//! Everything of a vehicle the scene moves, hides or lights has to be seen to do so: each part is bent by hand, and the picture has to change.
//! A part which was melted into the walls when its model was made ready stands still here.

use std::collections::BTreeMap;
use std::sync::Arc;

use rsz_app::content::knob;
use rsz_app::content::models::{LoadedModel, Purpose, load};
use rsz_app::world::scene::{Below, PartState, Scene, VehicleModel, VehicleScene};
use rsz_core::VehicleId;
use rsz_core::glam::{DVec3, Mat4, Vec3};
use rsz_model::{Model, Motion, SubmodelId};
use rsz_scenery::Name;
use rsz_text::Diagnostics;

use crate::eye::{Eye, Opening, changed, turn};

/// Fewer changed pixels than this may be anything.
const LEAST: usize = 12;
/// Parts smaller than this can hardly be seen, metres.
const SMALLEST: f64 = 0.002;

/// What became of the parts of a vehicle.
#[derive(Default)]
pub struct Found {
    /// These were seen to change.
    pub seen: Vec<String>,
    /// These weren't, from any side.
    pub unseen: Vec<String>,
    /// The scene names them, and the model doesn't have them or has nothing to draw there.
    pub absent: usize,
}

/// Something else than what a part does now: turned, pushed, hidden or lit.
fn bend(part: &mut PartState) {
    let turned = Motion::Rotate {
        axis: Vec3::Y,
        degrees: 40.0,
    };
    match (&mut part.motion, &mut part.below) {
        // it turns itself, and the arm and the blade below it, where there are some
        (motion, Below::Wiper(turns)) => {
            *turns += 0.1;
            if let Motion::Rotate { degrees, .. } = motion {
                *degrees += 36.0;
            }
        }
        (_, Below::Knob(turns)) => *turns -= 0.125,
        (_, Below::Drums(turns)) => turns.iter_mut().for_each(|turns| *turns += 0.35),
        (Motion::Rotate { degrees, .. }, _) => *degrees += 40.0,
        (Motion::Translate(way), _) => *way += Vec3::new(0.0, 0.01, 0.04),
        (Motion::RotateXyz { offset, .. }, _) => offset.y += 0.15,
        (Motion::Transform(place) | Motion::Replace(place), _) => {
            *place = Mat4::from_translation(Vec3::new(0.0, 0.15, 0.05)) * *place;
        }
        (motion @ Motion::None, _) if part.visible.is_none() && part.emission.is_none() => *motion = turned,
        _ => {}
    }
    if part.motion == Motion::None && part.below == Below::Nothing {
        part.visible = part.visible.map(|visible| !visible);
        part.emission = part.emission.map(|level| if level > 0.5 { 0.0 } else { 1.0 });
    }
}

/// Of a part only what lies within this distance of the point the nearest to the eyes is looked at, metres. Many cabs have two desks, and one
/// lever for both.
const TOGETHER: f32 = 0.45;

/// The box around the submodel of a name with all below it, in the frame of the vehicle, as far as it is near the place the nearest to `eyes`.
/// With `drums` only that around the digits below it: a counter is small, and what it hangs on may be large.
fn around(tree: &Model, name: &str, drums: bool, eyes: Vec3) -> Option<[Vec3; 2]> {
    let rest = tree.rest_transforms();
    // of several of one name the original moves the first
    let top = tree.find(name)?;
    let is_digit = |id: &SubmodelId| tree[*id].name.starts_with(|first: char| first.is_ascii_digit());
    let digits = tree[top].children().iter().copied().filter(is_digit);
    let tops: Vec<SubmodelId> = if drums { digits.collect() } else { vec![top] };
    let mut points = Vec::new();
    for id in tops.into_iter().flat_map(|top| tree.branch(top)) {
        let vertices = tree[id].geometry().into_iter().flat_map(|own| own.vertices());
        points.extend(vertices.map(|vertex| rest[id.index()].transform_point3(vertex.position)));
    }
    let away = |point: &&Vec3| point.distance_squared(eyes);
    let nearest = *points.iter().min_by(|a, b| away(a).total_cmp(&away(b)))?;
    let near = points.iter().filter(|point| point.distance(nearest) < TOGETHER);
    near.fold(None, |around: Option<[Vec3; 2]>, point| {
        let [low, high] = around.unwrap_or([*point; 2]);
        Some([low.min(*point), high.max(*point)])
    })
}

/// Bends every part of a vehicle for which `wanted` holds, one after the other, and looks from several sides whether that is seen. The time stands still.
pub fn follow(eye: &mut Eye, id: VehicleId, wanted: &dyn Fn(&PartState) -> bool) -> Found {
    let vehicle = eye.scene().vehicle(id).expect("the vehicle").clone();
    let mut parts: BTreeMap<(VehicleModel, String), PartState> = BTreeMap::new();
    for part in vehicle.parts.iter().filter(|part| wanted(part)) {
        parts.insert((part.model, part.submodel.to_lowercase()), part.clone());
    }
    let shapes = Shapes::of(eye, &vehicle);
    let mut found = Found::default();
    let eyes = eye.eyes();
    eye.hold(true);
    for ((model, name), part) in &parts {
        let drums = matches!(part.below, Below::Drums(_));
        let seat = vehicle.motion.pose.to_local(eyes).as_vec3();
        let Some([low, high]) = shapes.corners(*model, name, drums, seat) else {
            found.absent += 1;
            continue;
        };
        let pose = vehicle.motion.pose;
        let middle = pose.to_parent(((low + high) * 0.5).as_dvec3());
        let size = f64::from(low.distance(high));
        let label = format!("{model:?} {name}");
        // needles which are only there while the light is on, lamps which hang on a switch
        let groups = shapes.hidden_above(*model, name);
        let mut ways: Vec<DVec3> = [
            (1.0, 0.6, -0.4),
            (-1.0, 0.6, -0.4),
            (1.0, 0.3, 0.5),
            (-1.0, 0.3, 0.5),
            (0.1, 1.0, 0.1),
            (0.1, -1.0, 0.1),
            (0.0, 0.2, 1.0),
            (0.0, 0.2, -1.0),
        ]
        .map(|(x, y, z)| pose.rotation * DVec3::new(x, y, z).normalize())
        .into();
        if matches!(model, VehicleModel::Cab(_) | VehicleModel::Interior) {
            ways.insert(0, (eyes - middle).normalize_or(DVec3::Y));
        }
        let mut best = 0;
        for way in ways {
            eye.look(middle + way * (0.14 + size * 1.2), middle);
            let area = eye.whole();
            let change = |bends| staged(id, *model, part.submodel.clone(), groups.clone(), bends);
            eye.change(Some(change(false)));
            eye.frames(2);
            let still = eye.picture("still");
            eye.change(Some(change(true)));
            eye.frames(2);
            let bent = eye.picture(&label.replace([' ', '(', ')'], "_"));
            eye.change(Some(change(false)));
            eye.frames(2);
            let back = eye.picture("back");
            let noise = changed(&still, &back, area);
            best = best.max(changed(&still, &bent, area).saturating_sub(noise * 3));
            if best >= LEAST {
                break;
            }
        }
        if best >= LEAST {
            found.seen.push(label);
        } else {
            found.unseen.push(label);
        }
    }
    eye.change(None);
    eye.hold(false);
    found
}

/// The name of a part without its state. The dark lamp lies under the lit one, so only both together are seen to change.
fn lamp_of(name: &str) -> &str {
    let states = ["_on", "_off"].into_iter();
    states
        .filter_map(|state| name.strip_suffix(state))
        .next()
        .unwrap_or(name)
}

/// Shows the groups a part hangs in, and with `bends` bends the part as well.
fn staged(
    id: VehicleId,
    model: VehicleModel,
    name: Name,
    groups: Vec<Name>,
    bends: bool,
) -> Box<dyn FnMut(&mut Scene) + Send> {
    Box::new(move |scene| {
        let Some(vehicle) = scene.vehicles.iter_mut().find(|vehicle| vehicle.id == id) else {
            return;
        };
        let mut parts = vehicle.parts.to_vec();
        for part in parts.iter_mut().filter(|part| part.model == model) {
            if bends && lamp_of(&part.submodel).eq_ignore_ascii_case(lamp_of(&name)) {
                bend(part);
            }
        }
        for group in &groups {
            let is_it = |part: &PartState| part.model == model && part.submodel.eq_ignore_ascii_case(group);
            parts.retain(|part| !is_it(part));
            parts.push(PartState {
                model,
                submodel: group.clone(),
                visible: Some(true),
                ..PartState::default()
            });
        }
        vehicle.parts = parts.into();
    })
}

/// The models of a vehicle as their files have them.
pub struct Shapes(BTreeMap<VehicleModel, LoadedModel>);

impl Shapes {
    pub fn of(eye: &mut Eye, vehicle: &VehicleScene) -> Self {
        let content = Arc::clone(eye.play().stage.content());
        let kind = &vehicle.kind;
        let diagnostics = Diagnostics::default();
        let mut shapes = BTreeMap::new();
        for (which, path) in &kind.models {
            let moves = |name: &str| kind.moves(name);
            let purpose = Purpose::Vehicle(&moves);
            let read = load(
                &content.files,
                &content.materials,
                path,
                &kind.folder,
                purpose,
                &diagnostics,
            );
            shapes.extend(read.ok().map(|read| (*which, read)));
        }
        Self(shapes)
    }

    /// The least and the greatest corner of a part at rest, in the frame of the vehicle. Nothing when it has nothing to draw.
    fn corners(&self, model: VehicleModel, name: &str, drums: bool, eyes: Vec3) -> Option<[Vec3; 2]> {
        let ends = around(&self.0.get(&model)?.model, name, drums, eyes)?;
        (f64::from(ends[0].distance(ends[1])) > SMALLEST).then_some(ends)
    }

    /// The groups above a part which are hidden until something is switched on.
    fn hidden_above(&self, model: VehicleModel, name: &str) -> Vec<Name> {
        let Some(tree) = self.0.get(&model).map(|read| &read.model) else {
            return Vec::new();
        };
        let mut above = tree.find(name).and_then(|id| tree[id].parent());
        let mut groups = Vec::new();
        while let Some(id) = above {
            if !tree[id].visible {
                groups.push(tree[id].name.as_str().into());
            }
            above = tree[id].parent();
        }
        groups
    }

    /// The middle of a knob of a cab, of the first one of several, and the way it looks from its panel, in the world.
    pub fn seat_in_world(
        &self,
        vehicle: &VehicleScene,
        model: VehicleModel,
        name: &str,
    ) -> Option<[DVec3; 2]> {
        let mut read = self.0.get(&model)?.clone();
        let id = read.model.find(name)?;
        let (_, seat) = knob::free(&mut read, id).into_iter().next()?;
        let model = &read.model;
        let place = model.rest_transforms()[id.index()];
        let axis = place.transform_vector3(seat.axis).normalize().as_dvec3();
        let pose = &vehicle.motion.pose;
        let middle = place.transform_point3(seat.middle).as_dvec3();
        Some([pose.to_parent(middle), pose.rotation * axis])
    }

    /// All corners of the box around a part, in the world: of the one the nearest to `eyes`.
    pub fn corners_in_world(
        &self,
        vehicle: &VehicleScene,
        model: VehicleModel,
        name: &str,
        eyes: DVec3,
    ) -> Option<[DVec3; 8]> {
        let eyes = vehicle.motion.pose.to_local(eyes).as_vec3();
        let ends = self.corners(model, name, false, eyes)?;
        Some(std::array::from_fn(|corner| {
            let end = |axis: usize| f64::from(ends[corner >> axis & 1][axis]);
            vehicle.motion.pose.to_parent(DVec3::new(end(0), end(1), end(2)))
        }))
    }
}

#[test]
fn everything_of_our_locomotive_which_moves_is_seen_to_move() {
    let _turn = turn();
    let Some(mut eye) = Eye::open(Opening::default()) else {
        return;
    };
    let id = eye.vehicle("TEK4-007").id;
    let found = follow(&mut eye, id, &|part| part.model != VehicleModel::Interior);
    println!("{} seen, {} not in the models", found.seen.len(), found.absent);
    assert!(found.unseen.is_empty(), "{:#?}", found.unseen);
    assert!(found.seen.len() > 60, "{:#?}", found.seen);
}
