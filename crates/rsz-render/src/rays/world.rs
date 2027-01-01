// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/vulkan14/vulkan14raytracing.cpp
//! The things around the camera where they are now, and the group the programs of the surfaces read them from.

use glam::{Mat3, Vec3};

use super::reach::Mirrored;
use super::structures::Structures;
use super::support::TEXTURES;
use super::textures::Textures;
use crate::buffers::Growing;
use crate::effects::Work;
use crate::gpu::Gpu;
use crate::lamps::kernel::storage;
use crate::material::{Features, Role};
use crate::resources::{MaterialSlot, Resources};

/// Things there is room for at first, and the most (`max_instances`).
const FEW: u32 = 64;
const MOST: u32 = 1 << 20;
/// Bytes a thing takes among all of them, about.
const THING: u64 = 192;
/// Towards the sun a ray goes no farther than that, metres.
const SUN_RANGE: f32 = 100.0;
/// Frames between two looks for what is no longer needed.
const SWEEP: u64 = 30;
/// Masks of the things, as in rays/surface.wgsl.
const SOLID: u8 = 1;
const HOLES: u8 = 2;

/// As `RayThing` in rays/surface.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct Thing {
    colour: [f32; 4],
    first: u32,
    texture: u32,
    glow: f32,
    flags: u32,
}

const ENDS_U: u32 = 1;
const ENDS_V: u32 = 2;
const COLOURED: u32 = 4;

/// As `RayNumbers` in rays/surface.wgsl.
type Numbers = [f32; 4];

fn entries() -> [wgpu::BindGroupLayoutEntry; 6] {
    let entry = |binding, ty, count| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty,
        count: std::num::NonZeroU32::new(count),
    };
    let read = |bytes: usize| wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Storage { read_only: true },
        has_dynamic_offset: false,
        min_binding_size: wgpu::BufferSize::new(bytes as u64),
    };
    [
        entry(
            0,
            wgpu::BindingType::AccelerationStructure { vertex_return: false },
            0,
        ),
        entry(1, read(size_of::<Thing>()), 0),
        entry(2, read(size_of::<u32>()), 0),
        entry(3, read(size_of::<Numbers>()), 0),
        entry(
            4,
            wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            0,
        ),
        entry(
            5,
            wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            TEXTURES,
        ),
    ]
}

/// What is there on a device with rays even when they are off: the group has to be bound, and there is nothing in it.
#[derive(Debug)]
pub(crate) struct Base {
    pub layout: wgpu::BindGroupLayout,
    pub nothing: wgpu::BindGroup,
    sampler: wgpu::Sampler,
    white: wgpu::TextureView,
}

impl Base {
    /// `None` for a device without rays.
    pub fn new(gpu: &Gpu, white: &wgpu::TextureView) -> Option<Self> {
        if !gpu.rays().is_there() {
            return None;
        }
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rays"),
            entries: &entries(),
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("rays"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
        // one which was never built can't be bound
        let empty = all_of(gpu, 1);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("nothing for rays"),
        });
        encoder.build_acceleration_structures([], [&empty]);
        gpu.queue.submit([encoder.finish()]);
        let zeros = storage(gpu, "nothing for rays", 64);
        let nothing = group(gpu, (&layout, &sampler), &empty, [&zeros; 3], &[white]);
        Some(Self {
            layout,
            nothing,
            sampler,
            white: white.clone(),
        })
    }
}

fn all_of(gpu: &Gpu, most: u32) -> wgpu::Tlas {
    gpu.device.create_tlas(&wgpu::CreateTlasDescriptor {
        label: Some("things for rays"),
        max_instances: most,
        flags: wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,
        update_mode: wgpu::AccelerationStructureUpdateMode::Build,
    })
}

/// `buffers`: the things, what is known of the triangles, the numbers.
fn group(
    gpu: &Gpu,
    (layout, sampler): (&wgpu::BindGroupLayout, &wgpu::Sampler),
    all: &wgpu::Tlas,
    buffers: [&wgpu::Buffer; 3],
    textures: &[&wgpu::TextureView],
) -> wgpu::BindGroup {
    let [things, known, numbers] = buffers.map(wgpu::Buffer::as_entire_binding);
    let resources = [
        all.as_binding(),
        things,
        known,
        numbers,
        wgpu::BindingResource::Sampler(sampler),
        wgpu::BindingResource::TextureViewArray(textures),
    ];
    let entries: Vec<_> = resources
        .into_iter()
        .zip(0..)
        .map(|(resource, binding)| wgpu::BindGroupEntry { binding, resource })
        .collect();
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("rays"),
        layout,
        entries: &entries,
    })
}

/// Everything rays go through.
#[derive(Debug)]
pub(super) struct World {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    structures: Structures,
    textures: Textures,
    all: wgpu::Tlas,
    room: u32,
    /// So many the card takes.
    most: u32,
    /// Places in `all` with something in them.
    used: usize,
    things: Vec<Thing>,
    sent_things: Growing,
    numbers: wgpu::Buffer,
    sent_numbers: Option<Numbers>,
    group: Option<wgpu::BindGroup>,
}

