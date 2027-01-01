// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/skyocclusion.cpp, rendering/vulkan14/vulkan14skyocclusion.cpp
//! Tunnels, bridges, halls and the roofs of stations keep the light of the sky and of the sun out.
//!
//! The scenery around the camera is seen from above, in tiles: the highest surface and the lowest one which faces down. From these heights the
//! card works out for each square metre which share of the sky is seen over it and under what stands over it, and up to which height the
//! sun shines in (`shaders/lamps/dark.wgsl`). A tile is worked out once when it comes near and again now and then, since models arrive one
//! after another. The original gathers the triangles on the processor for the same sums; here the card draws them, for it has them already.

use std::sync::{Arc, Mutex};

use glam::{DVec3, IVec2, Mat4, Vec3, Vec4};

use crate::batches::Way;
use crate::camera::Frustum;
use crate::effects::{Look, Setup, Work};
use crate::gpu::Gpu;
use crate::mesh::GpuVertex;
use crate::pipelines::{module, per_vertex};
use crate::shaders::{Base, Program, SURFACE, wgsl};
use crate::shadows::{Casts, ShadowMap};
use crate::targets::{COLOUR, DEPTH, TEXTURE, depth_attachment};

use super::kernel::{Bind, Kernels, computing, storage, uniform, view, with_file};

/// The program of the models with an entry of our own.
pub(super) const ABOVE: Program = Program {
    name: "above",
    own: &ABOVE_FILES,
    ..SURFACE
};
const ABOVE_FILES: [&str; SURFACE.own.len() + 1] = with_file(SURFACE.own, wgsl!("lamps/above"));
pub(super) const DARK: Program = Program::new("dark", Base::None, &[wgsl!("lamps/dark")]);

/// How finely the dark places are worked out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DarkPlaces {
    /// Nothing keeps the light of the sky out but what the application says of the whole picture ([`Shade`](crate::frame::Shade)).
    #[default]
    Off,
    /// 96 m around the camera, by the metre.
    Near,
    /// 192 m around the camera, by the metre.
    Far,
    /// The same by half a metre.
    Fine,
}

/// How a level is laid out.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    /// Side of a tile, metres.
    tile: f32,
    texels: u32,
    directions: u32,
    steps: u32,
    reach: f32,
    sun_steps: u32,
    sun_reach: f32,
}

/// Tiles along the map.
const TILES: i32 = 8;
const COUNT: usize = (TILES * TILES) as usize;
/// Tiles seen from above in a frame.
const LAYERS: usize = 8;
/// The scenery is seen from so far over the camera to as far under it, metres.
const HIGH: f32 = 500.0;
/// The pictures count from another height when the camera is this far from the old one, metres: they have few digits.
const REBASED: f64 = 60.0;
/// The sun has moved when the cosine of the way it went is under this, a quarter of a degree.
const SUN_MOVED: f32 = 0.99999;
/// Frames from one tile drawn again to the next.
const AGAIN: u64 = 12;
/// The same while nothing has arrived or gone: for what was hidden or shown without a word.
const SELDOM: u64 = 240;
/// Places [`LightMeter`] takes.
const ASKED: usize = 32;

impl DarkPlaces {
    fn layout(self) -> Option<Layout> {
        let near = Layout {
            tile: 32.0,
            texels: 32,
            directions: 8,
            steps: 8,
            reach: 32.0,
            sun_steps: 12,
            sun_reach: 64.0,
        };
        match self {
            DarkPlaces::Off => None,
            DarkPlaces::Near => Some(near),
            DarkPlaces::Far => Some(Layout {
                tile: 64.0,
                texels: 64,
                directions: 12,
                steps: 10,
                reach: 48.0,
                sun_steps: 16,
                sun_reach: 128.0,
            }),
            DarkPlaces::Fine => Some(Layout {
                tile: 64.0,
                texels: 128,
                directions: 16,
                steps: 12,
                reach: 64.0,
                sun_steps: 24,
                sun_reach: 128.0,
            }),
        }
    }
}

/// How much light there is at places of the world, for what the application has to know: headlights are dimmed by day but not in a tunnel,
/// the lamps of a coach go on there.
///
/// It is given to the renderer in [`LampEffectInput::meter`](super::LampEffectInput::meter), asked at any time and answers some frames later.
/// Without [`DarkPlaces`] it is as light as in the open everywhere.
#[derive(Clone, Debug, Default)]
pub struct LightMeter(Arc<Mutex<Meter>>);

