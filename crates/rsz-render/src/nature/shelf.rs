// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/terrainmaterials.cpp,
// rendering/vulkan14/vulkan14terrain.cpp in what they do, written anew
//! Textures of many materials side by side in arrays, for surfaces which take several materials at a time.
//!
//! The textures of materials come in any size and format, so they are drawn into the layers, whenever they have changed: they arrive
//! smallest levels first.

use wgpu::util::DeviceExt;

use crate::gpu::Gpu;
use crate::ids::MaterialId;
use crate::material::{Features, MaterialDesc, Role};
use crate::pipelines::{module, whole};
use crate::resources::Resources;
use crate::shaders::{Base, Program, wgsl};
use crate::targets::{TEXTURE, colour_attachment};

pub(super) const COPY: Program = Program::new("copy into layers", Base::None, &[wgsl!("nature/copy")]);

/// A picture of a material in an array.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sheet {
    pub role: Role,
    /// What is there without a texture.
    pub otherwise: [f32; 4],
    /// Colours are kept as their roots, in an array which has other pictures too.
    pub root: bool,
    /// Blue and alpha are the roughness and the occlusion of a material with [`Features::PBR`], from its [`Role::Gloss`]; 1 and 1 of the
    /// others.
    pub surface: bool,
}

/// An array: so many pictures of each material one after another.
#[derive(Clone, Copy, Debug)]
pub(super) struct Kind {
    pub format: wgpu::TextureFormat,
    /// Texels along a side against those of the shelf: 1, 2 for a half, 4 for a quarter.
    pub smaller: u32,
    pub sheets: &'static [Sheet],
}

/// Layers copied in a frame at most: a texture comes in ten steps, and a hundred of them come at a time when a scenery is loaded.
const COPIES: usize = 6;

#[derive(Debug)]
struct Entry {
    material: MaterialId,
    /// The textures it was copied from, by their sheets; `None`: not yet.
    copied: Option<Vec<u32>>,
}

/// The arrays.
#[derive(Debug)]
pub(super) struct Shelf {
    kinds: &'static [Kind],
    side: u32,
    most: usize,
    entries: Vec<Entry>,
    /// Materials there is room for.
    room: usize,
    arrays: Vec<wgpu::Texture>,
    /// The arrays to read.
    pub views: Vec<wgpu::TextureView>,
    /// Changes with the arrays.
    pub generation: u32,
    layout: wgpu::BindGroupLayout,
    pipelines: Vec<wgpu::RenderPipeline>,
    sampler: wgpu::Sampler,
    white: wgpu::TextureView,
}

