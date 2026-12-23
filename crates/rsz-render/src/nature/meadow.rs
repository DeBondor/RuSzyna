// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/grassfield.cpp, rendering/vulkan14/vulkan14grass.cpp
//! Grass and crops made of blades and stalks around the camera.
//!
//! The processor finds the patches of ground near the camera with grass on them and says how many plants to look at in each. The card
//! works out each plant once a frame (`sow.wgsl`), leaves out those not seen, and draws the rest from lists by how finely they
//! are made (`blade.wgsl`).

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Vec2, Vec3, Vec4, Vec4Swizzles};
use wgpu::util::DeviceExt;

use super::cache::{Cache, KeptTile};
use super::kinds::{GrassKind, KindData, Plant, Reach, Season};
use super::press::Press;
use super::relief::volume;
use super::tiles::MOST_KINDS;
use super::wind::Wind;
use crate::buffers::Growing;
use crate::camera::Frustum;
use crate::effects::{Scene, Setup, Work};
use crate::gpu::Gpu;
use crate::layouts::{EXACT, OWN, SMOOTH, uniform_entry};
use crate::material::Role;
use crate::pipelines::{Deep, Kind, Shape, deep, make, module, per_instance};
use crate::resources::Resources;
use crate::shaders::{Base, Program, wgsl};
use crate::targets::TEXTURE;

pub(super) const SOW: Program = Program::new(
    "sow",
    Base::None,
    &[wgsl!("nature/gust"), wgsl!("nature/plants"), wgsl!("nature/sow")],
);
pub(super) const BLADES: Program = Program::new(
    "blades",
    Base::Lit,
    &[wgsl!("nature/plants"), wgsl!("nature/blade")],
);

/// The most kinds of plants in a scenery.
pub(super) const KINDS: usize = 64;
/// Lists of plants by how finely they are drawn: blades of 3, 2 and 1 segments, ears and stalks fine and coarse, heads of cards
/// fine and coarse. The programs have the same order.
const LISTS: usize = 7;
/// Segments of the plants of a list, and whether they are cards.
const MADE: [(u32, Head); LISTS] = [
    (3, Head::None),
    (2, Head::None),
    (1, Head::None),
    (3, Head::Ear),
    (1, Head::Ear),
    (3, Head::Cards),
    (1, Head::Cards),
];
/// Bytes of a plant in a list.
const PLANT: u64 = 48;
/// Plants are finely made up to so many times the distance they thin out at. The shader has the same.
const FINE: f32 = 1.5;
/// Plants looked at by a group of the program.
const JOB: u32 = 64;
/// The most plants looked at in a patch and in a frame.
const MOST_IN_PATCH: u32 = 65_536;
const MOST_LOOKED_AT: u32 = 4_000_000;
/// The most groups the card is given at a time, as every card takes them.
const MOST_GROUPS: usize = 65_535;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Head {
    None,
    Ear,
    Cards,
}

/// `Growing` in shaders/nature/plants.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct FrameNumbers {
    planes: [Vec4; 5],
    wind: Vec4,
    carried: Vec4,
    time: Vec4,
    season: Vec4,
    pressed: Vec4,
    last_pressed: Vec4,
    camera: Vec4,
    lists: [[u32; 4]; 8],
    kinds: [KindData; KINDS],
}

/// `Square` in shaders/nature/sow.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
struct SquareData {
    corner: Vec4,
    sides: Vec4,
    kinds: [u32; 4],
    share: Vec4,
    bound: Vec4,
    world: Vec4,
}

/// Bytes from the numbers of a square to those of the next.
const SLOT: usize = 256;

/// `Patch` in shaders/nature/sow.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
struct PatchData {
    corner: Vec2,
    side: f32,
    full: f32,
    fill: f32,
    number: [i32; 2],
    count: u32,
}

/// As `draw_indexed_indirect` takes it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
struct DrawData {
    index_count: u32,
    count: u32,
    first_index: u32,
    base_vertex: u32,
    first_instance: u32,
}

/// The kinds of a frame as the squares need them.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sorts<'a> {
    pub kinds: &'a [GrassKind],
    pub reaches: &'a [Reach],
    /// So many times more blades of grass are drawn than the kinds say.
    pub more: f32,
    pub crops: f32,
}

/// What is sown on a square.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sowing {
    id: u64,
    data: SquareData,
    first_job: usize,
    jobs: usize,
    nearest: f32,
}

/// Everything sown in a frame.
#[derive(Clone, Debug, Default, PartialEq)]
struct Plan {
    squares: Vec<Sowing>,
    patches: Vec<PatchData>,
    /// Patch, group of plants in it.
    jobs: Vec<[u32; 2]>,
    looked_at: u32,
    /// The most plants there can be of each list.
    listed: [f32; LISTS],
}

