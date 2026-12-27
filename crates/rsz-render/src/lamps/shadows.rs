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

use glam::Vec3;

use crate::effects::{Look, Work};
use crate::gpu::Gpu;
use crate::lights::{LampData, UNSHADED};
use crate::shadows::{Casts, ShadowMap};
use crate::targets::{DEPTH, TEXTURE, depth_attachment, kept_depth};

use super::LampEffectSettings;
use super::placed::{Cab, FACES, MOST_RANGE, Placed, SAME, Space, half_width, place_of, side_map};

/// The most places. The shader has the same number.
pub(super) const PLACES: usize = 16;
/// A light of a cab without maps of its own takes those of the closest one within this distance, metres.
const SHARED: f32 = 1.0;
/// Seconds in which the shadows of a lamp come.
const COMING: f32 = 0.35;
/// So many frames after a cut they are there at once: the lamps of models are known a frame later, and the budget may take some more.
const AT_ONCE: u32 = 10;
/// What stands still is drawn anew once in a while, since things arrive from the disk one after another: seconds.
const REFRESHED: f32 = 2.0;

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
    ///
    /// Side by side, not all at once: wgpu 31 has room for two changes of state in a copy, and panics where the sides of a lamp were
    /// left in more states than that, as with one which leans and lights every other side.
    fn take_over(&self, encoder: &mut wgpu::CommandEncoder, place: usize) {
        for side in 0..FACES {
            let of = |texture| wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: (place * FACES + side) as u32,
                },
                aspect: wgpu::TextureAspect::All,
            };
            encoder.copy_texture_to_texture(
                of(&self.still),
                of(&self.shown),
                wgpu::Extent3d {
                    width: self.size,
                    height: self.size,
                    depth_or_array_layers: 1,
                },
            );
        }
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
    /// Frames since the last cut.
    since_cut: u32,
    /// Maps drawn so far, for the tests.
    pub drawn: u64,
    /// This is not the first picture of the frame.
    again: bool,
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

    /// The same frame is seen from another place: no maps are drawn, and the lamps are those of before.
    pub fn again(&mut self, lamps: &[LampData]) {
        self.again = true;
        self.draws.clear();
        self.of_frame.clear();
        self.of_frame.extend_from_slice(lamps);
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
        self.since_cut = if look.cut {
            0
        } else {
            self.since_cut.saturating_add(1)
        };
        self.again = false;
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
                views.push(side_map(
                    &lamp,
                    side,
                    camera,
                    cab.as_ref(),
                    settings.shadow_size,
                    casts,
                ));
            }
            true
        };
        let number = look.number;
        // the lamps which move first, they have no maps from before; then those without maps, then what moves, then the oldest
        for (index, place) in self.places.iter_mut().enumerate() {
            if place.chosen == number
                && place.moves
                && asked(place, index, Task::Whole, &mut budget, &mut self.draws)
            {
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
                place.drawn = number;
                place.stained = false;
                // what moves comes along at once if there is room, or first thing in the next frame
                let whole = of_cab || asked(place, index, Task::Moving, &mut budget, &mut self.draws);
                place.looked = if whole { number } else { 0 };
            }
        }
        let interval = look.frames_between(settings.shadow_interval);
        let mut waiting: Vec<usize> = (0..self.places.len())
            .filter(|&index| {
                let place = &self.places[index];
                place.chosen == number
                    && !place.moves
                    && place.age.is_finite()
                    && place.looked + interval <= number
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
                // After a cut nothing is known of the frame before, and nearly all lamps stand still
                moves: placed.narrow() || !(steady || look.cut),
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
                    presence: if lamp.moves || self.since_cut <= AT_ONCE {
                        1.0
                    } else {
                        0.0
                    },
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
                ready(place)
                    && place.lamp.is_some_and(|other| {
                        other.same(&placed)
                            || (of_frame
                                && place.moves
                                && other.position.distance_squared(placed.position) < SAME * SAME)
                    })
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
        // from another place other lamps are near
        if !self.again {
            self.remembered = seen;
        }
    }
}
