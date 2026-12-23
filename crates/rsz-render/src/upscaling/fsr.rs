// SPDX-License-Identifier: MIT
// Ported from AMD FidelityFX SDK 1.1.4 (https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK):
// sdk/src/components/fsr3upscaler/ffx_fsr3upscaler.cpp. Copyright (C) 2024 Advanced Micro Devices, Inc.; the licence is in
// src/shaders/upscaling/fsr.wgsl.
//! The upscaler of AMD's FSR 3.1.4, written anew for `wgpu` in WGSL, so that it runs on every card.
//!
//! It is a port and not AMD's library. What differs is told in the README of this folder.

use bytemuck::{Pod, Zeroable};
use glam::Vec2;
use wgpu::BindingResource as R;
use wgpu::util::DeviceExt;

use super::compute::{Bound, Squares};
use super::finish::Finish;
use crate::gpu::Gpu;
use crate::shaders::{Base, Program, wgsl};
use crate::targets::{COLOUR, TEXTURE};
use crate::upscale::{UpscaleInputs, Upscaler, smooth};

pub(super) const PREPARE: Program = Program::new(
    "fsr prepare",
    Base::None,
    &[wgsl!("upscaling/fsr"), wgsl!("upscaling/fsr_prepare")],
);
pub(super) const CHANGE: Program = Program::new(
    "fsr change",
    Base::None,
    &[wgsl!("upscaling/fsr"), wgsl!("upscaling/fsr_change")],
);
pub(super) const REACT: Program = Program::new(
    "fsr react",
    Base::None,
    &[wgsl!("upscaling/fsr"), wgsl!("upscaling/fsr_react")],
);
pub(super) const FLICKER: Program = Program::new(
    "fsr flicker",
    Base::None,
    &[wgsl!("upscaling/fsr"), wgsl!("upscaling/fsr_flicker")],
);
pub(super) const GATHER: Program = Program::new(
    "fsr gather",
    Base::None,
    &[wgsl!("upscaling/fsr"), wgsl!("upscaling/fsr_gather")],
);

/// Every card can write these.
const SHARES: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const NEAREST: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
/// Levels of the changes of the light that are read.
const LEVELS: u32 = 3;
/// The smallest side of a picture which has so many levels.
const LEAST_SIDE: u32 = 1 << (LEVELS - 1);

/// As the shaders have it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Numbers {
    drawn: Vec2,
    shown: Vec2,
    jitter: Vec2,
    last_jitter: Vec2,
    last_drawn: Vec2,
    near: f32,
    age: f32,
    phases: f32,
    /// Fills the last eight bytes.
    unused: f32,
}

/// Pictures of the size of the scene which only this frame reads.
#[derive(Debug)]
struct Sketches {
    size: (u32, u32),
    nearest_depth: wgpu::TextureView,
    depth_before: wgpu::Buffer,
    changes: wgpu::TextureView,
    change_levels: Vec<wgpu::TextureView>,
    trust: wgpu::TextureView,
    flickers: wgpu::TextureView,
}

/// Pictures of the size of the scene which the next frame reads, too. That may be drawn at another size.
#[derive(Debug)]
struct Memory {
    size: (u32, u32),
    /// Movement, distance, brightness.
    known: wgpu::TextureView,
    /// How much has been gathered, thin things.
    gathered: wgpu::TextureView,
    /// The brightness of four frames.
    lumas: wgpu::TextureView,
}

fn written(gpu: &Gpu, label: &str, size: (u32, u32), format: wgpu::TextureFormat) -> wgpu::TextureView {
    written_levels(gpu, label, size, format, 1).0
}

fn written_levels(
    gpu: &Gpu,
    label: &str,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
    levels: u32,
) -> (wgpu::TextureView, Vec<wgpu::TextureView>) {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: levels,
        format,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        ..TEXTURE
    });
    let level = |level| {
        texture.create_view(&wgpu::TextureViewDescriptor {
            base_mip_level: level,
            mip_level_count: Some(1),
            ..wgpu::TextureViewDescriptor::default()
        })
    };
    let each = (0..levels).map(level).collect();
    (texture.create_view(&wgpu::TextureViewDescriptor::default()), each)
}

fn half((width, height): (u32, u32)) -> (u32, u32) {
    ((width / 2).max(LEAST_SIDE), (height / 2).max(LEAST_SIDE))
}

impl Sketches {
    fn new(gpu: &Gpu, size: (u32, u32)) -> Self {
        let (changes, change_levels) = written_levels(gpu, "fsr changes", half(size), COLOUR, LEVELS);
        Self {
            size,
            nearest_depth: written(gpu, "fsr nearest depth", size, NEAREST),
            depth_before: gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("fsr depth before"),
                size: u64::from(size.0) * u64::from(size.1) * 4,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            changes,
            change_levels,
            trust: written(gpu, "fsr trust", size, SHARES),
            flickers: written(gpu, "fsr flickers", size, SHARES),
        }
    }
}