impl Shelf {
    /// `side` texels along a side of the largest pictures; for `most` materials.
    pub fn new(gpu: &Gpu, kinds: &'static [Kind], side: u32, most: usize) -> Self {
        let device = &gpu.device;
        let visibility = wgpu::ShaderStages::FRAGMENT;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("copy into layers"),
            entries: &[
                crate::layouts::picture_entry(0, crate::layouts::SMOOTH),
                crate::layouts::sampler_entry(1, wgpu::SamplerBindingType::Filtering),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(size_of::<[f32; 8]>() as u64),
                    },
                    count: None,
                },
                crate::layouts::picture_entry(3, crate::layouts::SMOOTH),
            ],
        });
        let of_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("copy into layers"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let program = module(gpu, &COPY);
        let pipelines = kinds
            .iter()
            .map(|kind| {
                whole(
                    device,
                    &of_layout,
                    &program,
                    ("vs_copy", "fs_copy"),
                    &[Some(kind.format.into())],
                    &[],
                    false,
                )
            })
            .collect();
        let sheets = kinds.iter().map(|kind| kind.sheets.len()).max().unwrap_or(1);
        let layers = device.limits().max_texture_array_layers as usize / sheets.max(1);
        let mut shelf = Self {
            kinds,
            side: side
                .clamp(16, device.limits().max_texture_dimension_2d)
                .next_power_of_two(),
            most: most.min(layers).max(1),
            entries: Vec::new(),
            room: 0,
            arrays: Vec::new(),
            views: Vec::new(),
            generation: 0,
            layout,
            pipelines,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("copy into layers"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..wgpu::SamplerDescriptor::default()
            }),
            white: device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("no picture"),
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    ..TEXTURE
                })
                .create_view(&wgpu::TextureViewDescriptor::default()),
        };
        shelf.enlarge(gpu, 4);
        shelf
    }

    /// Texels along a side it was made with.
    pub fn side(&self) -> u32 {
        self.side
    }

    /// The place of a material: its first layer in an array is so many times the number of its sheets. When there is no room for
    /// another one it gets the first.
    pub fn place(&mut self, gpu: &Gpu, material: MaterialId) -> usize {
        if let Some(found) = self.entries.iter().position(|entry| entry.material == material) {
            return found;
        }
        if self.entries.len() >= self.most {
            return 0;
        }
        self.entries.push(Entry {
            material,
            copied: None,
        });
        if self.entries.len() > self.room {
            self.enlarge(gpu, (self.room * 2).min(self.most).max(self.entries.len()));
        }
        self.entries.len() - 1
    }

    fn enlarge(&mut self, gpu: &Gpu, room: usize) {
        self.room = room;
        self.arrays = self
            .kinds
            .iter()
            .map(|kind| {
                let side = (self.side / kind.smaller).max(1);
                gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("layers"),
                    size: wgpu::Extent3d {
                        width: side,
                        height: side,
                        depth_or_array_layers: (room * kind.sheets.len()) as u32,
                    },
                    mip_level_count: side.ilog2() + 1,
                    format: kind.format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
                    ..TEXTURE
                })
            })
            .collect();
        self.views = self
            .arrays
            .iter()
            .map(|array| {
                array.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2Array),
                    ..wgpu::TextureViewDescriptor::default()
                })
            })
            .collect();
        self.generation += 1;
        for entry in &mut self.entries {
            entry.copied = None;
        }
    }

    /// Copies what has changed. Returns how many materials were copied.
    pub fn update(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        resources: &Resources,
        at_once: bool,
    ) -> usize {
        let mut copies = 0;
        for index in 0..self.entries.len() {
            if copies == COPIES && !at_once {
                break;
            }
            let entry = &self.entries[index];
            let desc = resources
                .materials
                .get(entry.material.index())
                .map(|slot| &slot.desc);
            let sources: Vec<Vec<[Option<Found<'_>>; 2]>> = self
                .kinds
                .iter()
                .map(|kind| {
                    let of = |sheet: &Sheet| {
                        let physical = desc.filter(|desc| sheet.surface && desc.features.has(Features::PBR));
                        [
                            desc.and_then(|desc| source(resources, desc, sheet.role)),
                            physical.and_then(|desc| source(resources, desc, Role::Gloss)),
                        ]
                    };
                    kind.sheets.iter().map(of).collect()
                })
                .collect();
            let stamps: Vec<u32> = sources
                .iter()
                .flatten()
                .flatten()
                .map(|source| source.map_or(0, |(generation, _)| generation + 1))
                .collect();
            if entry.copied.as_ref() == Some(&stamps) {
                continue;
            }
            for (number, kind) in self.kinds.iter().enumerate() {
                for (sheet, look) in kind.sheets.iter().enumerate() {
                    let layer = (index * kind.sheets.len() + sheet) as u32;
                    self.draw(
                        gpu,
                        encoder,
                        number,
                        layer,
                        look,
                        sources[number][sheet].map(|found| found.map(|(_, view)| view)),
                    );
                }
            }
            self.entries[index].copied = Some(stamps);
            copies += 1;
        }
        copies
    }

    /// Draws a picture into a layer, and its smaller levels each from the one before.
    fn draw(
        &self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        kind: usize,
        layer: u32,
        sheet: &Sheet,
        [source, surface]: [Option<&wgpu::TextureView>; 2],
    ) {
        let array = &self.arrays[kind];
        let level_view = |level: u32| {
            array.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                base_mip_level: level,
                mip_level_count: Some(1),
                ..wgpu::TextureViewDescriptor::default()
            })
        };
        let mut last: Option<wgpu::TextureView> = None;
        for level in 0..array.mip_level_count() {
            let (from, there, root) = match (&last, source) {
                (Some(last), _) => (last, 1.0, false),
                (None, Some(source)) => (source, 1.0, sheet.root),
                (None, None) => (&self.white, 0.0, false),
            };
            let [r, g, b, a] = sheet.otherwise;
            let root = if root { 1.0 } else { 0.0 };
            let side = (array.width() >> level).max(1) as f32;
            // 1: from its picture, 2: there is none, so it is rough and open; 0: a smaller level has it already
            let of_surface = match (level, sheet.surface, surface) {
                (1.., ..) | (_, false, _) => 0.0,
                (_, _, Some(_)) => 1.0,
                _ => 2.0,
            };
            let numbers: [f32; 8] = [there, root, side, of_surface, r, g, b, a];
            let how = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("copy into layers"),
                contents: bytemuck::cast_slice(&numbers),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("copy into layers"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(from),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: how.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(surface.unwrap_or(&self.white)),
                    },
                ],
            });
            let to = level_view(level);
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("copy into layers"),
                    color_attachments: &[colour_attachment(&to)],
                    ..wgpu::RenderPassDescriptor::default()
                });
                pass.set_pipeline(&self.pipelines[kind]);
                pass.set_bind_group(0, &group, &[]);
                pass.draw(0..3, 0..1);
            }
            last = Some(to);
        }
    }
}

/// A texture with its generation.
type Found<'r> = (u32, &'r wgpu::TextureView);

/// The texture of a material for a role, with its generation, if the material takes one and it is there.
fn source<'r>(resources: &'r Resources, desc: &MaterialDesc, role: Role) -> Option<Found<'r>> {
    let takes = match role {
        Role::Normal => desc.features.has(Features::NORMAL),
        Role::Gloss => desc.features.has(Features::GLOSS) || desc.features.has(Features::PBR),
        _ => true,
    };
    let texture = resources
        .textures
        .get(desc.textures[role as usize].filter(|_| takes)?)?;
    Some((texture.generation, texture.view()?))
}