/// The kinds of a square: what of them is the same in all its patches.
struct Mixture {
    share: [f32; MOST_KINDS],
    reach: [Reach; MOST_KINDS],
    crop: [bool; MOST_KINDS],
    /// They are drawn with a head of cards, with an ear or as a bare stalk, or as a blade.
    head: [Head; MOST_KINDS],
    densest: f32,
    tallest: f32,
    bound: Reach,
}

impl Mixture {
    fn of(tile: &KeptTile, sorts: &Sorts<'_>) -> Option<Self> {
        let mut mixture = Self {
            share: [0.0; MOST_KINDS],
            reach: [Reach::default(); MOST_KINDS],
            crop: [false; MOST_KINDS],
            head: [Head::None; MOST_KINDS],
            densest: 0.0,
            tallest: 0.0,
            bound: Reach::default(),
        };
        for (slot, &number) in tile.kinds.iter().enumerate().take(MOST_KINDS) {
            let number = usize::from(number);
            let (Some(kind), Some(reach)) = (sorts.kinds.get(number), sorts.reaches.get(number)) else {
                continue;
            };
            if number >= KINDS || !kind.is_drawn(sorts.crops) {
                continue;
            }
            let density = kind.drawn_density(sorts.more);
            mixture.share[slot] = density;
            mixture.reach[slot] = *reach;
            mixture.crop[slot] = kind.is_crop();
            mixture.head[slot] = match kind.plant {
                Plant::Blade => Head::None,
                Plant::Panicle | Plant::Rape => Head::Cards,
                _ => Head::Ear,
            };
            mixture.densest = mixture.densest.max(density);
            mixture.tallest = mixture.tallest.max(kind.tallest());
            let bound = &mut mixture.bound;
            bound.thins = bound.thins.max(reach.thins);
            bound.fades = bound.fades.max(reach.fades);
            bound.ends = bound.ends.max(reach.ends);
        }
        if mixture.densest <= 0.0 {
            return None;
        }
        for share in &mut mixture.share {
            *share /= mixture.densest;
        }
        Some(mixture)
    }

    /// The plants of each kind in a patch drawn at a distance.
    fn plants(&self, most: [f32; MOST_KINDS], side: f32, distance: f32) -> [f32; MOST_KINDS] {
        std::array::from_fn(|slot| {
            let share = if self.share[slot] > 0.0 && distance < self.reach[slot].ends {
                self.reach[slot].share(distance)
            } else {
                0.0
            };
            most[slot] * self.share[slot] * self.densest * side * side * share
        })
    }

    /// The first and the last of the lists the plants of a kind may go to between two distances. The shader has the same.
    fn lists(&self, slot: usize, near: f32, far: f32) -> (usize, usize) {
        let reach = &self.reach[slot];
        let coarse = |distance: f32| distance > reach.thins * FINE;
        match self.head[slot] {
            Head::None => {
                let list = |distance: f32| {
                    if distance > reach.fades * 0.5 {
                        2
                    } else {
                        usize::from(coarse(distance))
                    }
                };
                (list(near), list(far))
            }
            Head::Ear => (3 + usize::from(coarse(near)), 3 + usize::from(coarse(far))),
            Head::Cards => (5 + usize::from(coarse(near)), 5 + usize::from(coarse(far))),
        }
    }

    /// The share of the plants of the kinds in a patch drawn at a distance.
    fn drawn(&self, most: [f32; MOST_KINDS], distance: f32) -> f32 {
        (0..MOST_KINDS)
            .filter(|&slot| most[slot] > 0.0 && self.share[slot] > 0.0 && distance <= self.reach[slot].ends)
            .map(|slot| self.reach[slot].share(distance))
            .fold(0.0, f32::max)
    }
}

/// Directions around the camera plants are counted in, and how many of them a view takes in at most.
const SECTORS: usize = 8;
const IN_VIEW: usize = 3;

