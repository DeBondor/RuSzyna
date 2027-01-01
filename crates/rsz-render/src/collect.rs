// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/scenewalk.cpp in what it does, written anew
//! From the things of a frame to lists of what the card draws: what is seen, what casts shadows, with which transforms, in which order.

use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::{DMat4, DVec3, Mat4, Vec3};
use rustc_hash::FxHashMap;

use crate::avatar::{Avatar, skeleton};
use crate::batches::{BODY, Batch, Draw, Known, PERSON, Way, gather};
use crate::camera::{Camera, Frustum};
use crate::dust::rail_bits;
use crate::frame::{Instance, SubmodelState, Surrounding};
use crate::geometry::Place;
use crate::ids::MaterialId;
use crate::lights::{self, Darkness, GlowData, InCab, LampData};
use crate::material::Features;
use crate::mesh::{Part, PartSurface, scale_of};
use crate::patch::Patch;
use crate::picture::{OLDEST, Occluders};
use crate::rays::{Mirrored, Reach};
use crate::resources::{MaterialLook, Resources};
use crate::shadows::{Casts, ShadowMap};
use crate::tint::Tint;
use crate::trees::{TreePart, level_from_above, shade_at, thinned};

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
    /// To the clip space.
    pub clip: Mat4,
    pub frustum: Frustum,
    /// Distances for the levels of detail are multiplied by this.
    pub nearness: f32,
    /// How far a simplified level may lie from the full mesh, metres for each metre to it; 0 with the setting off.
    pub simplify_angle: f32,
    /// Things smaller than this share of their distance are left out.
    pub smallest: f32,
    pub darkness: Darkness,
    /// The cab the player sits in, for its light points.
    pub cab: Option<InCab>,
    pub lamp_distance: f32,
    /// At most 64.
    pub shadows: &'a [ShadowMap],
    /// What hides other things.
    pub occluders: &'a Occluders,
    /// Those of the settings: `NatureSettings`.
    pub tree_shadow_levels: bool,
    /// Materials with a higher rank cast no shadows of lamps and the sun.
    pub shadow_rank: i32,
    pub tree_level_fade: bool,
    /// What is mirrored by rays, if anything is.
    pub rays: Option<Reach>,
}

impl Eye<'_> {
    /// Whether something in a ball is in the view and not behind everything else.
    fn sees(&self, centre: Vec3, radius: f32) -> bool {
        self.sees_moving(centre, radius, 0.0)
    }

    /// The same for something which went so far since the depth was seen by which things are hidden: it may be behind its own picture of
    /// that time, but the ball with all of its way is not.
    fn sees_moving(&self, centre: Vec3, radius: f32, went: f32) -> bool {
        self.frustum.sees(centre, radius) && !self.occluders.hides(centre, radius + went)
    }
}

/// What the ball around a piece of the scenery says of all things in it, so that they needn't be asked one by one: for the view, and
/// by a bit for each map of the shadows.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Around {
    view: Reached,
    /// The maps the ball is at least partly in.
    touched: u64,
    /// The maps it is in as a whole.
    held: u64,
}

/// How much of a ball is in a volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reached {
    Nothing,
    Something,
    All,
}

impl Reached {
    fn of(volume: &Frustum, centre: Vec3, radius: f32) -> Self {
        if !volume.sees(centre, radius) {
            Self::Nothing
        } else if volume.holds(centre, radius) {
            Self::All
        } else {
            Self::Something
        }
    }
}

impl Default for Around {
    /// Nothing is known.
    fn default() -> Self {
        Self {
            view: Reached::Something,
            touched: !0,
            held: 0,
        }
    }
}

impl Around {
    /// `None`: nothing of it is anything to this frame.
    pub fn of(eye: &Eye<'_>, centre: Vec3, radius: f32) -> Option<Self> {
        let view = Reached::of(&eye.frustum, centre, radius);
        let mut around = Self {
            view,
            touched: 0,
            held: 0,
        };
        for (index, map) in eye.shadows.iter().enumerate().take(64) {
            if map.casts != Casts::Nothing {
                let reached = Reached::of(&map.volume, centre, radius);
                around.touched |= u64::from(reached != Reached::Nothing) << index;
                around.held |= u64::from(reached == Reached::All) << index;
            }
        }
        let wanted = view != Reached::Nothing
            || around.touched != 0
            || (centre.length() - radius).max(0.0) < eye.lamp_distance
            || eye.rays.is_some_and(|rays| rays.holds(centre, radius));
        #[cfg(test)]
        if section_tests::ASK_EACH.load(std::sync::atomic::Ordering::Relaxed) {
            return Some(Self::default());
        }
        wanted.then_some(around)
    }

