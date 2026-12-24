// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/scenewalk.cpp in what it does, written anew
//! From the things of a frame to lists of what the card draws: what is seen, what casts shadows, with which transforms, in which order.

use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::{DMat4, DVec3, Mat4, Vec3};

use crate::avatar::{Avatar, skeleton};
use crate::batches::{Batch, Draw, PERSON, Way, gather};
use crate::camera::{Camera, Frustum};
use crate::frame::{Instance, SubmodelState, Surrounding};
use crate::ids::MaterialId;
use crate::lights::{self, Darkness, GlowData, LampData};
use crate::material::Features;
use crate::mesh::{Part, PartSurface, scale_of};
use crate::picture::Occluders;
use crate::resources::{MaterialLook, Resources};
use crate::shadows::{Casts, ShadowMap};

/// What the vertex shader needs to know of a thing.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct Record {
    now: [[f32; 4]; 3],
    last: [[f32; 4]; 3],
    colour: [f32; 4],
    fade: f32,
    emission: f32,
    flags: u32,
    bones: u32,
}

const INSIDE: u32 = 1;
const SCREEN: u32 = 2;

/// The first three rows of a transform.
fn rows(transform: &Mat4) -> [[f32; 4]; 3] {
    let turned = transform.transpose();
    [
        turned.x_axis.to_array(),
        turned.y_axis.to_array(),
        turned.z_axis.to_array(),
    ]
}

/// What a frame is looked at with.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Eye<'a> {
    pub camera: Camera,
    /// Where the camera was in the last frame, if that has anything to do with this one.
    pub last: Option<DVec3>,
    pub view: Mat4,
    pub frustum: Frustum,
    /// Distances for the levels of detail are multiplied by this.
    pub nearness: f32,
    /// Things smaller than this share of their distance are left out.
    pub smallest: f32,
    pub darkness: Darkness,
    pub lamp_distance: f32,
    /// At most 64.
    pub shadows: &'a [ShadowMap],
    /// What hides other things.
    pub occluders: &'a Occluders,
}

impl Eye<'_> {
    /// Whether something in a ball is in the view and not behind everything else.
    fn sees(&self, centre: Vec3, radius: f32) -> bool {
        self.frustum.sees(centre, radius) && !self.occluders.hides(centre, radius)
    }
}

/// Where something was in the last frame.
#[derive(Debug)]
struct Trace {
    transform: DMat4,
    pose: Option<Arc<[Mat4]>>,
    frame: u64,
}

#[derive(Debug)]
struct Steps {
    transform: DMat4,
    skinning: [glam::Affine3A; skeleton::BONES],
    frame: u64,
}

/// How much of what there was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Things looked at one by one.
    pub looked_at: u32,
    /// Things of which something is seen.
    pub seen: u32,
    /// Triangles drawn into the picture.
    pub triangles: u64,
    /// Times the card was told to draw something, the shadows with it.
    pub draws: u32,
    /// Lamps lit.
    pub lamps: u32,
}

/// Makes the lists of a frame. It keeps its memory from frame to frame.
#[derive(Debug, Default)]
pub(crate) struct Collector {
    traces: HashMap<u64, Trace>,
    steps: HashMap<u64, Steps>,
    pub records: Vec<Record>,
    /// Numbers of records in the order they are drawn in.
    pub order: Vec<u32>,
    pub bones: Vec<[f32; 4]>,
    pub opaque: Vec<Batch>,
    pub blended: Vec<Batch>,
    pub casters: Vec<Vec<Batch>>,
    pub lamps: Vec<LampData>,
    pub glows: Vec<GlowData>,
    pub counts: Counts,
    solid: Vec<Draw>,
    glass: Vec<(f32, Draw)>,
    casting: Vec<Vec<Draw>>,
    // for one thing at a time
    shown: Vec<bool>,
    /// Where the bones of its skeletons are, when they were asked for, with a ball around what follows them.
    bent: Vec<Option<(u32, Vec3, f32)>>,
    states: Vec<u32>,
    turned: Vec<(u32, Mat4)>,
    /// Indices of a person.
    body_indices: u32,
}