/// The distances of the kinds, so that no more plants than `most` are drawn, blades and crops counted apart: where there are too many
/// they thin out nearer to the camera. It goes by what grows all around, so that nothing changes as the camera turns.
pub(super) fn within(cache: &Cache, sorts: &Sorts<'_>, camera: DVec3, most: u32) -> Vec<Reach> {
    let mut around = [[0.0_f32; SECTORS]; 2];
    for tile in cache.tiles.values().filter(|tile| !tile.patches.is_empty()) {
        let Some(mixture) = Mixture::of(tile, sorts) else {
            continue;
        };
        if tile.distance(camera, f64::from(mixture.tallest)) > mixture.bound.ends {
            continue;
        }
        let corner = tile.place(camera);
        let side = (tile.size / tile.patch_count as f64) as f32;
        for (index, patch) in tile.patches.iter().enumerate() {
            let (x, z) = (index % tile.patch_count, index / tile.patch_count);
            let middle = Vec3::new(
                corner.x + (x as f32 + 0.5) * side,
                corner.y + (patch.low + patch.high) * 0.5,
                corner.z + (z as f32 + 0.5) * side,
            );
            let distance = middle.length();
            let turn = middle.x.atan2(middle.z) / std::f32::consts::TAU + 0.5;
            let sector = ((turn * SECTORS as f32) as usize).min(SECTORS - 1);
            for (slot, plants) in mixture.plants(patch.most, side, distance).into_iter().enumerate() {
                around[usize::from(mixture.crop[slot])][sector] += plants;
            }
        }
    }
    let shares = around.map(|sectors| {
        let seen = (0..SECTORS)
            .map(|first| {
                (0..IN_VIEW)
                    .map(|next| sectors[(first + next) % SECTORS])
                    .sum::<f32>()
            })
            .fold(0.0, f32::max);
        (most as f32 / seen.max(1.0)).min(1.0)
    });
    let kinds = sorts.kinds.iter().zip(sorts.reaches);
    kinds
        .map(|(kind, reach)| reach.fewer(shares[usize::from(kind.is_crop())]))
        .collect()
}

