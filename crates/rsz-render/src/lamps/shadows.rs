// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/localshadows.cpp, rendering/vulkan14/vulkan14lamps.cpp,
// shaders/vk14/shadowcube.vert
//! Shadows of lamps of all kinds, but for the headlights the renderer has maps of its own for.
//!
//! Each of the most important lamps near the camera has a place: six maps, one for each side of a cube around it, or a single one
//! when its cone is narrow. What stands still is drawn into them once and kept; what moves is drawn over a copy of that, every few frames. The
//! maps of the lamps of a cab lie in the frame of the cab, so they stay right however the train goes, and only the cab casts
//! shadows into them. A frame draws no more maps than its budget has; a lamp whose maps are not there yet shines without shadows, and
//! they come softly.

use glam::{DMat3, DVec3, Mat3, Mat4, Vec3, Vec4};

use crate::camera::Frustum;
use crate::effects::{Look, Work};
use crate::gpu::Gpu;
use crate::lights::{LampData, UNSHADED};
use crate::shadows::{Casts, ShadowMap};
use crate::targets::{DEPTH, TEXTURE, depth_attachment, kept_depth};

use super::{CabSpace, LampEffectSettings};

/// The most places. The shader has the same number.
pub(super) const PLACES: usize = 16;
const FACES: usize = 6;
/// A cone of at most this half angle is looked into with a single map.
const NARROW: f32 = 0.72;
/// The least distance of a thing from the middle of a lamp from which it casts shadows, metres: closer there is the lamp itself. A light of a cab
/// often lies right by what holds it back; that of a model is in the head of the lamp, which would hide all of it.
const NEAR: f32 = 0.15;
const NEAR_IN_CAB: f32 = 0.03;
const NEAR_IN_MODEL: f32 = 0.6;
/// Lamps with a shorter reach are not worth a map, metres.
const LEAST_RANGE: f32 = 1.0;
const LEAST_RANGE_IN_CAB: f32 = 0.25;
/// Shadows end this far from a lamp, metres.
const MOST_RANGE: f32 = 150.0;
/// A light of a cab without maps of its own takes those of the closest one within this distance, metres.
const SHARED: f32 = 1.0;
/// A lamp within this distance of where it was has not moved, metres.
const SAME: f64 = 0.01;
/// Seconds in which the shadows of a lamp come.
const COMING: f32 = 0.35;
/// What stands still is drawn anew once in a while, since things arrive from the disk one after another: seconds.
const REFRESHED: f32 = 2.0;

/// Which frame a lamp stands still in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Space {
    World,
    Cab,
}

/// A lamp in the frame it may stand still in.
#[derive(Clone, Copy, Debug)]
struct Placed {
    space: Space,
    position: DVec3,
    direction: Vec3,
    range: f32,
    radius: f32,
    cos_outer: f32,
    cone: bool,
    /// It is a part of a model.
    of_model: bool,
}

impl Placed {
    fn of(lamp: &LampData, camera: DVec3, cab: Option<&Cab>, of_model: bool) -> Self {
        let world = camera + lamp.place().as_dvec3();
        let inside = cab
            .map(|cab| (cab, cab.to_cab(world)))
            .filter(|(cab, place)| cab.holds(*place, 0.05));
        let (space, position, direction) = match inside {
            Some((cab, place)) => (Space::Cab, place, cab.rotation.transpose() * lamp.direction()),
            None => (Space::World, world, lamp.direction()),
        };
        Self {
            space,
            position,
            direction,
            range: lamp.range().min(MOST_RANGE),
            radius: lamp.colour_radius[3].abs(),
            cos_outer: lamp.cone[0],
            cone: lamp.is_cone(),
            of_model,
        }
    }

    fn same(&self, other: &Self) -> bool {
        self.space == other.space
            && self.position.distance_squared(other.position) < SAME * SAME
            && self.cone == other.cone
            && (!self.cone || self.direction.dot(other.direction) > 0.9999)
            && (self.cos_outer - other.cos_outer).abs() < 0.01
    }

    fn near(&self) -> f32 {
        let least = match (self.space, self.of_model) {
            (Space::Cab, _) => NEAR_IN_CAB,
            (Space::World, true) => NEAR_IN_MODEL,
            (Space::World, false) => NEAR,
        };
        self.radius.clamp(least, least.max(self.range * 0.5))
    }