/// A thing of the scenery or of the frame.
#[derive(Clone, Copy)]
struct Placed<'a> {
    instance: &'a Instance,
    /// To the surroundings of the camera.
    now: Mat4,
    /// It never moves.
    still: bool,
}

impl Collector {
    /// With people of so many indices.
    pub fn new(body_indices: u32) -> Self {
        Self {
            body_indices,
            ..Self::default()
        }
    }

    /// Begins a frame with `shadows` maps.
    pub fn begin(&mut self, shadows: usize) {
        self.records.clear();
        self.order.clear();
        self.bones.clear();
        self.opaque.clear();
        self.blended.clear();
        self.lamps.clear();
        self.glows.clear();
        self.solid.clear();
        self.glass.clear();
        self.casters.iter_mut().for_each(Vec::clear);
        self.casters.resize_with(shadows, Vec::new);
        self.casting.iter_mut().for_each(Vec::clear);
        self.casting.resize_with(shadows, Vec::new);
        self.counts = Counts::default();
    }

    /// Forgets where things were.
    pub fn forget(&mut self) {
        self.traces.clear();
        self.steps.clear();
    }

    /// Adds a thing of the frame.
    pub fn add(&mut self, eye: &Eye<'_>, resources: &mut Resources, instance: &Instance) {
        if instance.transform.is_finite() && instance.presence > 0.0 {
            let now = eye.camera.relative(&instance.transform);
            self.place(
                eye,
                resources,
                Placed {
                    instance,
                    now,
                    still: false,
                },
            );
        }
    }

    /// Adds a thing which never moves.
    pub fn add_still(&mut self, eye: &Eye<'_>, resources: &mut Resources, instance: &Instance) {
        let now = eye.camera.relative(&instance.transform);
        self.place(
            eye,
            resources,
            Placed {
                instance,
                now,
                still: true,
            },
        );
    }

    fn place(&mut self, eye: &Eye<'_>, resources: &mut Resources, placed: Placed<'_>) {
        self.counts.looked_at += 1;
        let Placed { instance, now, still } = placed;
        let origin = now.w_axis.truncate();
        let distance_squared = origin.length_squared();
        let Some(slot) = resources.models.get(instance.model.index()) else {
            return;
        };
        if !slot.known {
            if distance_squared.is_finite() {
                resources.see_model(instance.model, distance_squared.sqrt());
            }
            return;
        }
        let level = distance_squared * eye.nearness * eye.nearness;
        if level > slot.model.farthest {
            return;
        }
        let scale = scale_of(&now);
        // a posed model may reach out of the ball around it at rest: arms, doors, pantographs; so may one moved by textures
        let margin = if instance.pose.is_some() || slot.model.moves {
            1.3
        } else {
            1.0
        };
        let (mut centre, mut radius) = (
            now.transform_point3(slot.model.centre),
            slot.model.radius * scale * margin,
        );
        if instance.pose.is_some() && slot.model.bends() {
            // bones take a mesh farther than any margin
            let model = &slot.model;
            let place = |submodel: u32| {
                let rest = model
                    .joints
                    .get(submodel as usize)
                    .map_or(Mat4::IDENTITY, |joint| joint.rest);
                pose_of(instance, submodel, rest)
            };
            let matrices = model
                .bending
                .skeletons
                .iter()
                .flat_map(|bones| bones.matrices(&now, place));
            let around = crate::bending::ball(matrices.chain([now]), model.centre, model.radius);
            (centre, radius) = around.unwrap_or((centre, radius));
        }
        let distance = centre.length();
        if radius < eye.smallest * (distance - radius) {
            return;
        }
        let seen = eye.sees(centre, radius);
        let mut casts = 0_u64;
        if instance.shadows {
            let inside = instance.place == Surrounding::Inside;
            for (index, map) in eye.shadows.iter().enumerate().take(64) {
                if !map.casts.take(still, inside) {
                    continue;
                }
                // what is smaller than a texel leaves no mark
                if radius > map.texel * 0.7 && map.volume.sees(centre, radius) {
                    casts |= 1 << index;
                }
            }
        }
        let shines = !slot.model.lamps.is_empty() && distance < eye.lamp_distance;
        if !seen && casts == 0 && !shines {
            return;
        }
        resources.see_model(instance.model, (distance - radius).max(0.0));
        self.counts.seen += u32::from(seen);
        self.bent.clear();
        self.look_at_states(resources, instance);
        self.turn_billboards(eye, resources, &placed);
        let last = self.last_place(eye, resources, &placed);

        // the lists of the model are taken out while materials are looked at
        let index = instance.model.index();
        let whole = resources.models[index].buffers().is_some();
        let parts = std::mem::take(&mut resources.models[index].model.parts);
        if whole && (seen || casts != 0) {
            for (number, part) in parts.iter().enumerate() {
                let visible = self.shown.get(part.origin as usize).copied().unwrap_or(true);
                if !visible || level < part.nearest || level >= part.farthest {
                    continue;
                }
                self.part(eye, resources, &placed, &last, part, number as u32, seen, casts);
            }
        }
        resources.models[index].model.parts = parts;
        self.lights(eye, resources, &placed, level, distance);
        if !still {
            self.traces.insert(
                instance.id,
                Trace {
                    transform: instance.transform,
                    pose: instance.pose.clone(),
                    frame: resources.frame(),
                },
            );
        }
        // the lists are empty for things without states
        for state in instance.states.iter() {
            if let Some(place) = self.states.get_mut(state.submodel as usize) {
                *place = 0;
            }
        }
    }

