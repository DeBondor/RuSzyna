// SPDX-License-Identifier: MPL-2.0
//! The pictures the sky is drawn from: the table of its light, the map of it for reflections, and the noise the clouds are made of.

use wgpu::util::DeviceExt;

use crate::gpu::Gpu;
use crate::sky::atmosphere::{ClearSky, SKY_HEIGHT, SKY_WIDTH};
use crate::sky::light::SkyLight;
use crate::sky::stars::stars;
use crate::targets::{COLOUR, TEXTURE};

pub(crate) const MAP_LEVELS: u32 = 6;
const MAP_SIZE: (u32, u32) = (256, 128);
const NOISE: usize = 256;

/// The pictures of the sky and what they are read with.
#[derive(Debug)]
pub(crate) struct SkyPictures {
    table: wgpu::Texture,
    pub table_view: wgpu::TextureView,
    pub map: wgpu::TextureView,
    pub map_levels: Vec<wgpu::TextureView>,
    /// In the place of the map while the map itself is drawn.
    pub no_map: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    pub noise: wgpu::TextureView,
    pub noise_sampler: wgpu::Sampler,
    pub stars: wgpu::Buffer,
    pub star_count: u32,
    /// The generation and the scale of the light the table was made for.
    made_for: Option<(u64, [f32; 5])>,
}

/// An `f32` as the bits of a half float: no negative numbers, no infinity.
pub(crate) fn half(value: f32) -> u16 {
    let value = if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 65504.0)
    };
    let bits = value.to_bits();
    let exponent = (bits >> 23) as i32 - 127 + 15;
    if exponent <= 0 {
        // too small for a full number of bits: steps of 2^-24
        return (value * 16_777_216.0).round() as u16;
    }
    // the rounding may go on into the exponent, which is right
    (((exponent as u32) << 10 | (bits >> 13 & 0x3ff)) + (bits >> 12 & 1)).min(0x7bff) as u16
}

impl SkyPictures {
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let table = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sky table"),
            size: wgpu::Extent3d {
                width: SKY_WIDTH as u32,
                height: SKY_HEIGHT as u32,
                depth_or_array_layers: 2,
            },
            format: COLOUR,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            ..TEXTURE
        });
        let map = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sky map"),
            size: wgpu::Extent3d {
                width: MAP_SIZE.0,
                height: MAP_SIZE.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: MAP_LEVELS,
            format: COLOUR,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            ..TEXTURE
        });
        let map_levels = (0..MAP_LEVELS)
            .map(|level| {
                map.create_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..wgpu::TextureViewDescriptor::default()
                })
            })
            .collect();
        let smooth = wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        };
        let noise = noise_texture(gpu);
        let stars = stars();
        Self {
            table_view: table.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..wgpu::TextureViewDescriptor::default()
            }),
            table,
            map: map.create_view(&wgpu::TextureViewDescriptor::default()),
            map_levels,
            no_map: crate::targets::picture(device, "no map", (1, 1), COLOUR, 1),
            sampler: device.create_sampler(&smooth),
            noise,
            noise_sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_v: wgpu::AddressMode::Repeat,
                anisotropy_clamp: 4,
                ..smooth
            }),
            stars: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("stars"),
                contents: bytemuck::cast_slice(&stars),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            star_count: stars.len() as u32,
            made_for: None,
        }
    }

    /// Sends the table of the sky, as bright as it is drawn: the light of a night would be too weak for half floats.
    pub fn update(&mut self, gpu: &Gpu, clear: &ClearSky, light: &SkyLight, generation: u64) {
        let wanted = (generation, light.softening());
        // the light goes on all the time, but nobody sees a thousandth of it
        let is_near = |(a, b): (&f32, &f32)| (a - b).abs() <= 0.001 * a.abs();
        if let Some((made, by)) = &self.made_for
            && *made == generation
            && by.iter().zip(&wanted.1).all(is_near)
        {
            return;
        }
        self.made_for = Some(wanted);
        let scales: Vec<glam::Vec3> = clear.at_texels().map(|whole| light.softened(whole)).collect();
        let texels: Vec<[u16; 4]> = clear
            .air
            .iter()
            .zip(&scales)
            .chain(clear.haze.iter().zip(&scales))
            .map(|(colour, scale)| {
                let colour = *colour * *scale;
                [half(colour.x), half(colour.y), half(colour.z), half(1.0)]
            })
            .collect();
        gpu.queue.write_texture(
            self.table.as_image_copy(),
            bytemuck::cast_slice(&texels),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(SKY_WIDTH as u32 * 8),
                rows_per_image: Some(SKY_HEIGHT as u32),
            },
            self.table.size(),
        );
    }
}