    fn narrow(&self) -> bool {
        self.cone && self.cos_outer >= NARROW
    }

    fn worth(&self) -> bool {
        let least = match self.space {
            Space::Cab => LEAST_RANGE_IN_CAB,
            Space::World => LEAST_RANGE,
        };
        self.range >= least
    }

    /// From the axes of the maps to those of the frame it stands in: the first axis goes along a narrow cone.
    fn axes(&self) -> Mat3 {
        if !self.narrow() {
            return Mat3::IDENTITY;
        }
        let along = self.direction.normalize_or(Vec3::NEG_Y);
        let (right, up) = along.any_orthonormal_pair();
        Mat3::from_cols(along, right, up)
    }

    /// Which sides of the cube its light falls into, as bits.
    fn sides(&self) -> u8 {
        if self.narrow() {
            return 1;
        }
        if !self.cone {
            return 0b11_1111;
        }
        // the corners of a side are 54.8 degrees away from its middle
        let limit = (self.cos_outer.clamp(-1.0, 1.0).acos() + 0.957).min(std::f32::consts::PI);
        (0..FACES).fold(0, |sides, side| {
            let angle = side_axis(side).dot(self.direction).clamp(-1.0, 1.0).acos();
            sides | u8::from(angle < limit) << side
        })
    }
}

/// The way a side of the cube looks: `+x`, `-x`, `+y`, `-y`, `+z`, `-z`.
fn side_axis(side: usize) -> Vec3 {
    let mut axis = Vec3::ZERO;
    axis[side / 2] = if side.is_multiple_of(2) { 1.0 } else { -1.0 };
    axis
}

/// The cab as the maps see it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Cab {
    origin: DVec3,
    pub rotation: Mat3,
    low: Vec3,
    high: Vec3,
}

impl Cab {
    /// `None` for one with broken numbers.
    pub fn of(space: &CabSpace) -> Option<Self> {
        let axes = DMat3::from_mat4(space.transform);
        let axes = DMat3::from_cols(
            axes.x_axis.try_normalize()?,
            axes.y_axis.try_normalize()?,
            axes.z_axis.try_normalize()?,
        );
        let sound =
            space.transform.is_finite() && space.low.is_finite() && space.high.cmpgt(space.low + 0.1).all();
        sound.then(|| Self {
            origin: space.transform.w_axis.truncate(),
            rotation: axes.as_mat3(),
            low: space.low,
            high: space.high,
        })
    }

    fn to_cab(self, world: DVec3) -> DVec3 {
        self.rotation.as_dmat3().transpose() * (world - self.origin)
    }

    fn holds(&self, place: DVec3, margin: f32) -> bool {
        let place = place.as_vec3();
        place.cmpge(self.low - margin).all() && place.cmple(self.high + margin).all()
    }

    pub fn holds_world(&self, world: DVec3, margin: f32) -> bool {
        self.holds(self.to_cab(world), margin)
    }

    /// The middle of its box, from the camera.
    pub fn middle(&self, camera: DVec3) -> Vec3 {
        let middle = (self.low + self.high) * 0.5;
        (self.origin + self.rotation.as_dmat3() * middle.as_dvec3() - camera).as_vec3()
    }

    pub fn half(&self) -> Vec3 {
        (self.high - self.low) * 0.5
    }
}

/// A lamp seen in the last frame.
#[derive(Clone, Copy, Debug)]
struct Remembered {
    placed: Placed,
    /// Its colour, for how much it matters.
    colour: Vec3,
    /// It was there in the frame before too.
    steady: bool,
    of_frame: bool,
}

/// Six maps and the lamp they belong to.
#[derive(Clone, Copy, Debug)]
struct Place {
    lamp: Option<Placed>,
    /// Frame it was among the lamps chosen last.
    chosen: u64,
    /// Seconds since what stands still was drawn. Infinite: it is not there.
    age: f32,
    /// The version of the scenery it was drawn for.
    version: u64,
    /// Something that moves is in the maps the shaders read.
    stained: bool,
    /// Frame that was looked at last.
    looked: u64,
    /// Frame anything was drawn last; the maps of a lamp that moves are good for that frame alone.
    drawn: u64,
    moves: bool,
    presence: f32,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            lamp: None,
            chosen: 0,
            age: f32::INFINITY,
            version: 0,
            stained: false,
            looked: 0,
            drawn: 0,
            moves: false,
            presence: 0.0,
        }
    }
}