/// Finds the patches with grass which are seen from the camera, and how many plants to look at in each: the nearest first, so that
/// the blades in front hide those behind them before those are shaded, and that the farthest go when there are too many.
fn plan<'t>(
    tiles: impl Iterator<Item = (u64, &'t KeptTile)>,
    sorts: &Sorts<'_>,
    camera: DVec3,
    frustum: &Frustum,
) -> Plan {
    let mut plan = Plan::default();
    let mut found: Vec<(f32, u64, SquareData, Vec<(f32, PatchData)>)> = Vec::new();
    for (id, tile) in tiles {
        if tile.patches.is_empty() {
            continue;
        }
        let Some(mixture) = Mixture::of(tile, sorts) else {
            continue;
        };
        let above = mixture.tallest + 0.5;
        if tile.distance(camera, f64::from(above)) > mixture.bound.ends {
            continue;
        }
        let corner = tile.place(camera);
        let side = tile.size / tile.patch_count as f64;
        // the number of a patch in the world is the seed of its plants
        let first = (tile.corner / side + 0.5).floor();
        let mut patches: Vec<(f32, PatchData)> = Vec::new();
        for (index, patch) in tile.patches.iter().enumerate() {
            let fill: f32 = (0..MOST_KINDS)
                .map(|slot| patch.most[slot] * mixture.share[slot])
                .sum();
            let fill = fill.min(1.0);
            if fill <= 0.0 {
                continue;
            }
            let (x, z) = (index % tile.patch_count, index / tile.patch_count);
            let side = side as f32;
            let at = Vec2::new(x as f32, z as f32) * side;
            let low = Vec3::new(corner.x + at.x, corner.y + patch.low, corner.z + at.y);
            let high = Vec3::new(low.x + side, corner.y + patch.high + above, low.z + side);
            let distance = Vec3::ZERO.clamp(low, high).length();
            let share = mixture.drawn(patch.most, distance);
            if share <= 0.0 || !frustum.sees((low + high) * 0.5, (high - low).length() * 0.5) {
                continue;
            }
            let full = side * side * mixture.densest * fill;
            let count = ((full * share).ceil() as u32).min(MOST_IN_PATCH);
            if count == 0 {
                continue;
            }
            let far = distance + (high - low).length();
            for (slot, plants) in mixture.plants(patch.most, side, distance).into_iter().enumerate() {
                if plants > 0.0 {
                    let (first, last) = mixture.lists(slot, distance, far);
                    for list in &mut plan.listed[first..=last] {
                        *list += plants;
                    }
                }
            }
            patches.push((
                distance,
                PatchData {
                    corner: at,
                    side,
                    full: full.max(1.0),
                    fill,
                    number: [first.x as i32 + x as i32, first.y as i32 + z as i32],
                    count,
                },
            ));
        }
        if patches.is_empty() {
            continue;
        }
        patches.sort_by(|a, b| a.0.total_cmp(&b.0));
        let kinds: [u32; MOST_KINDS] = std::array::from_fn(|slot| {
            tile.kinds
                .get(slot)
                .map_or(0, |&kind| u32::from(kind).min(KINDS as u32 - 1))
        });
        let bound = mixture.bound;
        let data = SquareData {
            corner,
            sides: Vec4::new(tile.cells as f32, tile.sides[2] as f32, tile.sides[1] as f32, 0.0),
            kinds,
            share: Vec4::from_array(mixture.share),
            bound: Vec4::new(bound.thins, bound.fades, bound.ends, 0.0),
            world: Vec4::new(
                tile.corner.x.rem_euclid(4096.0) as f32,
                tile.corner.y.rem_euclid(4096.0) as f32,
                0.0,
                0.0,
            ),
        };
        found.push((patches[0].0, id, data, patches));
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    for (nearest, id, mut data, patches) in found {
        let first_job = plan.jobs.len();
        for (_, patch) in patches {
            let groups = patch.count.div_ceil(JOB);
            let jobs = plan.jobs.len() - first_job;
            if plan.looked_at + patch.count > MOST_LOOKED_AT || jobs + groups as usize > MOST_GROUPS {
                break;
            }
            plan.looked_at += patch.count;
            let number = plan.patches.len() as u32;
            plan.patches.push(patch);
            plan.jobs.extend((0..groups).map(|group| [number, group]));
        }
        let jobs = plan.jobs.len() - first_job;
        if jobs > 0 {
            data.sides.w = first_job as f32;
            plan.squares.push(Sowing {
                id,
                data,
                first_job,
                jobs,
                nearest,
            });
        }
    }
    plan
}

/// The indices of all lists one after another, with the first and the number of each.
fn indices() -> (Vec<u32>, [(u32, u32); LISTS]) {
    let mut indices: Vec<u32> = Vec::new();
    let ranges = MADE.map(|(segments, head)| {
        let first = indices.len() as u32;
        let mut strip = |from: u32, corners: u32| {
            for corner in from..from + corners - 2 {
                indices.extend([corner, corner + 1, corner + 2]);
            }
        };
        let stalk = 2 * (segments + 1);
        match head {
            Head::None => strip(0, 2 * segments + 1),
            Head::Ear => {
                strip(0, stalk);
                strip(stalk, 2 * segments + 3);
            }
            Head::Cards => {
                strip(0, stalk);
                for card in 0..segments + 2 {
                    strip(stalk + 4 * card, 4);
                }
            }
        }
        (first, indices.len() as u32 - first)
    });
    (indices, ranges)
}

/// The first record of each list and how many there is room for, in a buffer for so many plants.
fn rooms(plants: u32, listed: &[f32; LISTS]) -> [[u32; 2]; LISTS] {
    const SPARE: u32 = 64;
    // the numbers are by the densest places, so there is always some left
    let wanted: f32 = listed.iter().sum::<f32>().max(1.0);
    let share = ((plants - SPARE * LISTS as u32) as f32 / wanted).min(1.0);
    let mut first = 0;
    listed.map(|plants| {
        let room = [
            first,
            (plants * share) as u32 + if plants > 0.0 { SPARE } else { 0 },
        ];
        first += room[1];
        room
    })
}

#[derive(Debug)]
struct Pipelines {
    sow: wgpu::ComputePipeline,
    count: wgpu::ComputePipeline,
    seen: wgpu::RenderPipeline,
    casts: wgpu::RenderPipeline,
    early: Option<wgpu::RenderPipeline>,
}

/// What depends on how many plants there is room for.
#[derive(Debug)]
struct Lists {
    plants: u32,
    rooms: [[u32; 2]; LISTS],
    buffer: wgpu::Buffer,
}

/// Draws the grass.
#[derive(Debug)]
pub(super) struct Meadow {
    frame_layout: wgpu::BindGroupLayout,
    square_layout: wgpu::BindGroupLayout,
    of_sowing: wgpu::PipelineLayout,
    of_scene: wgpu::PipelineLayout,
    of_casts: wgpu::PipelineLayout,
    shape: Shape,
    pipelines: Option<Pipelines>,
    lists: Option<Lists>,
    numbers: wgpu::Buffer,
    own_group: wgpu::BindGroup,
    squares: Growing,
    patches: Growing,
    jobs: Growing,
    draws: wgpu::Buffer,
    indices: wgpu::Buffer,
    ranges: [(u32, u32); LISTS],
    sampler: wgpu::Sampler,
    grey: wgpu::TextureView,
    no_press: wgpu::TextureView,
    generation: u32,
    /// There is something to draw in this frame.
    sown: bool,
}

fn storage(binding: u32, read_only: bool, bytes: usize) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: wgpu::BufferSize::new(bytes as u64),
        },
        count: None,
    }
}

fn read(binding: u32, sample_type: wgpu::TextureSampleType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        visibility: wgpu::ShaderStages::COMPUTE,
        ..crate::layouts::picture_entry(binding, sample_type)
    }
}

fn number(binding: u32, moving: bool, bytes: usize) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        visibility: wgpu::ShaderStages::COMPUTE,
        ..uniform_entry(binding, moving, bytes)
    }
}

/// What the sowing takes of the frame.
#[derive(Clone, Copy, Debug)]
pub(super) struct Weather<'a> {
    pub wind: &'a Wind,
    pub season: Season,
    pub press: Option<&'a Press>,
}