impl World {
    pub fn new(gpu: &Gpu, base: &Base) -> Self {
        Self {
            layout: base.layout.clone(),
            sampler: base.sampler.clone(),
            structures: Structures::new(gpu),
            textures: Textures::new(base.white.clone()),
            all: all_of(gpu, FEW),
            room: FEW,
            most: MOST.min(gpu.device.limits().max_tlas_instance_count).max(FEW),
            used: 0,
            things: Vec::new(),
            sent_things: Growing::new(gpu, "things for rays", wgpu::BufferUsages::STORAGE),
            numbers: storage(gpu, "numbers for rays", size_of::<Numbers>() as u64),
            sent_numbers: None,
            group: None,
        }
    }

    /// Once it was built.
    pub fn group(&self) -> Option<&wgpu::BindGroup> {
        self.group.as_ref()
    }

    /// Bytes on the card.
    pub fn bytes(&self) -> u64 {
        self.structures.bytes() + u64::from(self.room) * THING + self.sent_things.buffer.size()
    }

    /// Triangles in the structures.
    #[cfg(test)]
    pub fn triangles(&self) -> u64 {
        self.structures.triangles()
    }

    /// Makes all of it for a frame.
    pub fn build(&mut self, work: &mut Work<'_, '_>) {
        let look = work.scene.look;
        let (gpu, resources, frame) = (look.gpu, work.scene.resources(), look.number);
        let lists = work.scene.painter.lists;
        if frame.is_multiple_of(SWEEP) {
            self.structures.sweep(frame);
        }
        self.textures.sweep(resources, frame);
        let plan = self
            .structures
            .plan(gpu, work.encoder, resources, &lists.mirrored, frame);

        let mut renewed = self.make_room(gpu, lists.mirrored.len());
        self.place(resources, &lists.mirrored, frame);
        self.structures
            .build(gpu, work.encoder, resources, &lists.bones, &plan, &self.all);

        let before = self.sent_things.buffer.clone();
        self.sent_things.write(gpu, &self.things);
        renewed |= before != self.sent_things.buffer;
        let settings = look.settings;
        let numbers = [
            1.0,
            settings.rays.range,
            settings.picture.reflection_roughness,
            settings.rays.range.min(SUN_RANGE),
        ];
        if self.sent_numbers != Some(numbers) {
            self.sent_numbers = Some(numbers);
            gpu.queue
                .write_buffer(&self.numbers, 0, bytemuck::cast_slice(&numbers));
        }
        renewed |= self.structures.take_moved();
        renewed |= self.textures.take_changed();
        if renewed || self.group.is_none() {
            self.group = Some(group(
                gpu,
                (&self.layout, &self.sampler),
                &self.all,
                [&self.sent_things.buffer, &self.structures.known, &self.numbers],
                &self.textures.views(),
            ));
        }
    }

    /// Whether all things had to get a larger structure.
    fn make_room(&mut self, gpu: &Gpu, things: usize) -> bool {
        let needed = u32::try_from(things).unwrap_or(self.most).min(self.most);
        if needed <= self.room {
            return false;
        }
        self.room = needed.max(self.room + self.room / 2).min(self.most);
        self.all = all_of(gpu, self.room);
        self.used = 0;
        true
    }

    /// Puts the things into `all`.
    fn place(&mut self, resources: &Resources, things: &[Mirrored], frame: u64) {
        self.things.clear();
        let room = self.room as usize;
        let Some(slots) = self.all.get_mut_slice(0..room) else {
            return;
        };
        for thing in things.iter().take(room) {
            let Some(structure) = self.structures.of(thing) else {
                continue;
            };
            let turned = Mat3::from_cols_array_2d(&thing.now.map(|row| [row[0], row[1], row[2]]));
            let material = resources.materials.get(thing.material.index());
            let Some(material) = material.filter(|_| turned.determinant().abs() > 1e-12) else {
                continue;
            };
            let number = self.things.len();
            let data = of_thing(
                &mut self.textures,
                resources,
                thing,
                material,
                structure.first,
                frame,
            );
            self.things.push(data);
            let (mask, flag) = if thing.holes {
                (HOLES, wgpu::AccelerationStructureInstanceFlags::FORCE_NO_OPAQUE)
            } else {
                (SOLID, wgpu::AccelerationStructureInstanceFlags::FORCE_OPAQUE)
            };
            let rows: [f32; 12] = bytemuck::cast(thing.now);
            slots[number] = Some(wgpu::TlasInstance::new(
                &structure.blas,
                rows,
                number as u32,
                mask,
                0,
                flag,
            ));
        }
        let used = self.things.len();
        for slot in slots.iter_mut().take(self.used).skip(used) {
            *slot = None;
        }
        self.used = used;
    }
}

fn of_thing(
    textures: &mut Textures,
    resources: &Resources,
    thing: &Mirrored,
    material: &MaterialSlot,
    first: u32,
    frame: u64,
) -> Thing {
    let desc = &material.desc;
    let coloured = desc.features.has(Features::CORNER_COLOURS);
    let texture = desc.textures[Role::Diffuse as usize].filter(|_| !coloured);
    let (texture, [u, v]) = texture.map_or((0, [false; 2]), |id| textures.place(resources, id, frame));
    let bit = |on: bool, bit: u32| if on { bit } else { 0 };
    let cut = desc.opacity.unwrap_or(0.5);
    Thing {
        colour: Vec3::from_array(thing.colour).extend(cut).to_array(),
        first,
        texture,
        glow: thing.glow,
        flags: bit(u, ENDS_U) | bit(v, ENDS_V) | bit(coloured, COLOURED),
    }
}