    /// Which submodels are shown, and where the state of each is.
    fn look_at_states(&mut self, resources: &Resources, instance: &Instance) {
        self.shown.clear();
        let model = &resources.models[instance.model.index()].model;
        if self.states.len() < model.joints.len() {
            self.states.resize(model.joints.len(), 0);
        }
        let mut hides = model.any_hidden;
        for (number, state) in instance.states.iter().enumerate() {
            if let Some(place) = self.states.get_mut(state.submodel as usize) {
                *place = number as u32 + 1;
            }
            hides |= state.visible.is_some();
        }
        if !hides {
            return;
        }
        for (index, joint) in model.joints.iter().enumerate() {
            let above = joint
                .parent
                .is_none_or(|parent| self.shown.get(parent as usize).copied().unwrap_or(true));
            let own = self
                .state(instance, index as u32)
                .and_then(|state| state.visible)
                .unwrap_or(joint.visible);
            self.shown.push(above && own);
        }
    }

    fn state<'a>(&self, instance: &'a Instance, submodel: u32) -> Option<&'a SubmodelState> {
        let place = self.states.get(submodel as usize).copied().unwrap_or(0) as usize;
        instance.states.get(place.checked_sub(1)?)
    }

    /// The submodels which turn to the camera, with what their transforms are multiplied by.
    fn turn_billboards(&mut self, eye: &Eye<'_>, resources: &Resources, placed: &Placed<'_>) {
        self.turned.clear();
        let model = &resources.models[placed.instance.model.index()].model;
        if !model.any_billboard {
            return;
        }
        for (index, joint) in model.joints.iter().enumerate() {
            if joint.billboard == Some(index as u32) {
                let own = pose_of(placed.instance, index as u32, joint.rest);
                let place = eye.view * placed.now * own;
                let turned = eye.view.inverse() * rsz_model::billboard(&place);
                let correction = turned * (placed.now * own).inverse();
                if correction.is_finite() {
                    self.turned.push((index as u32, correction));
                }
            }
        }
    }

    /// Where the thing was in the last frame, seen from where the camera was then.
    fn last_place(&self, eye: &Eye<'_>, resources: &Resources, placed: &Placed<'_>) -> Last {
        let Some(camera) = eye.last else {
            return Last::Same(Vec3::ZERO);
        };
        let moved = (eye.camera.position - camera).as_vec3();
        if placed.still {
            return Last::Same(moved);
        }
        let trace = self
            .traces
            .get(&placed.instance.id)
            .filter(|trace| trace.frame + 1 == resources.frame());
        match trace {
            // what was not there didn't move
            None => Last::Same(moved),
            Some(trace) => {
                let same_pose = match (&trace.pose, &placed.instance.pose) {
                    (None, None) => true,
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                    _ => false,
                };
                if same_pose && trace.transform == placed.instance.transform {
                    return Last::Same(moved);
                }
                let last = Camera {
                    position: camera,
                    ..eye.camera
                }
                .relative(&trace.transform);
                Last::Moved(last, trace.pose.clone())
            }
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "called in one place, for each part of each thing"
    )]
    fn part(
        &mut self,
        eye: &Eye<'_>,
        resources: &mut Resources,
        placed: &Placed<'_>,
        last: &Last,
        part: &Part,
        number: u32,
        seen: bool,
        casts: u64,
    ) {
        let instance = placed.instance;
        let joint = part.submodel.and_then(|index| {
            resources.models[instance.model.index()]
                .model
                .joints
                .get(index as usize)
        });
        let rest = joint.map_or(Mat4::IDENTITY, |joint| joint.rest);
        let turned = joint.and_then(|joint| joint.billboard);
        let mut now = match part.submodel {
            Some(index) => placed.now * pose_of(instance, index, rest),
            None => placed.now,
        };
        if let Some(turned) = turned
            && let Some((_, correction)) = self.turned.iter().find(|(index, _)| *index == turned)
        {
            now = *correction * now;
        }
        let bones = part
            .skeleton
            .and_then(|skeleton| self.bend(resources, placed, last, skeleton, part));
        let (centre, radius) = match bones {
            Some((_, centre, radius)) => (centre, radius),
            None => (now.transform_point3(part.centre), part.radius * scale_of(&now)),
        };
        let seen = seen && eye.sees(centre, radius);
        if !seen && casts == 0 {
            return;
        }
        let state = self.state(instance, part.origin);
        let screen = state.and_then(|state| state.screen);
        let material = match part.surface {
            PartSurface::Colour => resources.plain,
            PartSurface::Material(material) => material,
            PartSurface::Skin(number) => {
                let skin = instance.skins.get(usize::from(number)).copied().flatten();
                skin.unwrap_or(resources.plain)
            }
        };
        let material = match screen {
            Some(texture) => resources.screen_material(texture),
            None => material,
        };
        let distance = centre.length();
        let look = resources.see_material(material, (distance - radius).max(0.0));
        if !look.ready {
            return;
        }
        let skins = |number: usize| {
            let skin = instance.skins.get(number).copied().flatten();
            skin.and_then(|skin| resources.materials.get(skin.index()))
                .is_some_and(|slot| slot.look.translucent)
        };
        let (opaque, blended) = part
            .passes
            .resolve([skins(0), skins(1), skins(2), skins(3)], look.translucent);
        let (opaque, blended) = if screen.is_some() {
            (true, false)
        } else {
            (opaque, blended)
        };
        if !opaque && !blended {
            return;
        }

        let desc = &resources.materials[material.index()].desc;
        let threshold = desc.self_illumination.unwrap_or(part.self_illumination);
        let own_light = if eye.darkness.luminance < threshold {
            part.light_level
        } else {
            0.0
        };
        let emission = state.and_then(|state| state.emission);
        let colour = match (state.and_then(|state| state.colour), desc.colour) {
            (Some(colour), _) => tint(colour, None),
            (None, Some(colour)) => tint(
                colour.truncate(),
                Some(desc.diffuse.unwrap_or_else(|| part.diffuse.max_element())),
            ),
            (None, None) => tint(part.diffuse, desc.diffuse),
        };
        let fade = instance.presence.clamp(0.0, 1.0);
        let opacity = state
            .and_then(|state| state.opacity)
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        let before = match last {
            _ if turned.is_some() => shifted(
                &now,
                eye.last
                    .map_or(Vec3::ZERO, |last| (eye.camera.position - last).as_vec3()),
            ),
            Last::Same(moved) => shifted(&now, *moved),
            Last::Moved(transform, pose) => match part.submodel {
                Some(index) => {
                    *transform
                        * pose
                            .as_ref()
                            .and_then(|pose| pose.get(index as usize))
                            .copied()
                            .unwrap_or(rest)
                }
                None => *transform,
            },
        };
        let mut flags = if instance.place == Surrounding::Inside {
            INSIDE
        } else {
            0
        };
        if let Some((_, _, _)) = bones {
            flags |= resources.weights.first(instance.model.0).unwrap_or(0) << 2;
        } else if look.moves {
            flags |= chance_of(&instance.transform) << 2;
        }
        if screen.is_some() {
            flags |= SCREEN;
        }
        let emission = emission.unwrap_or(if screen.is_some() { 1.0 } else { own_light });
        let record = self.records.len() as u32;
        // the bones take the corners to the surroundings of the camera, now and then
        let (now, before) = if bones.is_some() {
            (Mat4::IDENTITY, Mat4::IDENTITY)
        } else {
            (now, before)
        };
        let specular = if desc.features.has(Features::PBR) {
            1.0
        } else {
            part.specular
        };
        self.records.push(Record {
            now: rows(&now),
            last: rows(&before),
            colour: colour.extend(desc.specular.unwrap_or(specular)).to_array(),
            fade: if blended && !opaque { fade * opacity } else { fade },
            emission,
            flags,
            bones: bones.map_or(0, |(first, _, _)| first),
        });
        let model = instance.model.0;
        self.list(
            eye,
            look,
            material,
            model,
            number,
            record,
            (opaque, blended),
            fade < 1.0,
            seen,
            casts,
            (centre, radius),
        );
    }

    /// Puts the bones a part follows into the list, once for each skeleton of a thing. Gives where they are, and a ball around the part.
    fn bend(
        &mut self,
        resources: &Resources,
        placed: &Placed<'_>,
        last: &Last,
        skeleton: u32,
        part: &Part,
    ) -> Option<(u32, Vec3, f32)> {
        let model = &resources.models[placed.instance.model.index()].model;
        // without the weights of its corners it doesn't bend
        resources.weights.first(placed.instance.model.0)?;
        let number = skeleton as usize;
        let bones = model.bending.skeletons.get(number)?;
        if self.bent.len() <= number {
            self.bent.resize(number + 1, None);
        }
        let rest_of = |submodel: u32| {
            let joint = model.joints.get(submodel as usize);
            joint.map_or(Mat4::IDENTITY, |joint| joint.rest)
        };
        let place = |submodel: u32| pose_of(placed.instance, submodel, rest_of(submodel));
        if let Some((first, ..)) = self.bent[number] {
            let (centre, radius) =
                crate::bending::ball(bones.matrices(&placed.now, place), part.centre, part.radius)?;
            return Some((first, centre, radius));
        }
        let head = self.bones.len();
        self.bones.push([0.0; 4]);
        let first = self.bones.len() as u32;
        for matrix in bones.matrices(&placed.now, place) {
            self.bones.extend(rows(&matrix));
        }
        self.bones[head][0] = ((self.bones.len() - head - 1) / 3) as f32;
        match last {
            Last::Same(moved) => {
                for matrix in bones.matrices(&shifted(&placed.now, *moved), place) {
                    self.bones.extend(rows(&matrix));
                }
            }
            Last::Moved(transform, pose) => {
                let place = |submodel: u32| {
                    let posed = pose
                        .as_ref()
                        .and_then(|pose| pose.get(submodel as usize))
                        .copied();
                    posed.filter(Mat4::is_finite).unwrap_or_else(|| rest_of(submodel))
                };
                for matrix in bones.matrices(transform, place) {
                    self.bones.extend(rows(&matrix));
                }
            }
        }
        let (centre, radius) =
            crate::bending::ball(bones.matrices(&placed.now, place), part.centre, part.radius)?;
        self.bent[number] = Some((first, centre, radius));
        self.bent[number]
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "the end of `part`, on its own for its length"
    )]
    fn list(
        &mut self,
        eye: &Eye<'_>,
        look: MaterialLook,
        material: MaterialId,
        model: u32,
        part: u32,
        record: u32,
        (opaque, blended): (bool, bool),
        fading: bool,
        seen: bool,
        casts: u64,
        (centre, radius): (Vec3, f32),
    ) {
        let way = if look.holes || fading {
            Way::Holes
        } else {
            Way::Solid
        };
        if seen && opaque {
            self.solid.push(Draw {
                key: Draw::key(way, look.two_sided, material.0, model, part),
                record,
            });
        }
        if seen && blended {
            let key = Draw::key(Way::Blended, look.two_sided, material.0, model, part);
            self.glass.push((centre.length(), Draw { key, record }));
        }
        if !opaque {
            return;
        }
        for (index, map) in eye.shadows.iter().enumerate().take(64) {
            if casts >> index & 1 != 0 && radius > map.texel * 0.7 && map.volume.sees(centre, radius) {
                // without holes the material doesn't matter unless it moves the corners, so more things go together. The inside of a cab is
                // drawn in its colours too
                let material = if way == Way::Holes || look.moves || map.casts == Casts::Inside {
                    material.0
                } else {
                    0
                };
                if let Some(list) = self.casting.get_mut(index) {
                    list.push(Draw {
                        key: Draw::key(way, true, material, model, part),
                        record,
                    });
                }
            }
        }
    }

    fn lights(
        &mut self,
        eye: &Eye<'_>,
        resources: &Resources,
        placed: &Placed<'_>,
        level: f32,
        distance: f32,
    ) {
        let model = &resources.models[placed.instance.model.index()].model;
        let place_of = |submodel: u32| {
            let rest = model
                .joints
                .get(submodel as usize)
                .map_or(Mat4::IDENTITY, |joint| joint.rest);
            placed.now * pose_of(placed.instance, submodel, rest)
        };
        for lamp in &model.lamps {
            if !self.shown.get(lamp.submodel as usize).copied().unwrap_or(true) {
                continue;
            }
            let state = self.state(placed.instance, lamp.submodel);
            let (emission, colour) = (
                state.and_then(|state| state.emission),
                state.and_then(|state| state.colour),
            );
            let transform = place_of(lamp.submodel);
            let (light, glows) = lights::of_model(lamp, &transform, level, emission, colour, eye.darkness);
            self.lamps.extend(light.filter(|_| distance < eye.lamp_distance));
            self.glows.extend(glows.into_iter().flatten());
        }
        for group in &model.stars {
            let shown = self.shown.get(group.submodel as usize).copied().unwrap_or(true);
            let state = self.state(placed.instance, group.submodel);
            let emission = state.and_then(|state| state.emission);
            let lit = emission.map_or(eye.darkness.luminance < group.self_illumination, |emission| {
                emission > 0.0
            });
            if !shown || !lit || level < group.nearest || level >= group.farthest {
                continue;
            }
            let transform = place_of(group.submodel);
            let strength = emission.unwrap_or(1.0) * 2.0;
            self.glows
                .extend(group.stars.iter().map(|&(place, colour)| GlowData {
                    place_size: transform.transform_point3(place).extend(3.0).to_array(),
                    colour: (colour * strength).extend(0.6).to_array(),
                }));
        }
    }

    /// Adds a person.
    pub fn person(&mut self, eye: &Eye<'_>, frame: u64, plain: MaterialId, avatar: &Avatar) {
        if !avatar.transform.is_finite() {
            return;
        }
        self.counts.looked_at += 1;
        let now = eye.camera.relative(&avatar.transform);
        let (centre, radius) = (
            now.transform_point3(Vec3::new(0.0, 0.95, 0.0)),
            1.4 * scale_of(&now),
        );
        if radius < eye.smallest * (centre.length() - radius) {
            return;
        }
        let seen = eye.sees(centre, radius);
        let casts = |map: &ShadowMap| {
            map.casts.take(false, avatar.inside)
                && radius > map.texel * 0.7
                && map.volume.sees(centre, radius)
        };
        if !seen && !eye.shadows.iter().any(casts) {
            return;
        }
        self.counts.seen += u32::from(seen);
        let skinning = avatar.motion.pose(avatar.time).skinning();
        let trace = self
            .steps
            .get(&avatar.id)
            .filter(|steps| steps.frame + 1 == frame);
        let (last_skinning, last) = match (trace, eye.last) {
            (Some(steps), Some(camera)) => (
                steps.skinning,
                Camera {
                    position: camera,
                    ..eye.camera
                }
                .relative(&steps.transform),
            ),
            (_, camera) => (
                skinning,
                shifted(
                    &now,
                    camera.map_or(Vec3::ZERO, |last| (eye.camera.position - last).as_vec3()),
                ),
            ),
        };
        let bones = self.bones.len() as u32;
        self.bones.extend(avatar.outfit.palette(avatar.headless));
        for set in [&skinning, &last_skinning] {
            self.bones
                .extend(set.iter().flat_map(|bone| rows(&Mat4::from(*bone))));
        }
        let record = self.records.len() as u32;
        self.records.push(Record {
            now: rows(&now),
            last: rows(&last),
            colour: [1.0; 4],
            fade: 1.0,
            emission: 0.0,
            flags: if avatar.inside { INSIDE } else { 0 },
            bones,
        });
        let draw = Draw {
            key: Draw::key(Way::Person, false, plain.0, PERSON, 0),
            record,
        };
        if seen {
            self.solid.push(draw);
        }
        for (list, map) in self.casting.iter_mut().zip(eye.shadows) {
            if casts(map) {
                list.push(draw);
            }
        }
        self.steps.insert(
            avatar.id,
            Steps {
                transform: avatar.transform,
                skinning,
                frame,
            },
        );
    }

    /// Puts things alike together and the translucent ones in order.
    pub fn end(&mut self, resources: &Resources) {
        let frame = resources.frame();
        self.traces.retain(|_, trace| trace.frame == frame);
        self.steps.retain(|_, steps| steps.frame == frame);

        self.solid.sort_unstable_by_key(|draw| (draw.key, draw.record));
        let body = self.body_indices;
        gather(
            self.solid.iter().copied(),
            &mut self.order,
            &mut self.opaque,
            resources,
            body,
        );
        // the farthest first; of two in the same place the order must not change from frame to frame
        self.glass
            .sort_unstable_by(|(a, x), (b, y)| b.total_cmp(a).then(x.record.cmp(&y.record)));
        gather(
            self.glass.iter().map(|(_, draw)| *draw),
            &mut self.order,
            &mut self.blended,
            resources,
            body,
        );
        for (draws, batches) in self.casting.iter_mut().zip(&mut self.casters) {
            draws.sort_unstable_by_key(|draw| (draw.key, draw.record));
            gather(draws.iter().copied(), &mut self.order, batches, resources, body);
        }
        let drawn = self.opaque.iter().chain(&self.blended);
        self.counts.triangles = drawn
            .map(|batch| u64::from(batch.index_count / 3) * u64::from(batch.count))
            .sum();
        self.counts.draws = (self.opaque.len()
            + self.blended.len()
            + self.casters.iter().map(Vec::len).sum::<usize>()) as u32;
    }
}

