// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/grassfield.cpp, rendering/vulkan14/vulkan14grass.cpp
//! Grass and crops made of blades and stalks around the camera.
//!
//! The processor finds the patches of ground near the camera with grass on them and says how many plants to look at in each. The card
//! works out each plant once a frame (`sow.wgsl`), leaves out those not seen, and draws the rest from lists by how finely they
//! are made (`blade.wgsl`).

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4, Vec4Swizzles};
use wgpu::util::DeviceExt;

use super::cache::Cache;
use super::kinds::{GrassKind, KindData, Season};
use super::press::Press;
use super::relief::volume;
use super::sowing::{KINDS, LISTS, PatchData, Plan, Sorts, SquareData, indices, plan, rooms};
use super::tiles::MOST_KINDS;
use super::wind::Wind;
use crate::buffers::Growing;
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

/// Bytes of a plant in a list.
const PLANT: u64 = 48;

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

/// Bytes from the numbers of a square to those of the next.
const SLOT: usize = 256;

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
                    lines: false,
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
}