    /// Whether the view may have something of a ball in it.
    fn is_seen(self, eye: &Eye<'_>, centre: Vec3, radius: f32) -> bool {
        self.view == Reached::All || self.view == Reached::Something && eye.frustum.sees(centre, radius)
    }

    /// The same for the map with this number.
    fn casts(self, index: usize, map: &ShadowMap, centre: Vec3, radius: f32) -> bool {
        self.touched >> index & 1 != 0 && (self.held >> index & 1 != 0 || map.volume.sees(centre, radius))
    }
}

/// How far a thing went in each of the last frames, the last one first.
type Went = [f32; OLDEST as usize];

/// The farthest any place of a thing went between two transforms, if none is farther than `reach` from its origin.
fn way_between(before: &DMat4, now: &DMat4, reach: f32) -> f32 {
    let turned = (0..3).map(|axis| (now.col(axis) - before.col(axis)).length_squared());
    let turned = turned.sum::<f64>().sqrt() as f32;
    (now.w_axis - before.w_axis).length() as f32 + turned * reach
}

/// Where something was in the last frame.
#[derive(Debug)]
struct Trace {
    transform: DMat4,
    pose: Option<Arc<[Mat4]>>,
    went: Went,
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

/// Wires are translucent too, but there are too many of them to be sorted with the other things. They come in between: after the things
/// farther away than each of these distances \[m\] follow the wires which are farther, and after the last of them all other wires. The
/// panes of the cab one sits in are nearer than that and come at the end.
///
/// `vs_wire` in `lines.wgsl` has the same numbers.
pub(crate) const WIRES_BETWEEN: [f32; 5] = [300.0, 120.0, 50.0, 15.0, 4.0];

/// Makes the lists of a frame. It keeps its memory from frame to frame.
#[derive(Debug, Default)]
pub(crate) struct Collector {
    /// Where things were in the last frame, and where they are in this one.
    traces: FxHashMap<u64, Trace>,
    steps: FxHashMap<u64, Steps>,
    next_traces: FxHashMap<u64, Trace>,
    next_steps: FxHashMap<u64, Steps>,
    pub records: Vec<Record>,
    /// Numbers of records in the order they are drawn in.
    pub order: Vec<u32>,
    pub bones: Vec<[f32; 4]>,
    pub opaque: Vec<Batch>,
    /// The same things for the early depth, if [`Collector::lays_depth`]: more of them go together.
    pub laid: Vec<Batch>,
    /// The depth of the opaque things is drawn before them.
    pub lays_depth: bool,
    /// Where water is among the translucent things.
    pub water: Option<Patch>,
    /// The translucent things, the farthest first.
    pub blended: Vec<Batch>,
    /// How many of these batches are farther away than each of [`WIRES_BETWEEN`].
    pub farther: [usize; WIRES_BETWEEN.len()],
    pub casters: Vec<Vec<Batch>>,
    /// What rays may meet ([`Eye::rays`]).
    pub mirrored: Vec<Mirrored>,
    pub lamps: Vec<LampData>,
    pub glows: Vec<GlowData>,
    pub counts: Counts,
    solid: Vec<Draw>,
    deep: Vec<Draw>,
    glass: Vec<(f32, Draw)>,
    casting: Vec<Vec<Draw>>,
    // for one thing at a time
    shown: Vec<bool>,
    /// Where the bones of its skeletons are, when they were asked for, with a ball around what follows them.
    bent: Vec<Option<(u32, Vec3, f32)>>,
    /// The bones of the thing which is looked at.
    turned_bones: crate::bending::TurnedBones,
    states: Vec<u32>,
    turned: Vec<(u32, Mat4)>,
    /// Indices of a person.
    body_indices: u32,
    /// The measures of the person made in code.
    simple: crate::avatar::Build,
}

/// A thing of the scenery or of the frame.
#[derive(Clone, Copy)]
struct Placed<'a> {
    instance: &'a Instance,
    /// To the surroundings of the camera.
    now: Mat4,
    /// It never moves.
    still: bool,
    /// It stays as it is: it belongs to what makes places dark and keeps the snow away, and to the shadows which are drawn once.
    lasts: bool,
    /// What is known of everything around it.
    around: Around,
    /// How far it went since the depth was seen by which things are hidden.
    went: f32,
    /// Where its model is on the card.
    place: Option<Place>,
    /// It is a part of a generated tree.
    tree: Option<TreePart>,
}