/// Where a thing was.
enum Last {
    /// Where it is, seen from a camera which has moved so far since.
    Same(Vec3),
    /// There, posed like this.
    Moved(Mat4, Option<Arc<[Mat4]>>),
}

fn shifted(transform: &Mat4, by: Vec3) -> Mat4 {
    let mut moved = *transform;
    moved.w_axis += by.extend(0.0);
    moved
}

fn pose_of(instance: &Instance, submodel: u32, rest: Mat4) -> Mat4 {
    let posed = instance
        .pose
        .as_ref()
        .and_then(|pose| pose.get(submodel as usize))
        .copied();
    posed.filter(|posed| posed.is_finite()).unwrap_or(rest)
}

/// 30 bits by the place of a thing, in whole metres, and its turn about the vertical, in steps of 2 degrees: the moment and the clip
/// of its movement. The edges of the steps are away from the round values things are placed at.
fn chance_of(transform: &DMat4) -> u32 {
    let cell = (transform.w_axis.truncate() + 0.37).floor().as_i64vec3();
    let turn = transform.x_axis.z.atan2(transform.x_axis.x).to_degrees();
    let step = (turn * 0.5 + 0.315).floor().rem_euclid(180.0) as u32;
    let mut seed = (cell.x as u32).wrapping_mul(73_856_093)
        ^ (cell.y as u32).wrapping_mul(19_349_663)
        ^ (cell.z as u32).wrapping_mul(83_492_791)
        ^ step.wrapping_mul(2_654_435_761);
    seed ^= seed >> 16;
    seed = seed.wrapping_mul(0x7feb_352d);
    seed ^= seed >> 15;
    seed = seed.wrapping_mul(0x846c_a68b);
    seed ^= seed >> 16;
    seed >> 2
}