#[derive(Debug, Default)]
struct Meter {
    places: Vec<DVec3>,
    answers: Vec<LightLevel>,
}

/// The light at a place, against that in the open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightLevel {
    /// Share of the light of the sky.
    pub sky: f32,
    /// Share of the light of the sun.
    pub sun: f32,
}

impl Default for LightLevel {
    fn default() -> Self {
        Self { sky: 1.0, sun: 1.0 }
    }
}

impl LightLevel {
    /// Both together, 0 to 1: how light a vehicle finds it.
    pub fn whole(self) -> f32 {
        (0.35 * self.sky + 0.65 * self.sun).clamp(0.0, 1.0)
    }
}

impl LightMeter {
    /// Asks for the light at up to 32 places of the world, in place of those asked for before.
    pub fn ask(&self, places: &[DVec3]) {
        if let Ok(mut meter) = self.0.lock() {
            meter.places.clear();
            meter.places.extend(places.iter().take(ASKED));
        }
    }

    /// The light at the place of the given number, in the order they were asked for.
    pub fn light(&self, number: usize) -> LightLevel {
        let meter = self.0.lock().ok();
        meter
            .and_then(|meter| meter.answers.get(number).copied())
            .unwrap_or_default()
    }
}

/// `DarkRules` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct Rules {
    layout: [u32; 4],
    sun: [u32; 4],
    scale: [f32; 4],
    way: [f32; 4],
    seen: [f32; 4],
    tiles: [[i32; 4]; COUNT],
    jobs: [[u32; 4]; COUNT],
}

#[derive(Clone, Copy, Debug)]
struct Tile {
    /// In the world, in tiles.
    at: IVec2,
    /// What stands there is known.
    laid: bool,
    /// Its shares have to be worked out.
    dirty: bool,
    /// It holds another part of the world: the old one goes first.
    emptied: bool,
}

/// A tile seen from above in this frame.
#[derive(Clone, Copy, Debug)]
struct Seen {
    slot: usize,
    view: usize,
}

#[derive(Debug)]
struct Made {
    layout: Layout,
    kernels: Kernels<5>,
    /// One for each kind of work of a frame, since each has its own tiles: lay, open, search.
    rules: [wgpu::Buffer; 3],
    groups: [wgpu::BindGroup; 3],
    asked: wgpu::Buffer,
    answers: wgpu::Buffer,
    reading: Reading,
    tops: Vec<wgpu::TextureView>,
    ceilings: Vec<wgpu::TextureView>,
    shown: wgpu::TextureView,
    top: wgpu::RenderPipeline,
    ceiling: wgpu::RenderPipeline,
    #[cfg(test)]
    results: wgpu::Buffer,
}

const LAY: usize = 0;
const OPEN: usize = 1;
const SEARCH: usize = 2;
const WRITE_AGAIN: usize = 3;
const MEASURE: usize = 4;

/// The answers on their way from the card.
#[derive(Debug)]
struct Reading {
    buffer: wgpu::Buffer,
    state: Arc<Mutex<Trip>>,
    count: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Trip {
    #[default]
    Free,
    Sent,
    Mapping,
    There,
}

/// The dark places around the camera.
#[derive(Debug, Default)]
pub(super) struct Darkness {
    made: Option<Made>,
    tiles: Vec<Tile>,
    seen: Vec<Seen>,
    /// Height the pictures count from.
    base: f64,
    rebased: bool,
    sun: Vec3,
    next: usize,
    version: u64,
    middle: IVec2,
    /// Height of what is seen from above in this frame.
    top_of_view: f32,
    /// [`Look::still`] when the last round began, and the tiles left of it.
    still: u64,
    left: usize,
}

fn wrap(tile: IVec2) -> usize {
    let at = tile.rem_euclid(IVec2::splat(TILES));
    (at.y * TILES + at.x) as usize
}

impl Darkness {
    pub fn set(&mut self, setup: &Setup<'_>) {
        let wanted = setup.settings.lamp_effects.dark_places.layout();
        let Some(layout) = wanted.filter(|_| setup.gpu.takes_effects()) else {
            *self = Self::default();
            return;
        };
        if setup.anew || self.made.as_ref().is_none_or(|made| made.layout != layout) {
            *self = Self {
                made: Some(Made::new(setup, layout)),
                ..Self::default()
            };
        }
    }