impl Meadow {
    pub fn new(setup: &Setup<'_>) -> Self {
        let gpu = setup.gpu;
        let device = &gpu.device;
        let layout = |label, entries: &[_]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
        };
        let frame_layout = layout(
            "sowing",
            &[
                number(0, false, size_of::<FrameNumbers>()),
                storage(1, true, size_of::<PatchData>()),
                storage(2, true, size_of::<[u32; 2]>()),
                storage(3, false, PLANT as usize),
                storage(4, false, size_of::<DrawData>()),
                read(5, SMOOTH),
                read(6, SMOOTH),
            ],
        );
        let sampler = wgpu::BindGroupLayoutEntry {
            visibility: wgpu::ShaderStages::COMPUTE,
            ..crate::layouts::sampler_entry(4, wgpu::SamplerBindingType::Filtering)
        };
        let square_layout = layout(
            "square of grass",
            &[
                number(0, true, size_of::<SquareData>()),
                read(1, EXACT),
                read(2, SMOOTH),
                read(3, SMOOTH),
                sampler,
                read(5, SMOOTH),
                read(6, SMOOTH),
                read(7, SMOOTH),
                read(8, SMOOTH),
            ],
        );
        let own_layout = layout("blades", &[uniform_entry(0, false, size_of::<FrameNumbers>())]);
        let numbers = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("grass"),
            size: size_of::<FrameNumbers>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let own_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blades"),
            layout: &own_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: numbers.as_entire_binding(),
            }],
        });
        let (all, ranges) = indices();
        let storage = wgpu::BufferUsages::STORAGE;
        Self {
            of_sowing: device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("sowing"),
                bind_group_layouts: &[Some(&frame_layout), Some(&square_layout)],
                immediate_size: 0,
            }),
            of_scene: setup.layouts.scene(gpu, "blades", Some(&own_layout), false),
            of_casts: setup
                .layouts
                .scene(gpu, "shadows of blades", Some(&own_layout), true),
            frame_layout,
            square_layout,
            shape: setup.shape,
            pipelines: None,
            lists: None,
            numbers,
            own_group,
            squares: Growing::new(gpu, "squares of grass", wgpu::BufferUsages::UNIFORM),
            patches: Growing::new(gpu, "patches of grass", storage),
            jobs: Growing::new(gpu, "groups of plants", storage),
            draws: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("draws of plants"),
                size: (LISTS * size_of::<DrawData>()) as u64,
                usage: storage | wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("plants"),
                contents: bytemuck::cast_slice(&all),
                usage: wgpu::BufferUsages::INDEX,
            }),
            ranges,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("grass"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..wgpu::SamplerDescriptor::default()
            }),
            grey: texel(gpu, wgpu::TextureFormat::Rgba8UnormSrgb, &[90, 104, 58, 255]),
            no_press: texel(gpu, wgpu::TextureFormat::Rgba16Float, &[0; 8]),
            generation: 0,
            sown: false,
        }
    }

    /// Other settings, or another shape of the passes.
    pub fn set(&mut self, setup: &Setup<'_>) {
        if self.shape != setup.shape {
            self.shape = setup.shape;
            self.pipelines = None;
        }
    }

    fn make_pipelines(&self, gpu: &Gpu) -> Pipelines {
        let device = &gpu.device;
        let sowing = module(gpu, &SOW);
        let program = module(gpu, &BLADES);
        let compute = |name| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(name),
                layout: Some(&self.of_sowing),
                module: &sowing,
                entry_point: Some(name),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            })
        };
        let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Uint32x4, 2 => Uint32x4];
        let buffers = [per_instance(PLANT as usize, &attributes)];
        let name = self.shape.entry("fs_blade");
        let only_deep = |shadows: bool| {
            deep(
                device,
                &Deep {
                    label: "depth of the grass",
                    layout: if shadows { &self.of_casts } else { &self.of_scene },
                    module: &program,
                    vertex: if shadows { "vs_blade_cast" } else { "vs_blade" },
                    fragment: None,
                    buffers: &buffers,
                    samples: if shadows { 1 } else { self.shape.samples },
                    cull: false,
                    shadows,
                    switches: self.shape.switches,
                },
            )
        };
        Pipelines {
            sow: compute("sow"),
            count: compute("count"),
            seen: make(
                device,
                self.shape,
                &Kind {
                    vertex: "vs_blade",
                    fragment: &name,
                    buffers: &buffers,
                    cull: false,
                    ..Kind::opaque("grass", &self.of_scene, &program)
                },
            ),
            casts: only_deep(true),
            early: self.shape.early_depth.then(|| only_deep(false)),
        }
    }

    /// Sows the grass of the frame.
    pub fn sow(
        &mut self,
        work: &mut Work<'_, '_>,
        cache: &mut Cache,
        sorts: &Sorts<'_>,
        weather: &Weather<'_>,
    ) {
        self.sown = false;
        let look = work.scene.look;
        let (gpu, camera) = (look.gpu, look.camera.position);
        let frustum = look.view.frustum();
        let tiles = cache.tiles.iter().map(|(&id, tile)| (id, tile));
        let plan = plan(tiles, sorts, camera, &frustum);
        if plan.jobs.is_empty() {
            return;
        }
        if self.pipelines.is_none() {
            self.pipelines = Some(self.make_pipelines(gpu));
        }
        let settings = &look.settings.nature;
        let crops = sorts.kinds.iter().any(GrassKind::is_crop);
        // half as many again as there may be, for the lists are not known exactly
        let plants = settings.grass_blades / 2 * if crops { 6 } else { 3 };
        let lists = match self.lists.take() {
            Some(lists) if lists.plants == plants => lists,
            _ => Lists {
                plants,
                rooms: [[0; 2]; LISTS],
                buffer: gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("plants"),
                    size: u64::from(plants) * PLANT,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::VERTEX,
                    mapped_at_creation: false,
                }),
            },
        };
        let lists = Lists {
            rooms: rooms(plants, &plan.listed),
            ..lists
        };
        let numbers = frame_numbers(work.scene, sorts, weather, &lists.rooms);
        gpu.queue
            .write_buffer(&self.numbers, 0, bytemuck::bytes_of(&numbers));
        let draws: Vec<DrawData> = self
            .ranges
            .iter()
            .map(|&(first_index, index_count)| DrawData {
                index_count,
                first_index,
                ..DrawData::default()
            })
            .collect();
        gpu.queue
            .write_buffer(&self.draws, 0, bytemuck::cast_slice(&draws));
        let squares: Vec<[u8; SLOT]> = plan
            .squares
            .iter()
            .map(|square| {
                let mut slot = [0; SLOT];
                slot[..size_of::<SquareData>()].copy_from_slice(bytemuck::bytes_of(&square.data));
                slot
            })
            .collect();
        let room = self.squares.buffer.size();
        self.squares.write(gpu, &squares);
        if room != self.squares.buffer.size() {
            // it is another buffer now
            self.generation += 1;
        }
        self.bind_squares(gpu, cache, sorts, work.scene.resources(), &plan);
        self.patches.write(gpu, &plan.patches);
        self.jobs.write(gpu, &plan.jobs);

        let maps = weather.press.map(Press::maps);
        let [now, last] = [0, 1].map(|index| maps.map_or(&self.no_press, |maps| maps[index]));
        fn whole(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry {
                binding,
                resource: buffer.as_entire_binding(),
            }
        }
        let frame_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sowing"),
            layout: &self.frame_layout,
            entries: &[
                whole(0, &self.numbers),
                whole(1, &self.patches.buffer),
                whole(2, &self.jobs.buffer),
                whole(3, &lists.buffer),
                whole(4, &self.draws),
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(now),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(last),
                },
            ],
        });
        self.lists = Some(lists);
        let Some(pipelines) = &self.pipelines else { return };
        let mut pass = work.encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("sow"),
            ..wgpu::ComputePassDescriptor::default()
        });
        pass.set_pipeline(&pipelines.sow);
        pass.set_bind_group(0, &frame_group, &[]);
        for (index, square) in plan.squares.iter().enumerate() {
            let group = cache
                .tiles
                .get(&square.id)
                .and_then(|tile| tile.grass_group.as_ref());
            if let Some((_, group)) = group {
                pass.set_bind_group(1, group, &[(index * SLOT) as u32]);
                pass.dispatch_workgroups(square.jobs as u32, 1, 1);
                self.sown = true;
            }
        }
        if self.sown {
            // the group of the last square stays: the program doesn't look at it
            pass.set_pipeline(&pipelines.count);
            pass.dispatch_workgroups(1, 1, 1);
        }
    }

    /// Makes the groups of the squares, again where a texture of the ground has changed.
    fn bind_squares(
        &self,
        gpu: &Gpu,
        cache: &mut Cache,
        sorts: &Sorts<'_>,
        resources: &Resources,
        plan: &Plan,
    ) {
        for square in &plan.squares {
            let Some(tile) = cache.tiles.get_mut(&square.id) else {
                continue;
            };
            let ground = |slot: usize| {
                let kind = sorts.kinds.get(usize::from(*tile.kinds.get(slot)?))?;
                let desc = &resources.materials.get(kind.ground?.index())?.desc;
                let texture = resources.textures.get(desc.textures[Role::Diffuse as usize]?)?;
                Some((texture.generation + 1, texture.view()?))
            };
            let grounds: [_; MOST_KINDS] = std::array::from_fn(ground);
            let mut stamp = [self.generation; MOST_KINDS + 1];
            for (stamp, ground) in stamp.iter_mut().zip(&grounds) {
                *stamp = ground.map_or(0, |(generation, _)| generation);
            }
            if tile.grass_group.as_ref().is_some_and(|(made, _)| *made == stamp) {
                continue;
            }
            let picture = |binding, view| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            };
            let mut entries = vec![
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.squares.buffer,
                        offset: 0,
                        size: wgpu::BufferSize::new(size_of::<SquareData>() as u64),
                    }),
                },
                picture(1, &tile.views.heights),
                picture(2, &tile.views.density),
                picture(3, &tile.views.holes),
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ];
            let views = grounds.iter().zip(5..);
            entries.extend(
                views.map(|(ground, binding)| picture(binding, ground.map_or(&self.grey, |it| it.1))),
            );
            let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("square of grass"),
                layout: &self.square_layout,
                entries: &entries,
            });
            tile.grass_group = Some((stamp, group));
        }
    }

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>, pipeline: &wgpu::RenderPipeline, lists: &[usize]) {
        let Some(kept) = self.lists.as_ref().filter(|_| self.sown) else {
            return;
        };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(OWN, &self.own_group, &[]);
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        for &list in lists {
            let [first, room] = kept.rooms[list].map(u64::from);
            if room == 0 {
                continue;
            }
            pass.set_vertex_buffer(0, kept.buffer.slice(first * PLANT..(first + room) * PLANT));
            pass.draw_indexed_indirect(&self.draws, (list * size_of::<DrawData>()) as u64);
        }
    }

    /// Draws all of it, the finest and so the nearest first.
    pub fn opaque(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(pipelines) = &self.pipelines {
            self.draw(pass, &pipelines.seen, &[0, 3, 5, 1, 4, 6, 2]);
        }
    }

    /// The same into the early depth.
    pub fn depth(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(early) = self
            .pipelines
            .as_ref()
            .and_then(|pipelines| pipelines.early.as_ref())
        {
            self.draw(pass, early, &[0, 3, 5, 1, 4, 6, 2]);
        }
    }

    /// Draws what stands near the camera into a map of the shadows of the sun, if that map is fine enough for blades.
    pub fn cast(&self, scene: &Scene<'_>, view: usize, pass: &mut wgpu::RenderPass<'_>) {
        let data = scene.data;
        let texel = data.cascade_texel.to_array();
        let fine = texel.get(view).is_some_and(|texel| *texel > 0.0 && *texel < 0.05);
        if let Some(pipelines) = self.pipelines.as_ref().filter(|_| fine)
            && volume(&data.cascades[view]).sees(Vec3::ZERO, 30.0)
        {
            self.draw(pass, &pipelines.casts, &[0, 3, 5]);
        }
    }

    /// What is only there while there is grass.
    pub fn rest(&mut self) {
        self.sown = false;
        self.lists = None;
    }
}