/// What a frame draws into the maps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Task {
    /// What stands still, cleared before.
    Still,
    /// What moves, over what stands still.
    Moving,
    /// Everything at once, cleared before.
    Whole,
}

#[derive(Clone, Copy, Debug)]
struct Draw {
    place: usize,
    side: usize,
    task: Task,
    /// Number of the view.
    view: usize,
}

/// What the shader knows of a place: see `LampPlace` in `lamps/surface.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct PlaceData {
    /// From the camera; the first map.
    place_layer: [f32; 4],
    /// To the axes of the maps, by rows; half of the width of a map 1 m away.
    x_wide: [f32; 4],
    /// The depth is this minus...
    y_depth: [f32; 4],
    /// ...this over the distance.
    z_depth: [f32; 4],
    /// Metres of a texel 1 m away, the least distance, how much of the shadows is there, the range.
    texel_near: [f32; 4],
}

#[derive(Debug)]
struct Maps {
    size: u32,
    places: u32,
    /// What stands still.
    still: wgpu::Texture,
    still_sides: Vec<wgpu::TextureView>,
    /// What the shaders read.
    shown: wgpu::Texture,
    shown_sides: Vec<wgpu::TextureView>,
    all: wgpu::TextureView,
}

impl Maps {
    fn new(gpu: &Gpu, size: u32, places: u32) -> Self {
        let make = |label, usage| {
            gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: places * FACES as u32,
                },
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
                ..TEXTURE
            })
        };
        let sides = |texture: &wgpu::Texture| {
            (0..places * FACES as u32)
                .map(|layer| {
                    texture.create_view(&wgpu::TextureViewDescriptor {
                        dimension: Some(wgpu::TextureViewDimension::D2),
                        base_array_layer: layer,
                        array_layer_count: Some(1),
                        ..wgpu::TextureViewDescriptor::default()
                    })
                })
                .collect()
        };
        let still = make("shadows of lamps, still", wgpu::TextureUsages::COPY_SRC);
        let shown = make(
            "shadows of lamps",
            wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        Self {
            size,
            places,
            still_sides: sides(&still),
            shown_sides: sides(&shown),
            all: shown.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..wgpu::TextureViewDescriptor::default()
            }),
            still,
            shown,
        }
    }

    /// Takes what stands still over into the maps the shaders read.
    fn take_over(&self, encoder: &mut wgpu::CommandEncoder, place: usize) {
        let origin = wgpu::Origin3d {
            x: 0,
            y: 0,
            z: (place * FACES) as u32,
        };
        fn at(texture: &wgpu::Texture, origin: wgpu::Origin3d) -> wgpu::TexelCopyTextureInfo<'_> {
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin,
                aspect: wgpu::TextureAspect::All,
            }
        }
        encoder.copy_texture_to_texture(
            at(&self.still, origin),
            at(&self.shown, origin),
            wgpu::Extent3d {
                width: self.size,
                height: self.size,
                depth_or_array_layers: FACES as u32,
            },
        );
    }
}

/// The shadows of the lamps.
#[derive(Debug, Default)]
pub(super) struct LampShadows {
    maps: Option<Maps>,
    places: Vec<Place>,
    draws: Vec<Draw>,
    remembered: Vec<Remembered>,
    /// The lamps of the frame as they were given, to tell them from those of the models.
    of_frame: Vec<LampData>,
    cab: Option<Cab>,
    /// Maps drawn so far, for the tests.
    pub drawn: u64,
}

impl LampShadows {
    /// Whether anything is there with these settings.
    pub fn wanted(settings: &LampEffectSettings) -> bool {
        settings.shadow_maps > 0
    }

    pub fn set(&mut self, gpu: &Gpu, settings: &LampEffectSettings) {
        if !Self::wanted(settings) {
            *self = Self::default();
            return;
        }
        let fits = |maps: &Maps| maps.size == settings.shadow_size && maps.places == settings.shadow_maps;
        if !self.maps.as_ref().is_some_and(fits) {
            self.maps = None;
            self.maps = Some(Maps::new(gpu, settings.shadow_size, settings.shadow_maps));
            self.places = vec![Place::default(); settings.shadow_maps as usize];
            self.draws.clear();
        }
    }