    /// The pictures, for the shaders.
    pub fn maps(&self) -> Option<&wgpu::TextureView> {
        self.made.as_ref().map(|made| &made.shown)
    }

    /// The numbers of all texels, before they are written into the pictures.
    #[cfg(test)]
    pub fn results(&self) -> Option<&wgpu::Buffer> {
        self.made.as_ref().map(|made| &made.results)
    }

    /// What the shaders need to find their way in the pictures: `dark_origin` and `dark_height`.
    pub fn numbers(&self, camera: DVec3) -> [Vec4; 2] {
        let Some(made) = &self.made else {
            return [Vec4::ZERO; 2];
        };
        let size = f64::from(made.layout.tile) * f64::from(TILES);
        let reach = made.layout.tile * (TILES / 2 - 1) as f32;
        [
            Vec4::new(
                camera.x.rem_euclid(size) as f32,
                camera.z.rem_euclid(size) as f32,
                1.0 / size as f32,
                (made.layout.texels * TILES as u32) as f32,
            ),
            Vec4::new((camera.y - self.base) as f32, reach * 0.8, 5.0 / reach, 1.0),
        ]
    }

    /// No tiles are looked at in the pictures after the first of a frame.
    pub fn rest(&mut self) {
        self.seen.clear();
    }

    /// Follows the camera and asks for tiles seen from above, at most `most`.
    pub fn views(&mut self, look: &Look<'_>, sun: Vec3, most: usize, views: &mut Vec<ShadowMap>) {
        self.seen.clear();
        let Some(made) = &self.made else { return };
        let layout = made.layout;
        let camera = look.camera.position;
        let tile = f64::from(layout.tile);
        let middle = IVec2::new((camera.x / tile).floor() as i32, (camera.z / tile).floor() as i32);
        let version = look.frame.lamp_effects.still_version;
        let empty = self.tiles.is_empty();
        if empty {
            self.tiles = vec![
                Tile {
                    at: IVec2::MAX,
                    laid: false,
                    dirty: false,
                    emptied: false,
                };
                COUNT
            ];
            self.version = version;
        }
        if empty || (camera.y - self.base).abs() > REBASED {
            self.base = camera.y;
            self.rebased = true;
        }
        if empty || middle != self.middle {
            self.middle = middle;
            let first = middle - TILES / 2;
            for index in 0..COUNT as i32 {
                let at = first + IVec2::new(index % TILES, index / TILES);
                let slot = &mut self.tiles[wrap(at)];
                if slot.at != at {
                    *slot = Tile {
                        at,
                        laid: false,
                        dirty: true,
                        emptied: true,
                    };
                }
            }
        }
        if sun.normalize_or_zero().dot(self.sun) < SUN_MOVED {
            self.sun = sun.normalize_or_zero();
            for tile in &mut self.tiles {
                tile.dirty |= tile.laid;
            }
        }
        let near = |tile: &Tile| (tile.at - middle).length_squared();
        let mut missing: Vec<usize> = (0..COUNT).filter(|&slot| !self.tiles[slot].laid).collect();
        missing.sort_by_key(|&slot| near(&self.tiles[slot]));
        let most = most.min(LAYERS);
        // a few in a frame, unless nearly all are missing
        let budget = if missing.len() > COUNT / 2 { LAYERS } else { 2 };
        missing.truncate(budget.min(most));
        if missing.is_empty() && most > 0 {
            // other scenery is looked at at once, tile by tile; the same one now and then, for what has arrived since
            let hurry = self.version != version;
            // once all of them were looked at since something arrived, there is hardly a reason to look again
            if self.still != look.still {
                (self.still, self.left) = (look.still, COUNT);
            }
            let pause = if self.left > 0 { AGAIN } else { SELDOM };
            if hurry || look.number.is_multiple_of(pause) {
                self.left = self.left.saturating_sub(1);
                missing.push(self.next);
                self.next = (self.next + 1) % COUNT;
                if hurry && self.next == 0 {
                    self.version = version;
                }
            }
        }
        self.top_of_view = camera.y as f32 + HIGH;
        for slot in missing {
            let corner = self.tiles[slot].at.as_dvec2() * tile;
            let x = (corner.x - camera.x) as f32;
            let z = (corner.y - camera.z) as f32;
            let scale = 2.0 / layout.tile;
            let deep = 1.0 / (2.0 * HIGH);
            let rows = [
                [scale, 0.0, 0.0, -1.0 - x * scale],
                [0.0, 0.0, -scale, 1.0 + z * scale],
                [0.0, -deep, 0.0, 0.5],
                [0.0, 0.0, 0.0, 1.0],
            ];
            let clip = Mat4::from_cols_array_2d(&rows).transpose();
            self.seen.push(Seen {
                slot,
                view: views.len(),
            });
            views.push(ShadowMap {
                clip,
                lookup: clip,
                volume: Frustum::of(&clip),
                texel: layout.tile / layout.texels as f32,
                least: layout.tile / layout.texels as f32 * crate::shadows::LEAST,
                far: f32::INFINITY,
                casts: Casts::Roofs,
            });
        }
    }