fn texel(gpu: &Gpu, format: wgpu::TextureFormat, bytes: &[u8]) -> wgpu::TextureView {
    gpu.device
        .create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some("grass"),
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                ..TEXTURE
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytes,
        )
        .create_view(&wgpu::TextureViewDescriptor::default())
}

/// The planes of what is seen: the sides, and the near one.
fn planes(clip: &Mat4) -> [Vec4; 5] {
    let rows = clip.transpose();
    [rows.x_axis, -rows.x_axis, rows.y_axis, -rows.y_axis, -rows.z_axis].map(|side| {
        let plane = rows.w_axis + side;
        plane / plane.xyz().length().max(1e-12)
    })
}

fn frame_numbers(
    scene: &Scene<'_>,
    sorts: &Sorts<'_>,
    weather: &Weather<'_>,
    rooms: &[[u32; 2]; LISTS],
) -> FrameNumbers {
    let (data, look) = (scene.data, scene.look);
    let wind = weather.wind;
    let mut kinds = [KindData::default(); KINDS];
    for ((data, kind), reach) in kinds.iter_mut().zip(sorts.kinds).zip(sorts.reaches) {
        *data = KindData::new(kind, *reach);
    }
    let mut lists = [[0; 4]; 8];
    for (list, room) in lists.iter_mut().zip(rooms) {
        *list = [room[0], room[1], 0, 0];
    }
    let nowhere = [Vec4::ZERO; 2];
    let [pressed, last_pressed] = weather
        .press
        .map_or(nowhere, |press| press.places(look.camera.position));
    let season = weather.season;
    FrameNumbers {
        planes: planes(&look.view.clip),
        wind: wind.of_grass().extend(data.weather.w),
        carried: wind.carried(),
        time: Vec4::new(wind.seconds(), wind.last_seconds(), data.weather.z, 0.0),
        season: Vec4::new(season.dry, season.fresh, season.grown, 0.0),
        pressed,
        last_pressed,
        camera: Vec4::new(data.anchor.x, look.camera.position.y as f32, data.anchor.z, 0.0),
        lists,
        kinds,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::struct_size;
    use super::*;
    use glam::DVec2;

    #[test]
    fn the_numbers_are_those_of_the_shaders() {
        assert_eq!(struct_size(&SOW, "Growing"), size_of::<FrameNumbers>());
        assert_eq!(struct_size(&BLADES, "Growing"), size_of::<FrameNumbers>());
        assert_eq!(struct_size(&SOW, "Square"), size_of::<SquareData>());
        assert_eq!(struct_size(&SOW, "Patch"), size_of::<PatchData>());
        assert_eq!(struct_size(&SOW, "Plant"), PLANT as usize);
        assert_eq!(struct_size(&SOW, "Draw"), size_of::<DrawData>());
        assert!(size_of::<SquareData>() <= SLOT);
    }

    #[test]
    fn plants_are_drawn_with_all_their_corners() {
        let (indices, ranges) = indices();
        let corners = |list: usize| {
            let (first, count) = ranges[list];
            let own = &indices[first as usize..(first + count) as usize];
            own.iter().max().map(|last| last + 1)
        };
        assert_eq!([0, 1, 2].map(corners), [Some(7), Some(5), Some(3)]);
        // the stalk, the ear in pairs, a pair for the awns, and the tip; or five cards of four corners
        assert_eq!([3, 5].map(corners), [Some(8 + 9), Some(8 + 20)]);
        assert_eq!(
            ranges.iter().map(|range| range.1).sum::<u32>() as usize,
            indices.len()
        );
    }

    #[test]
    fn the_lists_have_room_beside_each_other() {
        let wanted = [1000.0, 5000.0, 20_000.0, 0.0, 400.0, 0.0, 0.0];
        for (plants, whole) in [(100_000, true), (10_000, false)] {
            let rooms = rooms(plants, &wanted);
            for pair in rooms.windows(2) {
                assert_eq!(pair[0][0] + pair[0][1], pair[1][0]);
            }
            let last = rooms[LISTS - 1];
            assert!(last[0] + last[1] <= plants);
            assert_eq!(rooms[2][1] >= 20_000, whole);
            assert_eq!(rooms[3][1], 0);
        }
    }

    /// Everything.
    fn all() -> Frustum {
        Frustum::of(&Mat4::from_cols(Vec4::ZERO, Vec4::ZERO, Vec4::ZERO, Vec4::W))
    }

    #[test]
    fn plants_are_sown_near_the_camera() {
        let Ok(gpu) = Gpu::headless(&crate::GpuOptions::default()) else {
            return;
        };
        let ground = super::super::Ground::new(256.0, 4, &[5.0; 25], &|_, _| None)
            .and_then(|ground| ground.grown(vec![0], 3, &[255; 9]))
            .expect("sound grass");
        let tile = super::super::GroundTile {
            id: 1,
            version: 1,
            corner: DVec2::new(-128.0, -128.0),
            size: 256.0,
            ground: std::sync::Arc::new(ground),
        };
        let mut cache = Cache::default();
        cache.update(&gpu, &[tile], DVec3::ZERO, 1, true);
        let kinds = [GrassKind::default()];
        let reaches = [Reach::of_grass(30.0, 40.0)];
        let sorts = |more| Sorts {
            kinds: &kinds,
            reaches: &reaches,
            more,
            crops: 1.0,
        };
        let from = |height: f64, more: f32, frustum: &Frustum| {
            let camera = DVec3::new(0.0, height, 0.0);
            plan(
                cache.tiles.iter().map(|(id, tile)| (*id, tile)),
                &sorts(more),
                camera,
                frustum,
            )
        };
        let near = from(6.0, 1.0, &all());
        // 90 plants on a square metre, thinned out from 6 m on: some 65 000 up to 40 m, and what the patches have too much
        assert!((65_000..130_000).contains(&near.looked_at), "{}", near.looked_at);
        assert_eq!(near.squares.len(), 1);
        let sown: u32 = near.patches.iter().map(|patch| patch.count).sum();
        assert_eq!(sown, near.looked_at);
        assert_eq!(
            near.jobs.len() as u32,
            near.patches
                .iter()
                .map(|patch| patch.count.div_ceil(64))
                .sum::<u32>()
        );
        let twice = from(6.0, 2.0, &all()).looked_at as f32 / near.looked_at as f32;
        assert!((1.95..2.05).contains(&twice), "{twice}");
        assert_eq!(
            from(100.0, 1.0, &all()),
            Plan::default(),
            "from high above there is none"
        );
        // half of it is behind the camera
        let ahead = crate::camera::View::new(&crate::Camera::default(), 1.0, Vec2::ZERO).frustum();
        assert!(from(6.0, 1.0, &ahead).looked_at < near.looked_at / 2);
        // never more than the card is given at a time
        let most = from(6.0, 44.0, &all());
        assert!(
            most.looked_at <= MOST_LOOKED_AT && most.squares.iter().all(|square| square.jobs <= MOST_GROUPS)
        );
    }
}