impl Memory {
    fn new(gpu: &Gpu, size: (u32, u32)) -> Self {
        Self {
            size,
            known: written(gpu, "fsr known", size, COLOUR),
            gathered: written(gpu, "fsr gathered", size, SHARES),
            lumas: written(gpu, "fsr brightness", size, COLOUR),
        }
    }
}

/// What is remembered of the last frame.
#[derive(Clone, Copy, Debug)]
struct Last {
    /// Which of the memories it wrote.
    side: usize,
    jitter: Vec2,
    drawn: (u32, u32),
    age: f32,
    phases: f32,
}

/// The upscaler of FSR 3.1. At the full size it is an anti-aliasing.
#[derive(Debug)]
pub struct Fsr {
    prepare: Squares,
    change: Squares,
    react: Squares,
    flicker: Squares,
    gather: Squares,
    finish: Finish,
    sampler: wgpu::Sampler,
    sketches: Option<Sketches>,
    memories: [Option<Memory>; 2],
    /// Light and thin things, of the size of the output.
    histories: Option<[wgpu::TextureView; 2]>,
    shown: (u32, u32),
    last: Option<Last>,
}

impl Fsr {
    /// Whether the programs run on this card. Every card promises enough, but some old drivers give less.
    pub fn fits(gpu: &Gpu) -> bool {
        let limits = gpu.device.limits();
        limits.max_storage_textures_per_shader_stage >= 4
            && limits.max_storage_buffers_per_shader_stage >= 1
            && limits.max_compute_workgroup_size_x >= 8
            && limits.max_compute_invocations_per_workgroup >= 64
    }

    /// With an empty history. `sharpness`: 0 is none, 1 the most.
    pub fn new(gpu: &Gpu, sharpness: f32) -> Self {
        use Bound::{Depth, Exact, Numbers, Sampler, Smooth, Uniform, Written};
        let light = Written(COLOUR);
        let share = Written(SHARES);
        Self {
            prepare: Squares::new(
                gpu,
                &PREPARE,
                "prepare",
                &[
                    Uniform,
                    Exact,
                    Depth,
                    Exact,
                    light,
                    Written(NEAREST),
                    Numbers { writes: true },
                ],
            ),
            change: Squares::new(
                gpu,
                &CHANGE,
                "compare",
                &[Uniform, Exact, Exact, Exact, light, light, light],
            ),
            react: Squares::new(
                gpu,
                &REACT,
                "react",
                &[
                    Uniform,
                    Exact,
                    Exact,
                    Numbers { writes: false },
                    Smooth,
                    Exact,
                    Smooth,
                    Exact,
                    Sampler,
                    share,
                    share,
                ],
            ),
            flicker: Squares::new(
                gpu,
                &FLICKER,
                "flicker",
                &[Uniform, Smooth, Smooth, Smooth, Exact, Sampler, light, share],
            ),
            gather: Squares::new(
                gpu,
                &GATHER,
                "gather",
                &[
                    Uniform, Exact, Exact, Smooth, Exact, Smooth, Smooth, Exact, Exact, Sampler, light,
                ],
            ),
            finish: Finish::new(gpu, sharpness),
            sampler: smooth(&gpu.device),
            sketches: None,
            memories: [None, None],
            histories: None,
            shown: (0, 0),
            last: None,
        }
    }
}

/// How many offsets there are for a pixel of the output to be hit eight times.
pub(super) fn phases(drawn: (u32, u32), shown: (u32, u32), most: u32) -> u32 {
    let ratio = shown.0 as f32 / drawn.0.max(1) as f32;
    ((8.0 * ratio * ratio).ceil() as u32).clamp(8, most)
}

impl Upscaler for Fsr {
    fn jitter_length(&self, drawn: (u32, u32), shown: (u32, u32)) -> u32 {
        phases(drawn, shown, 128)
    }

    fn always(&self) -> bool {
        true
    }

    fn fitting(&self, scale: f32) -> f32 {
        scale.clamp(1.0 / 3.0, 1.0)
    }

    fn set_sharpness(&mut self, gpu: &Gpu, sharpness: f32) {
        self.finish.set(gpu, sharpness);
    }