    /// Draws the tiles and works the shares out.
    pub fn work(&mut self, work: &mut Work<'_, '_>) {
        let Some(made) = &mut self.made else { return };
        let look = work.scene.look;
        let gpu = look.gpu;
        let layout = made.layout;
        for (layer, seen) in self.seen.iter().enumerate() {
            for (target, pipeline) in [
                (&made.tops[layer], &made.top),
                (&made.ceilings[layer], &made.ceiling),
            ] {
                let mut pass = work.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("from above"),
                    depth_stencil_attachment: Some(depth_attachment(target, 1.0)),
                    ..wgpu::RenderPassDescriptor::default()
                });
                work.scene.bind(&mut pass);
                let painter = &work.scene.painter;
                painter.view(&mut pass, seen.view as u32);
                if let Some(list) = painter.lists.casters.get(seen.view) {
                    // trees and fences let the light of the sky through
                    painter.batches(&mut pass, list, |batch| {
                        (batch.way == Way::Solid).then_some(pipeline.into())
                    });
                }
            }
        }

        let mut open = Vec::new();
        for seen in &self.seen {
            self.tiles[seen.slot].laid = true;
        }
        for seen in &self.seen {
            let at = self.tiles[seen.slot].at;
            for index in 0..9 {
                let other = at + IVec2::new(index % 3 - 1, index / 3 - 1);
                let slot = wrap(other);
                if self.tiles[slot].at == other && self.tiles[slot].laid && !open.contains(&slot) {
                    open.push(slot);
                    self.tiles[slot].dirty = true;
                }
            }
        }
        // the shares go by the tiles around too, so they wait until most of those are there
        let loading = self.tiles.iter().filter(|tile| !tile.laid).count() > COUNT / 2;
        let mut search: Vec<(usize, bool)> = (0..COUNT)
            .filter(|&slot| self.tiles[slot].dirty)
            .filter(|&slot| self.tiles[slot].emptied || (self.tiles[slot].laid && !loading))
            .map(|slot| (slot, self.tiles[slot].emptied))
            .collect();
        search
            .sort_by_key(|&(slot, emptied)| (!emptied, (self.tiles[slot].at - self.middle).length_squared()));
        let emptied = search.iter().filter(|(_, emptied)| *emptied).count();
        search.truncate(emptied + if look.cut { COUNT } else { 3 });
        for &(slot, emptied) in &search {
            let tile = &mut self.tiles[slot];
            // Emptied it is as light as in the open until its turn comes. One which was laid in this very frame has to be emptied all the same: the
            // pictures begin as zeros, and those mean that no light gets there
            tile.dirty = emptied && tile.laid;
            tile.emptied = false;
        }