    /// The maps, for the shaders.
    pub fn maps(&self) -> Option<&wgpu::TextureView> {
        self.maps.as_ref().map(|maps| &maps.all)
    }

    /// The cab of this frame.
    pub fn cab(&self) -> Option<&Cab> {
        self.cab.as_ref()
    }

    /// Chooses the lamps and asks for lists of what casts shadows. `most`: views it may ask for.
    pub fn views(
        &mut self,
        look: &Look<'_>,
        lamps: &[LampData],
        cab: Option<Cab>,
        most: usize,
        views: &mut Vec<ShadowMap>,
    ) {
        self.draws.clear();
        self.of_frame.clear();
        self.of_frame.extend_from_slice(lamps);
        self.cab = cab;
        let settings = &look.settings.lamp_effects;
        if self.maps.is_none() {
            return;
        }
        if look.cut {
            for place in &mut self.places {
                // those of the world stay right wherever the camera goes
                if place.moves || place.lamp.is_some_and(|lamp| lamp.space == Space::Cab) {
                    *place = Place::default();
                }
            }
        }
        let version = look.frame.lamp_effects.still_version;
        for place in &mut self.places {
            place.age += look.elapsed;
            // other scenery: the old maps serve until it is their turn
            if place.version != version && place.age.is_finite() {
                (place.age, place.version) = (1e6, version);
            }
        }
        self.choose(look, lamps, settings.shadow_distance);

        let mut budget = most.min(settings.shadow_faces as usize);
        let camera = look.camera.position;
        let mut asked = |place: &mut Place,
                         number: usize,
                         task: Task,
                         budget: &mut usize,
                         draws: &mut Vec<Draw>|
         -> bool {
            let Some(lamp) = place.lamp else { return false };
            let sides = lamp.sides();
            let count = sides.count_ones() as usize;
            if count > *budget {
                return false;
            }
            *budget -= count;
            for side in (0..FACES).filter(|side| sides >> side & 1 != 0) {
                let casts = match (lamp.space, task) {
                    (Space::Cab, _) => Casts::Inside,
                    (_, Task::Still) => Casts::Still,
                    (_, Task::Moving) => Casts::Moving,
                    (_, Task::Whole) => Casts::All,
                };
                draws.push(Draw {
                    place: number,
                    side,
                    task,
                    view: views.len(),
                });
                views.push(side_map(&lamp, side, camera, cab.as_ref(), settings.shadow_size, casts));
            }
            true
        };
        let number = look.number;
        // the lamps which move first, they have no maps from before; then those without maps, then what moves, then the oldest
        for (index, place) in self.places.iter_mut().enumerate() {
            if place.chosen == number && place.moves && asked(place, index, Task::Whole, &mut budget, &mut self.draws) {
                place.drawn = number;
            }
        }
        for (index, place) in self.places.iter_mut().enumerate() {
            let missing = place.chosen == number && !place.moves && place.age.is_infinite();
            if !missing {
                continue;
            }
            let of_cab = place.lamp.is_some_and(|lamp| lamp.space == Space::Cab);
            let task = if of_cab { Task::Whole } else { Task::Still };
            if asked(place, index, task, &mut budget, &mut self.draws) {
                place.age = 0.0;
                place.version = version;
                (place.drawn, place.looked) = (number, number);
                place.stained = false;
            }
        }
        let mut waiting: Vec<usize> = (0..self.places.len())
            .filter(|&index| {
                let place = &self.places[index];
                place.chosen == number
                    && !place.moves
                    && place.age.is_finite()
                    && place.looked + u64::from(settings.shadow_interval) <= number
            })
            .collect();
        waiting.sort_by_key(|&index| self.places[index].looked);
        for index in waiting {
            let place = &mut self.places[index];
            let of_cab = place.lamp.is_some_and(|lamp| lamp.space == Space::Cab);
            let task = if of_cab { Task::Whole } else { Task::Moving };
            if asked(place, index, task, &mut budget, &mut self.draws) {
                (place.drawn, place.looked) = (number, number);
                if of_cab {
                    place.age = 0.0;
                }
            }
        }
        // when there is nothing else to do a whole lamp goes, also where that is more than a frame should draw
        if self.draws.is_empty() {
            budget = budget.max(2 * FACES).min(most);
        }
        let oldest = self
            .places
            .iter_mut()
            .enumerate()
            .filter(|(_, place)| place.chosen == number && !place.moves && place.age > REFRESHED)
            .filter(|(_, place)| place.age.is_finite() && place.drawn != number)
            .max_by(|(_, a), (_, b)| a.age.total_cmp(&b.age));
        if let Some((index, place)) = oldest {
            let sides = place.lamp.map_or(0, |lamp| lamp.sides().count_ones() as usize);
            // what moves must not be missing for a frame
            let whole = if place.stained { 2 * sides } else { sides };
            if whole <= budget && asked(place, index, Task::Still, &mut budget, &mut self.draws) {
                (place.age, place.drawn) = (0.0, number);
                if place.stained && asked(place, index, Task::Moving, &mut budget, &mut self.draws) {
                    place.looked = number;
                }
            }
        }
    }