impl Collector {
    /// With people of so many indices.
    pub fn new(body_indices: u32) -> Self {
        Self {
            body_indices,
            ..Self::default()
        }
    }

    /// Begins a picture with `shadows` maps. `first`: the first one of a frame.
    pub fn begin(&mut self, shadows: usize, first: bool) {
        if first {
            std::mem::swap(&mut self.traces, &mut self.next_traces);
            std::mem::swap(&mut self.steps, &mut self.next_steps);
            self.next_traces.clear();
            self.next_steps.clear();
        }
        self.records.clear();
        self.order.clear();
        self.bones.clear();
        self.opaque.clear();
        self.laid.clear();
        self.blended.clear();
        self.lamps.clear();
        self.glows.clear();
        self.solid.clear();
        self.glass.clear();
        self.mirrored.clear();
        self.water = None;
        self.casters.iter_mut().for_each(Vec::clear);
        self.casters.resize_with(shadows, Vec::new);
        self.casting.iter_mut().for_each(Vec::clear);
        self.casting.resize_with(shadows, Vec::new);
        self.counts = Counts::default();
    }

    /// Forgets where things were.
    pub fn forget(&mut self) {
        self.next_traces.clear();
        self.next_steps.clear();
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
                    lasts: false,
                    around: Around::default(),
                    went: 0.0,
                    place: None,
                    tree: None,
                },
            );
        }
    }

    /// Adds a thing which never moves. `lasts`: nor will it change in any other way. `around`: what is known of its section.
    pub fn add_still(
        &mut self,
        eye: &Eye<'_>,
        resources: &mut Resources,
        instance: &Instance,
        lasts: bool,
        around: Around,
    ) {
        let now = eye.camera.relative(&instance.transform);
        self.place(
            eye,
            resources,
            Placed {
                instance,
                now,
                still: true,
                lasts,
                around,
                went: 0.0,
                place: None,
                tree: None,
            },
        );
    }

    fn place(&mut self, eye: &Eye<'_>, resources: &mut Resources, placed: Placed<'_>) {
        self.counts.looked_at += 1;
        self.turned_bones.clear();
        let Placed {
            instance,
            now,
            still,
            lasts,
            ..
        } = placed;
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
            self.turned_bones.take(&model.bending, &now, place);
            let matrices = self.turned_bones.all().iter().copied();
            let around = crate::bending::ball(matrices.chain([now]), model.centre, model.radius);
            (centre, radius) = around.unwrap_or((centre, radius));
        }
        if let Some(tree) = &slot.model.tree {
            // the wind takes a tree of any scale as far
            radius += tree.reach;
        }
        let distance = centre.length();
        if radius < eye.smallest * (distance - radius) {
            return;
        }
        let mut went = Went::default();
        if !still && let Some(trace) = self.trace(resources, instance) {
            let model = &slot.model;
            let reach = model.centre.length() + model.radius * margin;
            went[0] = way_between(&trace.transform, &instance.transform, reach);
            went[1..].copy_from_slice(&trace.went[..OLDEST as usize - 1]);
        }
        let placed = Placed {
            went: went.iter().take(eye.occluders.age()).sum(),
            place: slot.place(),
            ..placed
        };
        // bones take a thing out of the ball of its section
        let around = if instance.pose.is_some() {
            Around::default()
        } else {
            placed.around
        };
        let seen = around.is_seen(eye, centre, radius) && !eye.occluders.hides(centre, radius + placed.went);
        let mut casts = 0_u64;
        if instance.shadows {
            let inside = instance.place == Surrounding::Inside;
            for (index, map) in eye.shadows.iter().enumerate().take(64) {
                if !map.casts.take(lasts, inside) {
                    continue;
                }
                // what is about as small as a texel leaves no mark
                if radius > map.least && around.casts(index, map, centre, radius) {
                    casts |= 1 << index;
                }
            }
        }
        let mirrored = eye
            .rays
            .filter(|rays| rays.holds(centre, radius))
            .and_then(|rays| rays.level(instance, still, distance_squared));
        if mirrored.is_some() {
            casts |= Reach::BIT;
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
        let model = &resources.models[index].model;
        let allowed = (eye.simplify_angle > 0.0 && model.has_levels()).then(|| {
            let middle = now.transform_point3(model.centre).length();
            rsz_model::simplify::allowed_error(middle, model.radius, scale, eye.simplify_angle)
        });
        let parts = std::mem::take(&mut resources.models[index].model.parts);
        if resources.models[index].model.tree.is_some() {
            if placed.place.is_some() && (seen || casts != 0) {
                let level = (level, mirrored);
                self.tree(eye, resources, &placed, &last, &parts, level, seen, casts);
            }
        } else if placed.place.is_some() && (seen || casts != 0) {
            for (number, part) in parts.iter().enumerate() {
                let visible = self.shown.get(part.origin as usize).copied().unwrap_or(true);
                let within = |level: f32| level >= part.nearest && level < part.farthest;
                let (seen, casts) = match mirrored {
                    None if within(level) => (seen, casts),
                    None => continue,
                    // as what is mirrored it has a level of its own
                    Some(own) => {
                        let bit = if within(own) { Reach::BIT } else { 0 };
                        let others = if within(level) { casts & !Reach::BIT } else { 0 };
                        (seen && within(level), others | bit)
                    }
                };
                if !visible || !(seen || casts != 0) {
                    continue;
                }
                let number = allowed.map_or(number as u32, |allowed| {
                    let model = &resources.models[index].model;
                    model.level_number(parts.len(), number, allowed)
                });
                self.part(eye, resources, &placed, &last, part, number, seen, casts);
            }
        }
        resources.models[index].model.parts = parts;
        self.lights(eye, resources, &placed, level, distance);
        if !still {
            self.next_traces.insert(
                instance.id,
                Trace {
                    transform: instance.transform,
                    pose: instance.pose.clone(),
                    went,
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

    /// The parts of a generated tree. The picture, the shadows and the views from above each have a level of their own.
    #[allow(clippy::too_many_arguments, reason = "called in one place, as `part` is")]
    fn tree(
        &mut self,
        eye: &Eye<'_>,
        resources: &mut Resources,
        placed: &Placed<'_>,
        last: &Last,
        parts: &[Part],
        (level, mirrored): (f32, Option<f32>),
        seen: bool,
        casts: u64,
    ) {
        let model = placed.instance.model;
        let slot = &mut resources.models[model.index()];
        // taken out as the parts are
        let Some(tree) = slot.model.tree.take() else {
            return;
        };
        let first = resources.sways.first(model.0);
        let passing = (seen && eye.tree_level_fade)
            .then(|| tree.passing(level))
            .flatten();
        let by_sun = if eye.tree_shadow_levels {
            tree.shadow_level(level)
        } else {
            level
        };
        let (mut above, mut roofs) = (0_u64, 0_u64);
        for (index, map) in eye.shadows.iter().enumerate().take(64) {
            match map.casts {
                Casts::Above => above |= 1 << index,
                Casts::Roofs => roofs |= 1 << index,
                _ => {}
            }
        }
        let casts = casts & !(roofs | Reach::BIT);
        let from_above = level_from_above();
        let shade = shade_at(&placed.instance.transform);
        for (number, part) in parts.iter().enumerate() {
            if !self.shown.get(part.origin as usize).copied().unwrap_or(true) {
                continue;
            }
            let within = |level: f32| level >= part.nearest && level < part.farthest;
            let there = match passing {
                Some(passing) => thinned(part, level, passing),
                None => within(level).then_some(1.0),
            };
            let there = there.filter(|_| seen);
            let mut into = 0;
            if within(by_sun) {
                into |= casts & !above;
            }
            if mirrored.is_some_and(within) {
                into |= Reach::BIT;
            }
            if tree.shelters && within(from_above) {
                into |= casts & above;
            }
            let shaded = tree.shaded.get(number).copied().unwrap_or(false);
            let mut own = |there: f32, seen: bool, casts: u64| {
                let placed = Placed {
                    tree: Some(TreePart {
                        there,
                        shade: if shaded { shade } else { Vec3::ONE },
                        reach: tree.reach,
                        first,
                    }),
                    ..*placed
                };
                self.part(eye, resources, &placed, last, part, number as u32, seen, casts);
            };
            match there {
                // the shadow of a level which passes into another one is whole
                Some(there) if there < 1.0 => {
                    own(there, true, 0);
                    if into != 0 {
                        own(1.0, false, into);
                    }
                }
                Some(_) => own(1.0, true, into),
                None if into != 0 => own(1.0, false, into),
                None => {}
            }
        }
        resources.models[model.index()].model.tree = Some(tree);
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

    /// Where a thing was in the last frame.
    fn trace(&self, resources: &Resources, instance: &Instance) -> Option<&Trace> {
        self.traces
            .get(&instance.id)
            .filter(|trace| trace.frame + 1 == resources.frame())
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
        match self.trace(resources, placed.instance) {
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
        let radius = placed.tree.map_or(radius, |tree| radius + tree.reach);
        let seen = seen && eye.sees_moving(centre, radius, placed.went);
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
        let emission = state.and_then(|state| state.emission);
        // one without any light is a picture lit as all else
        let shines = screen.is_some() && emission.is_none_or(|emission| emission > 0.0);
        let material = match screen {
            Some(texture) => resources.screen_material(texture, (!shines).then_some(material)),
            None => resources.look_for(material, instance.variant.wrapping_add(part.variant)),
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
        let opaque = opaque || blended && look.cut_out && screen.is_none();
        if !opaque && !blended {
            return;
        }

        let slot = &resources.materials[material.index()];
        let desc = &slot.desc;
        let threshold = desc.self_illumination.unwrap_or(part.self_illumination);
        let own_light = if eye.darkness.luminance < threshold {
            part.light_level
        } else {
            0.0
        };
        let colour = match (state.and_then(|state| state.colour), slot.colour) {
            (Some(colour), _) => Tint::new(colour).with(None),
            (None, Some(colour)) => colour.with(Some(
                desc.diffuse
                    .unwrap_or_else(|| part.diffuse.authored.max_element()),
            )),
            (None, None) => part.diffuse.with(desc.diffuse),
        };
        let (colour, fade) = match placed.tree {
            // one which fades as a whole doesn't pass from level to level as well
            Some(tree) if instance.presence >= 1.0 => (colour * tree.shade, tree.there),
            Some(tree) => (colour * tree.shade, instance.presence.clamp(0.0, 1.0)),
            None => (colour, instance.presence.clamp(0.0, 1.0)),
        };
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
            // the shader has the number of a corner in its page
            let base = placed.place.map_or(0, |place| place.first_corner);
            let first = resources.weights.first(instance.model.0).unwrap_or(0);
            flags |= first.wrapping_sub(base) << 2;
        } else if let Some(tree) = placed.tree {
            let base = placed.place.map_or(0, |place| place.first_corner);
            flags |= tree.first.wrapping_sub(base) << 2;
        } else if look.moves {
            flags |= match instance.moment {
                Some(moment) => {
                    // 15 bits each, where the shader has those of the chance
                    let bits = |share: f32| (share.clamp(0.0, 0.999_99) * 32768.0) as u32;
                    bits(moment.phase) | bits(moment.clip) << 15
                }
                None => chance_of(&instance.transform),
            } << 2;
        }
        if shines {
            flags |= SCREEN;
        }
        let mut features = look.features;
        let dusts = Features::NORMAL | Features::GLOSS;
        if let Some(rail) = instance.rail
            && desc.effects.y >= 0.0
            && features.has(dusts)
            && flags >> 2 == 0
        {
            flags |= rail_bits(rail, eye.camera.position.y);
            features = features | Features::LINE_PART;
        }
        let emission = emission.unwrap_or(if shines { 1.0 } else { own_light });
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
        if casts & Reach::BIT != 0 && opaque && eye.rays.is_some_and(|rays| rays.holds(centre, radius)) {
            self.mirrored.push(Mirrored {
                id: instance.id,
                model,
                part: number,
                material,
                now: rows(if bones.is_some() { &placed.now } else { &now }),
                colour: colour.to_array(),
                glow: emission,
                bones: bones.map_or(0, |(first, _, _)| first),
                holes: look.holes,
            });
        }
        let page = placed.place.map_or(0, |place| place.page);
        let inside = instance.place == Surrounding::Inside;
        let known = Known::of(features, inside, shines, bones.is_some());
        self.list(
            eye,
            look,
            known,
            material,
            (model, page),
            number,
            record,
            (opaque, blended),
            (fade < 1.0, placed.tree.is_some()),
            seen,
            casts,
            (centre, radius),
        );
        if look.water && seen && blended {
            // what bends or is moved by textures may be anywhere in its ball
            let (to_clip, centre, half) = if bones.is_some() || look.moves {
                (eye.clip, centre, Vec3::splat(radius))
            } else {
                (eye.clip * now, part.centre, part.half)
            };
            if let Some(patch) = Patch::of_box(centre, half, &to_clip, eye.camera.near) {
                self.water = Some(self.water.map_or(patch, |water| water.with(patch)));
            }
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "the end of `part`, on its own for its length"
    )]
    fn list(
        &mut self,
        eye: &Eye<'_>,
        look: MaterialLook,
        known: Known,
        material: MaterialId,
        (model, page): (u32, u32),
        part: u32,
        record: u32,
        (opaque, blended): (bool, bool),
        (fading, on_tree): (bool, bool),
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
            let key = Draw::key(way, look.two_sided, material.0, model, part);
            self.solid.push(Draw::new(key, known, page, record));
        }
        if seen && blended {
            let key = Draw::key(Way::Blended, look.two_sided, material.0, model, part);
            self.glass
                .push((centre.length(), Draw::new(key, known, page, record)));
        }
        if !opaque {
            return;
        }
        let unshaded = look.shadow_rank > eye.shadow_rank;
        for (index, map) in eye.shadows.iter().enumerate().take(64) {
            if unshaded && map.casts.is_of_light() {
                continue;
            }
            if casts >> index & 1 != 0 && radius > map.least && map.volume.sees(centre, radius) {
                let draw = Draw::new(Draw::key(way, true, material.0, model, part), known, page, record);
                if let Some(list) = self.casting.get_mut(index) {
                    // the inside of a cab is drawn in its colours too
                    list.push(if map.casts == Casts::Inside {
                        draw.unknown()
                    } else if on_tree {
                        draw.deep_swaying()
                    } else {
                        draw.deep(true)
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
        let cab = eye.cab.filter(|_| placed.instance.place == Surrounding::Inside);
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
            let darkness = Darkness {
                cab: cab.filter(|cab| cab.holds(transform.w_axis.truncate())),
                ..eye.darkness
            };
            let (light, glows) = lights::of_model(lamp, &transform, level, emission, colour, darkness);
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

    /// Puts things alike together and the translucent ones in order.
    pub fn end(&mut self, resources: &Resources) {
        self.solid.sort_unstable_by_key(Draw::order);
        let body = self.body_indices;
        gather(
            self.solid.iter().copied(),
            &mut self.order,
            &mut self.opaque,
            resources,
            body,
        );
        if self.lays_depth {
            self.deep.clear();
            self.deep.extend(self.solid.iter().map(|draw| draw.deep(false)));
            self.deep.sort_unstable_by_key(Draw::order);
            gather(
                self.deep.iter().copied(),
                &mut self.order,
                &mut self.laid,
                resources,
                body,
            );
        }
        // the farthest first; of two in the same place the order must not change from frame to frame
        self.glass
            .sort_unstable_by(|(a, x), (b, y)| b.total_cmp(a).then(x.record.cmp(&y.record)));
        let mut rest = self.glass.as_slice();
        for (least, count) in WIRES_BETWEEN.iter().zip(&mut self.farther) {
            let (these, nearer) = rest.split_at(rest.partition_point(|(distance, _)| distance >= least));
            let these = these.iter().map(|(_, draw)| *draw);
            gather(these, &mut self.order, &mut self.blended, resources, body);
            (*count, rest) = (self.blended.len(), nearer);
        }
        let rest = rest.iter().map(|(_, draw)| *draw);
        gather(rest, &mut self.order, &mut self.blended, resources, body);
        for (draws, batches) in self.casting.iter_mut().zip(&mut self.casters) {
            draws.sort_unstable_by_key(Draw::order);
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

mod bodies;
#[cfg(test)]
mod section_tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use glam::{DMat4, DQuat, DVec3, Vec2};

    use crate::camera::Camera;
    use crate::common::*;
    use crate::frame::{Frame, Instance};
    use crate::settings::Settings;

    /// No section is believed, and each thing asked by itself. It is no harm to others who draw in the same time.
    pub(super) static ASK_EACH: AtomicBool = AtomicBool::new(false);

    #[test]
    fn what_a_section_says_of_its_things_changes_nothing_in_the_picture() {
        let settings = Settings {
            shadow_cascades: 3,
            shadow_distance: 120.0,
            ..plain_settings()
        };
        let Some(mut stage) = Stage::new((160, 120), settings) else {
            return;
        };
        let models: Vec<_> = (1..9_u8)
            .map(|number| {
                stage.plate(
                    Vec2::new(0.4 * f32::from(number), 0.9),
                    [number * 28, 90, 200 - number * 20, 255],
                )
            })
            .collect();
        // the same numbers each time, all over the place
        let mut state = 7_u64;
        let mut next = |from: f64, to: f64| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            from + (to - from) * (state >> 40) as f64 / f64::from(1 << 24)
        };
        for _ in 0..12 {
            let middle = DVec3::new(next(-150.0, 150.0), 0.0, next(-150.0, 150.0));
            let things = (0..60).map(|number| {
                let place = middle + DVec3::new(next(-40.0, 40.0), next(-4.0, 9.0), next(-40.0, 40.0));
                let turn = DQuat::from_euler(glam::EulerRot::YXZ, next(0.0, 6.0), next(-1.0, 1.0), 0.0);
                let size = DVec3::new(next(0.1, 2.0), next(0.1, 2.0), 1.0);
                Instance {
                    shadows: number % 5 != 0,
                    ..thing(
                        0,
                        models[number % 8],
                        DMat4::from_scale_rotation_translation(size, turn, place),
                    )
                }
            });
            let gpu = stage.renderer.gpu.clone();
            stage.renderer.scenery.add(&gpu, things.collect(), &[]);
        }
        let views = [
            DVec3::Z,
            DVec3::X,
            DVec3::new(-1.0, -0.2, -1.0),
            DVec3::new(0.2, 0.05, 1.0),
        ];
        let look = |stage: &mut Stage| {
            views.map(|to| {
                // the sky goes on with the time
                stage.time = 0.0;
                let frame = Frame {
                    camera: Camera::looking_at(DVec3::Y * 2.0, DVec3::Y * 2.0 + to),
                    sky: noon(),
                    cut: true,
                    ..Frame::default()
                };
                let counts = (0..10).map(|_| stage.draw(&frame).counts).last();
                (counts.unwrap_or_default(), stage.read())
            })
        };
        look(&mut stage);
        // the programs for single kinds of surfaces round otherwise than the one for all
        while stage.renderer.is_preparing() {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let short = look(&mut stage);
        ASK_EACH.store(true, Ordering::Relaxed);
        let long = look(&mut stage);
        ASK_EACH.store(false, Ordering::Relaxed);
        for ((counts, picture), (all, whole)) in short.iter().zip(&long) {
            assert_eq!(counts, all);
            // the noise against bands goes on from frame to frame
            assert!(picture.difference(whole) <= 1);
            assert!(
                counts.seen > 5 && counts.seen * 2 < counts.looked_at,
                "{counts:?}"
            );
        }
    }
}

#[cfg(test)]
mod tests;