        let sun = self.sun;
        let across = (sun.x * sun.x + sun.z * sun.z).sqrt();
        let (way, rise) = if across < 1e-4 {
            (glam::Vec2::X, 1e6)
        } else {
            (glam::Vec2::new(sun.x, sun.z) / across, sun.y / across)
        };
        let mut rules = Rules {
            layout: [layout.texels, TILES as u32, layout.directions, layout.steps],
            sun: [layout.sun_steps, u32::from(sun.y > 0.01), 0, 0],
            scale: [
                layout.tile / layout.texels as f32,
                layout.reach,
                layout.sun_reach,
                self.base as f32,
            ],
            way: [way.x, way.y, rise, 0.0],
            seen: [self.top_of_view, 2.0 * HIGH, 0.0, 0.0],
            tiles: [[0; 4]; COUNT],
            jobs: [[0; 4]; COUNT],
        };
        for (entry, tile) in rules.tiles.iter_mut().zip(&self.tiles) {
            *entry = [tile.at.x, tile.at.y, i32::from(tile.laid), 0];
        }
        let lists: [Vec<[u32; 4]>; 3] = [
            self.seen
                .iter()
                .enumerate()
                .map(|(layer, seen)| [seen.slot as u32, layer as u32, 0, 0])
                .collect(),
            open.iter().map(|&slot| [slot as u32, 0, 0, 0]).collect(),
            search
                .iter()
                .map(|&(slot, emptied)| [slot as u32, 0, u32::from(emptied), 0])
                .collect(),
        ];
        for (buffer, list) in made.rules.iter().zip(&lists) {
            rules.jobs = [[0; 4]; COUNT];
            for (job, given) in rules.jobs.iter_mut().zip(list) {
                *job = *given;
            }
            gpu.queue.write_buffer(buffer, 0, bytemuck::bytes_of(&rules));
        }
        let ask = made.reading.ask(gpu, look.frame.lamp_effects.meter, &made.asked);
        if lists.iter().all(Vec::is_empty) && !self.rebased && !ask {
            return;
        }
        {
            let mut pass = computing(work.encoder, "dark places");
            let across = layout.texels.div_ceil(8);
            for kernel in [LAY, OPEN, SEARCH] {
                made.kernels.run(
                    &mut pass,
                    kernel,
                    &made.groups[kernel],
                    [across, across, lists[kernel].len() as u32],
                );
            }
            if std::mem::take(&mut self.rebased) {
                let across = (layout.texels * TILES as u32).div_ceil(8);
                made.kernels
                    .run(&mut pass, WRITE_AGAIN, &made.groups[SEARCH], [across, across, 1]);
            }
            if ask {
                made.kernels
                    .run(&mut pass, MEASURE, &made.groups[SEARCH], [1, 1, 1]);
            }
        }
        if ask {
            let bytes = made.answers.size();
            work.encoder
                .copy_buffer_to_buffer(&made.answers, 0, &made.reading.buffer, 0, bytes);
        }
    }
}

impl Reading {
    fn new(gpu: &Gpu) -> Self {
        Self {
            buffer: gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("light at places"),
                size: (ASKED * size_of::<Vec4>()) as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            state: Arc::default(),
            count: 0,
        }
    }

    /// Takes what has come and tells whether the next places are to be measured.
    fn ask(&mut self, gpu: &Gpu, meter: Option<&LightMeter>, asked: &wgpu::Buffer) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        match *state {
            Trip::Sent => {
                // the frame which wrote it has gone to the card
                *state = Trip::Mapping;
                let done = Arc::clone(&self.state);
                drop(state);
                self.buffer
                    .slice(..)
                    .map_async(wgpu::MapMode::Read, move |result| {
                        if let Ok(mut state) = done.lock() {
                            *state = if result.is_ok() { Trip::There } else { Trip::Free };
                        }
                    });
                return false;
            }
            Trip::Mapping => return false,
            Trip::There => {
                if let Ok(bytes) = self.buffer.slice(..).get_mapped_range() {
                    let answers: Vec<LightLevel> = bytes
                        .as_chunks::<16>()
                        .0
                        .iter()
                        .take(self.count)
                        .map(|answer| {
                            let number = |at: usize| {
                                f32::from_le_bytes([
                                    answer[at],
                                    answer[at + 1],
                                    answer[at + 2],
                                    answer[at + 3],
                                ])
                            };
                            LightLevel {
                                sky: number(0),
                                sun: number(4),
                            }
                        })
                        .collect();
                    if let Some(Ok(mut meter)) = meter.map(|meter| meter.0.lock()) {
                        meter.answers = answers;
                    }
                }
                self.buffer.unmap();
                *state = Trip::Free;
            }
            Trip::Free => {}
        }
        let Some(Ok(meter)) = meter.map(|meter| meter.0.lock()) else {
            return false;
        };
        if meter.places.is_empty() {
            return false;
        }
        let mut places = [[0.0_f32; 4]; ASKED];
        for (entry, place) in places
            .iter_mut()
            .zip(&meter.places)
            .filter(|(_, place)| place.is_finite())
        {
            *entry = place.as_vec3().extend(1.0).to_array();
        }
        gpu.queue.write_buffer(asked, 0, bytemuck::cast_slice(&places));
        self.count = meter.places.len();
        *state = Trip::Sent;
        true
    }
}