    /// Gives the places to the lamps which matter the most. A lamp keeps its place as long as it is chosen.
    fn choose(&mut self, look: &Look<'_>, lamps: &[LampData], reach: f32) {
        struct Candidate {
            placed: Placed,
            weight: f32,
            moves: bool,
            place: Option<usize>,
        }
        let camera = look.camera.position;
        let cab = self.cab;
        let mut candidates: Vec<Candidate> = Vec::new();
        let distance = |placed: &Placed| match (placed.space, &cab) {
            (Space::Cab, Some(cab)) => {
                (cab.origin + cab.rotation.as_dmat3() * placed.position).distance(camera) as f32
            }
            _ => placed.position.distance(camera) as f32,
        };
        let weight = |placed: &Placed, colour: Vec3| {
            let away = (distance(placed) - placed.range * 0.5).max(1.0);
            colour.max_element() * placed.range / (away * away)
        };
        for lamp in lamps {
            // the renderer has a map for it, or nothing casts shadows in it
            if lamp.cone[2] >= 0.0 || lamp.cone[2] <= UNSHADED {
                continue;
            }
            let placed = Placed::of(lamp, camera, cab.as_ref(), false);
            let steady = self.remembered.iter().any(|other| other.placed.same(&placed));
            candidates.push(Candidate {
                weight: weight(&placed, Vec3::from_slice(&lamp.colour_radius)),
                // a torch may stand still for a while; its single map is drawn in every frame, or its shadows would go and come again
                // whenever it stops
                moves: !steady || placed.narrow(),
                placed,
                place: None,
            });
        }
        for lamp in &self.remembered {
            if lamp.steady && !lamp.of_frame && (lamp.placed.space == Space::World || cab.is_some()) {
                candidates.push(Candidate {
                    weight: weight(&lamp.placed, lamp.colour),
                    moves: false,
                    placed: lamp.placed,
                    place: None,
                });
            }
        }
        candidates.retain(|lamp| {
            let far = distance(&lamp.placed) - if lamp.moves { lamp.placed.range * 0.5 } else { 0.0 };
            // six maps in every frame are too much for a lamp which moves
            lamp.placed.worth() && far < reach && (!lamp.moves || lamp.placed.narrow())
        });
        for lamp in &mut candidates {
            lamp.place = self.places.iter().position(|place| {
                let other = place.lamp.filter(|_| !place.moves && !lamp.moves);
                other.is_some_and(|other| other.same(&lamp.placed))
            });
            if lamp.place.is_some() {
                lamp.weight *= 1.5;
            }
        }
        candidates.sort_by(|a, b| b.weight.total_cmp(&a.weight));
        candidates.truncate(self.places.len());
        for lamp in &candidates {
            if let Some(place) = lamp.place.and_then(|index| self.places.get_mut(index)) {
                place.chosen = look.number;
                place.presence = (place.presence + look.elapsed / COMING).min(1.0);
                place.lamp = Some(lamp.placed);
            }
        }
        for lamp in candidates.iter().filter(|lamp| lamp.place.is_none()) {
            let free = self
                .places
                .iter_mut()
                .filter(|place| place.chosen != look.number)
                .min_by_key(|place| place.chosen);
            if let Some(place) = free {
                *place = Place {
                    lamp: Some(lamp.placed),
                    chosen: look.number,
                    moves: lamp.moves,
                    // a torch has its shadows at once, or they would never come
                    presence: if lamp.moves || look.cut { 1.0 } else { 0.0 },
                    ..Place::default()
                };
            }
        }
    }