fn hash(x: u32, y: u32, seed: u32) -> f32 {
    let mut state =
        x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77) ^ seed.wrapping_mul(0xc2b2_ae3d);
    state = (state ^ state >> 15).wrapping_mul(0x2c1b_3c6d);
    state = (state ^ state >> 12).wrapping_mul(0x297a_2d39);
    ((state ^ state >> 15) & 0xff_ffff) as f32 / 16_777_215.0
}

/// Smooth noise which repeats after `period` steps.
fn smooth_noise(x: f32, y: f32, period: u32, seed: u32) -> f32 {
    let (cell_x, cell_y) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (u, v) = (ease(x - cell_x), ease(y - cell_y));
    let at = |dx: u32, dy: u32| hash((cell_x as u32 + dx) % period, (cell_y as u32 + dy) % period, seed);
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * u;
    let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * u;
    top + (bottom - top) * v
}

/// Noise of several sizes, which repeats, stretched to 0 to 1.
fn layered(first: u32, layers: u32, seed: u32) -> Vec<f32> {
    let mut values = vec![0.0_f32; NOISE * NOISE];
    for (index, value) in values.iter_mut().enumerate() {
        let (x, y) = (
            (index % NOISE) as f32 / NOISE as f32,
            (index / NOISE) as f32 / NOISE as f32,
        );
        let mut weight = 1.0;
        for layer in 0..layers {
            let period = first << layer;
            *value += weight * smooth_noise(x * period as f32, y * period as f32, period, seed + layer);
            weight *= 0.52;
        }
    }
    let (low, high) = values
        .iter()
        .fold((f32::MAX, f32::MIN), |(low, high), &v| (low.min(v), high.max(v)));
    values
        .iter_mut()
        .for_each(|value| *value = (*value - low) / (high - low).max(1e-6));
    values
}

fn noise_texture(gpu: &Gpu) -> wgpu::TextureView {
    let channels = [layered(4, 6, 11), layered(8, 5, 23), layered(32, 3, 37)];
    let texels: Vec<u8> = (0..NOISE * NOISE)
        .flat_map(|index| {
            let byte = |channel: usize| (channels[channel][index] * 255.0).round() as u8;
            [byte(0), byte(1), byte(2), 255]
        })
        .collect();
    let side = NOISE as u32;
    let levels = side.ilog2() + 1;
    let mut data = texels.clone();
    let (mut last, mut size) = (texels, NOISE);
    while size > 1 {
        let half = size / 2;
        let next: Vec<u8> = (0..half * half * 4)
            .map(|index| {
                let (x, y, channel) = (index / 4 % half * 2, index / 4 / half * 2, index % 4);
                let at = |x: usize, y: usize| u32::from(last[(y * size + x) * 4 + channel]);
                ((at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1) + 2) / 4) as u8
            })
            .collect();
        data.extend_from_slice(&next);
        (last, size) = (next, half);
    }
    gpu.device
        .create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some("noise"),
                size: wgpu::Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: 1,
                },
                mip_level_count: levels,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                ..TEXTURE
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &data,
        )
        .create_view(&wgpu::TextureViewDescriptor::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(half: u16) -> f32 {
        let (exponent, fraction) = (i32::from(half >> 10), f32::from(half & 0x3ff));
        if exponent == 0 {
            fraction / 16_777_216.0
        } else {
            (1.0 + fraction / 1024.0) * 2.0_f32.powi(exponent - 15)
        }
    }

    #[test]
    fn half_floats_are_close() {
        for value in [0.0, 1e-7, 3e-5, 0.001, 0.1, 0.333_333, 1.0, 1.9999, 64.0, 65504.0] {
            let back = whole(half(value));
            assert!(
                (back - value).abs() <= value * 0.0005 + 6e-8,
                "{value} became {back}"
            );
        }
        assert_eq!(whole(half(1e9)), 65504.0);
        assert_eq!((half(-1.0), half(f32::NAN)), (0, 0));
    }

    #[test]
    fn the_noise_repeats_and_fills_its_range() {
        let noise = layered(4, 4, 1);
        let step = |a: usize, b: usize| (noise[a] - noise[b]).abs();
        let inside = (0..NOISE)
            .map(|y| step(y * NOISE + 100, y * NOISE + 101))
            .fold(0.0, f32::max);
        let seam = (0..NOISE)
            .map(|y| step(y * NOISE + NOISE - 1, y * NOISE))
            .fold(0.0, f32::max);
        assert!(seam < 3.0 * inside, "{seam} against {inside}");
        assert!(noise.contains(&0.0) && noise.contains(&1.0));
    }
}
