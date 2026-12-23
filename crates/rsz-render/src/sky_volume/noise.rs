// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/vulkan14/vulkan14weather.cpp
//! The noises the clouds and the fog are made of. The card makes them once, in a few milliseconds.

use wgpu::util::DeviceExt;

use crate::gpu::Gpu;
use crate::pipelines::module;
use crate::shaders::{Base, Program, wgsl};

use super::kernels::{Kernel, Use, texture, written};

pub(super) const NOISE: Program =
    Program::new("noise of the clouds", Base::None, &[wgsl!("sky_volume/noise")]);

/// Texels along a side.
const SHAPE: u32 = 128;
const DETAIL: u32 = 32;
const COVER: u32 = 512;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The noises, with all their levels, and what they are read with.
#[derive(Debug)]
pub(super) struct Noise {
    pub shape: wgpu::TextureView,
    pub detail: wgpu::TextureView,
    pub cover: wgpu::TextureView,
    /// Goes round at the edges.
    pub tiled: wgpu::Sampler,
    /// Stops at them.
    pub clamped: wgpu::Sampler,
}

impl Noise {
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let module = module(gpu, &NOISE);
        let size = wgpu::BindGroupLayoutEntry {
            visibility: wgpu::ShaderStages::COMPUTE,
            ..crate::layouts::uniform_entry(0, false, 16)
        };
        let kernel = |entry, own: &[(u32, Use)]| {
            let entries: Vec<_> = std::iter::once(size)
                .chain(own.iter().map(|(binding, it)| it.entry(*binding)))
                .collect();
            Kernel::new(gpu, None, &module, entry, &entries)
        };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("noise of the clouds"),
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("noise of the clouds"),
            ..wgpu::ComputePassDescriptor::default()
        });
        let mut make = |label, side: u32, solid: bool, first: &Kernel, halve: &Kernel| {
            let dimension = if solid {
                wgpu::TextureDimension::D3
            } else {
                wgpu::TextureDimension::D2
            };
            let levels = side.ilog2() + 1;
            let depth = if solid { side } else { 1 };
            let made = written(gpu, label, [side, side, depth], dimension, FORMAT, levels);
            let level = |level| {
                made.create_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..wgpu::TextureViewDescriptor::default()
                })
            };
            let numbers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::cast_slice(&[side, side, depth, 0]),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let numbers = wgpu::BindGroupEntry {
                binding: 0,
                resource: numbers.as_entire_binding(),
            };
            // where it is written, and where the level before is read
            let (out, before) = if solid { (1, 3) } else { (2, 4) };
            let groups = |side: u32| {
                if solid {
                    [side.div_ceil(4); 3]
                } else {
                    [side.div_ceil(8), side.div_ceil(8), 1]
                }
            };
            let mut last = level(0);
            first.run(
                gpu,
                &mut pass,
                None,
                &[numbers.clone(), texture(out, &last)],
                groups(side),
            );
            for number in 1..levels {
                let next = level(number);
                let entries = [numbers.clone(), texture(out, &next), texture(before, &last)];
                halve.run(gpu, &mut pass, None, &entries, groups(side >> number));
                last = next;
            }
            made.create_view(&wgpu::TextureViewDescriptor::default())
        };
        let (solid, flat) = (Use::WriteSolid(FORMAT), Use::WriteFlat(FORMAT));
        let halve_solid = kernel("halve_solid", &[(1, solid), (3, Use::Solid)]);
        let halve_flat = kernel("halve_flat", &[(2, flat), (4, Use::Flat)]);
        let shape = make(
            "shape of the clouds",
            SHAPE,
            true,
            &kernel("make_shape", &[(1, solid)]),
            &halve_solid,
        );
        let detail = make(
            "detail of the clouds",
            DETAIL,
            true,
            &kernel("make_detail", &[(1, solid)]),
            &halve_solid,
        );
        let cover = make(
            "cover of the clouds",
            COVER,
            false,
            &kernel("make_cover", &[(2, flat)]),
            &halve_flat,
        );
        drop(pass);
        gpu.queue.submit([encoder.finish()]);
        let sampler = |mode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("noise of the clouds"),
                address_mode_u: mode,
                address_mode_v: mode,
                address_mode_w: mode,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..wgpu::SamplerDescriptor::default()
            })
        };
        Self {
            shape,
            detail,
            cover,
            tiled: sampler(wgpu::AddressMode::Repeat),
            clamped: sampler(wgpu::AddressMode::ClampToEdge),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::read_texture;
    use crate::gpu::GpuOptions;

    fn channel(texels: &[u8], channel: usize) -> Vec<f32> {
        texels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|texel| f32::from(texel[channel]) / 255.0)
            .collect()
    }

    #[test]
    fn a_share_of_the_sky_lies_over_each_level_of_the_cover() {
        let gpu = match Gpu::headless(&GpuOptions::default()) {
            Ok(gpu) => gpu,
            Err(error) => return println!("SKIPPED, there is no graphics card: {error}"),
        };
        let noise = Noise::new(&gpu);
        let texels = read_texture(&gpu, noise.cover.texture(), 4).expect("the noise is read back");
        let cover = channel(&texels, 0);
        for share in [0.1, 0.25, 0.5, 0.75, 0.9_f32] {
            let over = cover.iter().filter(|value| **value > 1.0 - share).count();
            let over = over as f32 / cover.len() as f32;
            assert!((over - share).abs() < 0.08, "{over} instead of {share}");
        }
        // it goes on at the edges as smoothly as inside
        let side = COVER as usize;
        let step = |x: usize| {
            let steps = (0..side).map(|y| (cover[y * side + x] - cover[y * side + (x + 1) % side]).abs());
            steps.sum::<f32>() / side as f32
        };
        assert!(
            step(side - 1) < 2.0 * step(100).max(step(300)),
            "{}",
            step(side - 1)
        );
        // the patches of the fog are 1 on average, or fog would be thinner near the camera than far away
        let shape = read_texture(&gpu, noise.shape.texture(), 4).expect("the noise is read back");
        let patches = channel(&shape, 1);
        let mean = patches
            .iter()
            .map(|g| ((g - 0.3) * 5.5).clamp(0.0, 2.2))
            .sum::<f32>()
            / patches.len() as f32;
        assert!((mean - 1.0).abs() < 0.1, "{mean}");
    }
}