    /// Draws the maps asked for.
    pub fn draw(&mut self, work: &mut Work<'_, '_>) {
        let Some(maps) = &self.maps else { return };
        let lists = &work.scene.painter.lists.casters;
        let mut last = None;
        for draw in &self.draws {
            let first = last != Some((draw.place, draw.task));
            last = Some((draw.place, draw.task));
            let layer = draw.place * FACES + draw.side;
            if draw.task == Task::Moving {
                let place = &mut self.places[draw.place];
                if first {
                    let any = self.draws.iter().any(|other| {
                        other.place == draw.place
                            && other.task == Task::Moving
                            && lists.get(other.view).is_some_and(|list| !list.is_empty())
                    });
                    if any || place.stained {
                        maps.take_over(work.encoder, draw.place);
                    }
                    place.stained = any;
                }
                if lists.get(draw.view).is_none_or(Vec::is_empty) {
                    continue;
                }
            }
            let sides = if draw.task == Task::Still {
                &maps.still_sides
            } else {
                &maps.shown_sides
            };
            let Some(side) = sides.get(layer) else { continue };
            {
                let mut pass = work.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("shadows of a lamp"),
                    depth_stencil_attachment: Some(if draw.task == Task::Moving {
                        kept_depth(side)
                    } else {
                        depth_attachment(side, 1.0)
                    }),
                    ..wgpu::RenderPassDescriptor::default()
                });
                work.scene.bind(&mut pass);
                work.scene.painter.casters(&mut pass, draw.view);
            }
            self.drawn += 1;
            // the last side of what stands still: it is taken over whole
            let more = self
                .draws
                .iter()
                .any(|other| other.place == draw.place && other.task == draw.task && other.side > draw.side);
            if draw.task == Task::Still && !more {
                maps.take_over(work.encoder, draw.place);
            }
        }
    }

    /// Tells the shaders which lamp has which maps, and remembers the lamps for the next frame. `numbers` has a byte for each
    /// lamp: 1 + the place, 0 for none.
    pub fn assign(
        &mut self,
        look: &Look<'_>,
        lamps: &[LampData],
        places: &mut [PlaceData; PLACES],
        numbers: &mut [u8],
    ) {
        let Some(maps) = &self.maps else { return };
        let camera = look.camera.position;
        let reach = look.settings.lamp_effects.shadow_distance;
        let size = maps.size as f32;
        let ready = |place: &Place| {
            let drawn = if place.moves {
                place.drawn == look.number
            } else {
                place.age.is_finite()
            };
            drawn && place.chosen == look.number
        };
        for (index, (data, place)) in places.iter_mut().zip(&self.places).enumerate() {
            let Some(lamp) = place.lamp.filter(|_| ready(place)) else {
                continue;
            };
            let (from, axes) = place_of(&lamp, self.cab.as_ref(), camera);
            let away = ((reach - from.length()) / (0.15 * reach)).clamp(0.0, 1.0);
            let (near, far) = (lamp.near(), lamp.range.max(1.0));
            let wide = half_width(&lamp, size);
            *data = PlaceData {
                place_layer: from.extend((index * FACES) as f32).to_array(),
                x_wide: axes.x_axis.extend(wide).to_array(),
                y_depth: axes.y_axis.extend(far / (far - near)).to_array(),
                z_depth: axes.z_axis.extend(near * far / (far - near)).to_array(),
                texel_near: [
                    2.0 * wide / size,
                    near,
                    if place.moves { 1.0 } else { place.presence * away },
                    far,
                ],
            };
        }
        let mut seen = Vec::new();
        for (index, lamp) in lamps.iter().enumerate() {
            if lamp.cone[2] >= 0.0 || lamp.cone[2] <= UNSHADED || lamp.place().length() > reach + MOST_RANGE {
                continue;
            }
            let of_frame = self.of_frame.contains(lamp);
            let placed = Placed::of(lamp, camera, self.cab.as_ref(), !of_frame);
            let own = self.places.iter().position(|place| {
                ready(place) && place.lamp.is_some_and(|other| other.same(&placed) || (of_frame && place.moves && other.position.distance_squared(placed.position) < SAME * SAME))
            });
            let shared = || {
                let near = |place: &Place| {
                    place
                        .lamp
                        .filter(|other| ready(place) && other.space == Space::Cab && !other.narrow())
                        .map(|other| other.position.distance(placed.position) as f32)
                };
                self.places
                    .iter()
                    .enumerate()
                    .filter_map(|(index, place)| Some((near(place)?, index)))
                    .filter(|(distance, _)| placed.space == Space::Cab && *distance <= SHARED)
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, index)| index)
            };
            if let (Some(place), Some(number)) = (own.or_else(shared), numbers.get_mut(index)) {
                *number = place as u8 + 1;
            }
            seen.push(Remembered {
                placed,
                colour: Vec3::from_slice(&lamp.colour_radius),
                steady: self.remembered.iter().any(|other| other.placed.same(&placed)),
                of_frame,
            });
        }
        self.remembered = seen;
    }
}