/// The linear colour a texture is multiplied by, for a colour as authored and its brightness.
fn tint(colour: Vec3, brightness: Option<f32>) -> Vec3 {
    let colour = colour.max(Vec3::ZERO);
    let brightest = colour.max_element().max(1e-4);
    colour.powf(2.2) * (brightness.unwrap_or(brightest) / brightest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_linear_with_the_brightness_of_the_material() {
        assert!((tint(Vec3::ONE, None) - Vec3::ONE).length() < 1e-6);
        assert!((tint(Vec3::splat(0.5), Some(0.5)) - Vec3::splat(0.5_f32.powf(2.2))).length() < 1e-6);
        assert!((tint(Vec3::splat(0.5), Some(1.0)) - Vec3::splat(2.0 * 0.5_f32.powf(2.2))).length() < 1e-6);
        assert!(tint(Vec3::ZERO, None).is_finite());
    }

    #[test]
    fn chance_goes_by_the_place_and_the_turn() {
        let at = |x: f64, turn: f64| {
            let place = DMat4::from_translation(DVec3::new(x, 0.0, 50_000.0));
            chance_of(&(place * DMat4::from_rotation_y(turn)))
        };
        assert_eq!(at(10.0, 0.0), at(10.2, 0.001), "it does not change with a little");
        assert_ne!(at(10.0, 0.0), at(11.0, 0.0));
        assert_ne!(at(10.0, 0.0), at(10.0, 0.5));
        // both halves are spread evenly: moments in the lower 15 bits, clips in the upper ones
        for shift in [0, 15] {
            let upper = (0..1000)
                .filter(|&x| at(f64::from(x), 0.0) >> shift & 0x4000 != 0)
                .count();
            assert!((400..600).contains(&upper), "{upper}");
        }
        assert!(chance_of(&DMat4::from_translation(DVec3::NAN)) < 1 << 30);
    }

    #[test]
    fn a_record_has_the_layout_of_the_shader() {
        assert_eq!(size_of::<Record>(), 128);
        let transform = Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(rows(&transform)[1], [0.0, 1.0, 0.0, 2.0]);
    }
}