    fn upscale(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        inputs: &UpscaleInputs<'_>,
        output: &wgpu::TextureView,
    ) {
        if self.shown != inputs.shown {
            self.histories = None;
        }
        self.shown = inputs.shown;
        if inputs.reset || self.histories.is_none() {
            self.last = None;
        }
        let histories = self
            .histories
            .get_or_insert_with(|| [0, 1].map(|_| written(gpu, "fsr history", inputs.shown, COLOUR)));

        let size = inputs.drawn;
        if self
            .sketches
            .as_ref()
            .is_none_or(|sketches| sketches.size != size)
        {
            self.sketches = None;
        }
        let sketches = self.sketches.get_or_insert_with(|| Sketches::new(gpu, size));
        let last = self.last;
        let from = last.map_or(0, |last| last.side);
        let to = 1 - from;
        for (index, memory) in self.memories.iter_mut().enumerate() {
            // the memory of the last frame keeps its size, whatever this one has
            let kept = index == from && last.is_some();
            if memory.as_ref().is_none_or(|memory| !kept && memory.size != size) {
                *memory = Some(Memory::new(gpu, size));
            }
        }
        let (Some(before), Some(now)) = (&self.memories[from], &self.memories[to]) else {
            return;
        };

        let wanted = phases(inputs.drawn, inputs.shown, 128) as f32;
        // after a change of the size the number of the offsets follows slowly
        let phases = last.map_or(wanted, |last| {
            last.phases + (wanted - last.phases).clamp(-1.0, 1.0)
        });
        let age = last.map_or(0.0, |last| (last.age + 1.0).min(1e6));
        let vec = |(x, y): (u32, u32)| Vec2::new(x as f32, y as f32);
        let numbers = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("fsr"),
            contents: bytemuck::bytes_of(&Numbers {
                drawn: vec(size),
                shown: vec(inputs.shown),
                jitter: inputs.jitter,
                last_jitter: last.map_or(inputs.jitter, |last| last.jitter),
                last_drawn: last.map_or(vec(size), |last| vec(last.drawn)),
                near: inputs.near,
                age,
                phases,
                unused: 0.0,
            }),
            usage: wgpu::BufferUsages::UNIFORM,
        });

        encoder.clear_buffer(&sketches.depth_before, 0, None);
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("fsr"),
                ..wgpu::ComputePassDescriptor::default()
            });
            let numbers = numbers.as_entire_binding();
            let depth_before = sketches.depth_before.as_entire_binding();
            let sampler = R::Sampler(&self.sampler);
            let [level0, level1, level2] =
                [0, 1, 2].map(|level| R::TextureView(&sketches.change_levels[level]));
            self.prepare.run(
                gpu,
                &mut pass,
                size,
                &[
                    numbers.clone(),
                    R::TextureView(inputs.colour),
                    R::TextureView(inputs.depth),
                    R::TextureView(inputs.motion),
                    R::TextureView(&now.known),
                    R::TextureView(&sketches.nearest_depth),
                    depth_before.clone(),
                ],
            );
            self.change.run(
                gpu,
                &mut pass,
                half(size),
                &[
                    numbers.clone(),
                    R::TextureView(&now.known),
                    R::TextureView(&before.known),
                    R::TextureView(inputs.exposure),
                    level0,
                    level1,
                    level2,
                ],
            );
            self.react.run(
                gpu,
                &mut pass,
                size,
                &[
                    numbers.clone(),
                    R::TextureView(&now.known),
                    R::TextureView(&sketches.nearest_depth),
                    depth_before,
                    R::TextureView(&sketches.changes),
                    R::TextureView(inputs.reactive),
                    R::TextureView(&before.gathered),
                    R::TextureView(inputs.exposure),
                    sampler.clone(),
                    R::TextureView(&sketches.trust),
                    R::TextureView(&now.gathered),
                ],
            );
            self.flicker.run(
                gpu,
                &mut pass,
                size,
                &[
                    numbers.clone(),
                    R::TextureView(&now.known),
                    R::TextureView(&sketches.trust),
                    R::TextureView(&before.lumas),
                    R::TextureView(inputs.exposure),
                    sampler.clone(),
                    R::TextureView(&now.lumas),
                    R::TextureView(&sketches.flickers),
                ],
            );
            self.gather.run(
                gpu,
                &mut pass,
                inputs.shown,
                &[
                    numbers,
                    R::TextureView(inputs.colour),
                    R::TextureView(&now.known),
                    R::TextureView(&sketches.trust),
                    R::TextureView(&now.gathered),
                    R::TextureView(&sketches.flickers),
                    R::TextureView(&sketches.changes),
                    R::TextureView(&histories[from]),
                    R::TextureView(inputs.exposure),
                    sampler,
                    R::TextureView(&histories[to]),
                ],
            );
        }
        self.finish
            .draw(gpu, encoder, &histories[to], inputs.exposure, output);
        self.last = Some(Last {
            side: to,
            jitter: inputs.jitter,
            drawn: size,
            age,
            phases,
        });
    }
}