/// Half of the width of a map 1 m away from the lamp. A side of a cube reaches a little over its edge, for the softness.
fn half_width(lamp: &Placed, size: f32) -> f32 {
    if lamp.narrow() {
        let outer = lamp.cos_outer.clamp(NARROW, 1.0).acos();
        outer.tan().max(0.02) * (1.0 + 8.0 / size)
    } else {
        1.0 + 8.0 / size
    }
}

/// Where a lamp is, from the camera, and the axes of its maps in the world, by columns.
fn place_of(lamp: &Placed, cab: Option<&Cab>, camera: DVec3) -> (Vec3, Mat3) {
    match (lamp.space, cab) {
        (Space::Cab, Some(cab)) => {
            let turn = cab.rotation;
            let place = cab.origin - camera + turn.as_dmat3() * lamp.position;
            (place.as_vec3(), turn * lamp.axes())
        }
        _ => ((lamp.position - camera).as_vec3(), lamp.axes()),
    }
}

/// The view of a side of the cube around a lamp.
fn side_map(
    lamp: &Placed,
    side: usize,
    camera: DVec3,
    cab: Option<&Cab>,
    size: u32,
    casts: Casts,
) -> ShadowMap {
    let (place, axes) = place_of(lamp, cab, camera);
    let (near, far) = (lamp.near(), lamp.range.max(1.0));
    let axis = side / 2;
    let along = axes.col(axis) * if side.is_multiple_of(2) { 1.0 } else { -1.0 };
    let (right, up) = (axes.col((axis + 1) % 3), axes.col((axis + 2) % 3));
    look_from(
        place,
        [right, up, along],
        half_width(lamp, size as f32),
        (near, far),
        size,
        casts,
    )
}