impl Made {
    fn new(setup: &Setup<'_>, layout: Layout) -> Self {
        use wgpu::TextureViewDimension::D2Array;
        let gpu = setup.gpu;
        let device = &gpu.device;
        let side = layout.texels * TILES as u32;
        let texels = u64::from(side) * u64::from(side);
        let from_above = |label| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: layout.texels,
                    height: layout.texels,
                    depth_or_array_layers: LAYERS as u32,
                },
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                ..TEXTURE
            });
            let whole = texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(D2Array),
                ..wgpu::TextureViewDescriptor::default()
            });
            let layers: Vec<_> = (0..LAYERS as u32)
                .map(|layer| {
                    texture.create_view(&wgpu::TextureViewDescriptor {
                        dimension: Some(wgpu::TextureViewDimension::D2),
                        base_array_layer: layer,
                        array_layer_count: Some(1),
                        ..wgpu::TextureViewDescriptor::default()
                    })
                })
                .collect();
            (whole, layers)
        };
        let (tops_whole, tops) = from_above("tops");
        let (ceilings_whole, ceilings) = from_above("ceilings");
        let shown = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("dark places"),
                size: wgpu::Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: 2,
                },
                format: COLOUR,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                ..TEXTURE
            })
            .create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(D2Array),
                ..wgpu::TextureViewDescriptor::default()
            });
        let kernels = Kernels::new(
            gpu,
            &DARK,
            &[
                Bind::Uniform,
                Bind::Change,
                Bind::Change,
                Bind::Change,
                Bind::Depth(D2Array),
                Bind::Depth(D2Array),
                Bind::Write(COLOUR, D2Array),
                Bind::Uniform,
                Bind::Change,
            ],
            ["lay", "open", "search", "write_again", "measure"],
        );
        let raw = storage(gpu, "heights", texels * 8);
        let opened = storage(gpu, "heights without poles", texels * 8);
        let results = storage(gpu, "shares of the sky", texels * 32);
        let asked = uniform::<[Vec4; ASKED]>(gpu, "places asked for");
        let answers = storage(gpu, "light at places", (ASKED * size_of::<Vec4>()) as u64);
        let rules = ["lay", "open", "search"].map(|label| uniform::<Rules>(gpu, label));
        let groups = [0, 1, 2].map(|index: usize| {
            kernels.group(
                gpu,
                &[
                    rules[index].as_entire_binding(),
                    raw.as_entire_binding(),
                    opened.as_entire_binding(),
                    results.as_entire_binding(),
                    view(&tops_whole),
                    view(&ceilings_whole),
                    view(&shown),
                    asked.as_entire_binding(),
                    answers.as_entire_binding(),
                ],
            )
        });
        let program = module(gpu, &ABOVE);
        let pipeline_layout = setup
            .layouts
            .scene(gpu, "above", Some(&setup.layouts.material), true);
        let constants = setup.shape.switches.constants();
        let pipeline = |vertex, fragment: Option<&str>| {
            let compilation_options = wgpu::PipelineCompilationOptions {
                constants: &constants,
                ..wgpu::PipelineCompilationOptions::default()
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vertex),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &program,
                    entry_point: Some(vertex),
                    compilation_options: compilation_options.clone(),
                    buffers: &[per_vertex(size_of::<GpuVertex>(), &GpuVertex::ATTRIBUTES)],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: fragment.map(|entry| wgpu::FragmentState {
                    module: &program,
                    entry_point: Some(entry),
                    compilation_options,
                    targets: &[],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            layout,
            kernels,
            rules,
            groups,
            asked,
            answers,
            reading: Reading::new(gpu),
            tops,
            ceilings,
            shown,
            top: pipeline("vs_top", None),
            ceiling: pipeline("vs_ceiling", Some("fs_ceiling")),
            #[cfg(test)]
            results,
        }
    }
}