/// The view from a place along the last of three axes, `wide` being half of what is seen 1 m away. `lamp_tap` in the shader does the same sums.
pub(super) fn look_from(
    place: Vec3,
    [right, up, along]: [Vec3; 3],
    wide: f32,
    (near, far): (f32, f32),
    size: u32,
    casts: Casts,
) -> ShadowMap {
    let row = |axis: Vec3, scale: f32| (axis * scale).extend(-axis.dot(place) * scale);
    let depth = far / (far - near);
    let rows = [
        row(right, 1.0 / wide),
        row(up, 1.0 / wide),
        row(along, depth) + Vec4::W * (-near * depth),
        row(along, 1.0),
    ];
    let clip = Mat4::from_cols_array_2d(&rows.map(|row| row.to_array())).transpose();
    ShadowMap {
        clip,
        // the shaders of the effects find their way by themselves
        lookup: clip,
        volume: Frustum::of(&clip),
        texel: 2.0 * wide * far / size as f32,
        far,
        casts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{DMat4, DQuat, Vec3Swizzles, Vec4Swizzles};

    fn lamp(position: DVec3) -> Placed {
        Placed {
            space: Space::World,
            position,
            direction: Vec3::NEG_Y,
            range: 20.0,
            radius: 0.1,
            cos_outer: -1.0,
            cone: false,
            of_model: false,
        }
    }

    #[test]
    fn each_way_is_in_the_map_of_its_side() {
        let place = lamp(DVec3::new(3.0, 4.0, 5.0));
        for index in 0..500 {
            let angle = index as f32 * 2.399_963;
            let height = 1.0 - (index as f32 + 0.5) / 250.0;
            let ring = (1.0 - height * height).sqrt();
            let way = Vec3::new(ring * angle.cos(), height, ring * angle.sin()) * 7.0;
            let axis = way.abs().max_position();
            let side = axis * 2 + usize::from(way[axis] < 0.0);
            let map = side_map(&place, side, DVec3::ZERO, None, 256, Casts::All);
            let clip = map.clip * (Vec3::new(3.0, 4.0, 5.0) + way).extend(1.0);
            let spot = clip.xyz() / clip.w;
            assert!(spot.xy().abs().max_element() <= 1.0, "{way} {spot}");
            assert!((0.0..1.0).contains(&spot.z), "{spot}");
            assert!((clip.w - way[axis].abs()).abs() < 1e-5, "the depth goes by the axis");
            assert!(map.volume.sees(Vec3::new(3.0, 4.0, 5.0) + way, 0.01));
            assert!(!map.volume.sees(Vec3::new(3.0, 4.0, 5.0) + way * 10.0, 0.01), "past the range");
        }
    }

    #[test]
    fn a_cone_needs_only_the_sides_it_shines_into() {
        let street = Placed {
            cone: true,
            cos_outer: 60_f32.to_radians().cos(),
            ..lamp(DVec3::ZERO)
        };
        let sides = street.sides();
        assert_eq!(sides & 0b1000, 0b1000, "down");
        assert_eq!(sides & 0b0100, 0, "not up: {sides:b}");
        let torch = Placed {
            cone: true,
            cos_outer: 16_f32.to_radians().cos(),
            direction: Vec3::new(0.6, -0.1, 0.7).normalize(),
            ..lamp(DVec3::ZERO)
        };
        assert_eq!(torch.sides(), 1);
        let map = side_map(&torch, 0, DVec3::ZERO, None, 256, Casts::All);
        let clip = map.clip * (torch.direction * 10.0).extend(1.0);
        assert!(clip.xy().length() < 1e-4 && (clip.w - 10.0).abs() < 1e-4, "{clip}");
    }

    #[test]
    fn a_lamp_of_a_cab_stands_still_in_a_moving_train() {
        let cab_at = |along: f64, turn: f64| {
            Cab::of(&CabSpace {
                transform: DMat4::from_rotation_translation(
                    DQuat::from_rotation_y(turn),
                    DVec3::new(50_000.0, 100.0, along),
                ),
                low: Vec3::new(-1.4, 1.0, 5.0),
                high: Vec3::new(1.4, 3.3, 7.0),
            })
            .expect("a sound cab")
        };
        let inside = DVec3::new(0.4, 3.0, 6.0);
        let mut last: Option<Placed> = None;
        for (along, turn) in [(0.0, 0.0), (0.7, 0.01), (1.4, 0.02)] {
            let cab = cab_at(along, turn);
            let world = cab.origin + cab.rotation.as_dmat3() * inside;
            let camera = world + DVec3::new(0.3, -0.5, 0.2);
            let data = LampData::of(
                &crate::frame::Lamp {
                    position: world,
                    shadows: true,
                    ..crate::frame::Lamp::default()
                },
                &crate::Camera {
                    position: camera,
                    ..crate::Camera::default()
                },
            )
            .expect("a sound lamp");
            let placed = Placed::of(&data, camera, Some(&cab), false);
            assert_eq!(placed.space, Space::Cab);
            assert!(last.is_none_or(|last| last.same(&placed)), "{last:?} {placed:?}");
            let (from, _) = place_of(&placed, Some(&cab), camera);
            assert!((from - data.place()).length() < 1e-4);
            last = Some(placed);
        }
        let broken = CabSpace {
            transform: DMat4::ZERO,
            low: Vec3::ZERO,
            high: Vec3::ONE,
        };
        assert!(Cab::of(&broken).is_none());
    }
}
