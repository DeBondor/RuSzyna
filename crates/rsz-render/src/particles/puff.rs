// SPDX-License-Identifier: MPL-2.0
//! The picture of a puff, worked out here: four balls of turbulent smoke, with how thick they are and which way their surface looks.

use glam::{Vec2, Vec3};

use crate::gpu::Gpu;
use crate::targets::TEXTURE;

/// Side of a puff and of the picture, which holds two by two of them, texels.
const TILE: usize = 128;
const SIDE: usize = 2 * TILE;
/// Smaller levels, down to 4 texels a puff.
const LEVELS: u32 = 6;

fn hash(x: i32, y: i32, z: i32) -> f32 {
    let mut value = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    value = (value ^ (value >> 13)).wrapping_mul(0x5bd1_e995);
    value ^= value >> 15;
    (value & 0xff_ffff) as f32 / 16_777_215.0
}

/// Smooth noise, 0 to 1.
fn noise(place: Vec3) -> f32 {
    let cell = place.floor();
    let f = place - cell;
    let f = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let (x, y, z) = (cell.x as i32, cell.y as i32, cell.z as i32);
    let line = |y, z| hash(x, y, z) + (hash(x + 1, y, z) - hash(x, y, z)) * f.x;
    let square = |z| line(y, z) + (line(y + 1, z) - line(y, z)) * f.y;
    square(z) + (square(z + 1) - square(z)) * f.z
}

/// Noise of balls upon balls, as smoke has them, 0 to 1.
fn billows(place: Vec2, seed: f32) -> f32 {
    let (mut sum, mut share, mut scale) = (0.0, 0.5, 2.2);
    for octave in 0..5 {
        let at = (place * scale).extend(seed * 17.3 + octave as f32 * 5.7);
        sum += share * (1.0 - (2.0 * noise(at) - 1.0).abs());
        share *= 0.5;
        scale *= 2.03;
    }
    sum / 0.97
}

/// How thick the puff is at a place of its square from -1 to 1.
fn thickness(place: Vec2, seed: f32) -> f32 {
    // the outline is bent, and the balls stand out of it
    let bend = Vec2::new(
        noise((place * 1.7).extend(seed * 9.1)) - 0.5,
        noise((place * 1.7).extend(seed * 9.1 + 40.0)) - 0.5,
    );
    let r = (place + bend * 0.55).length() / 0.9;
    // thin at its edge, where the gaps between the balls eat deep into it
    let ball = (1.0 - r * r).max(0.0);
    let gaps = 1.0 - billows(place, seed);
    let edge = (0.985 - place.length()).max(0.0) * 4.0;
    (ball * 1.45 - gaps * (0.95 - 0.35 * ball))
        .clamp(0.0, 1.0)
        .min(edge)
}

/// The texels: the normal (0 to 1 for -1 to 1), how opaque it is, the noise which eats it up.
fn texels() -> Vec<[f32; 4]> {
    let mut heights = vec![0.0; SIDE * SIDE];
    let mut detail = heights.clone();
    for y in 0..SIDE {
        for x in 0..SIDE {
            let seed = 1.0 + (x / TILE + 2 * (y / TILE)) as f32;
            let along = |index: usize| ((index % TILE) as f32 + 0.5) / TILE as f32 * 2.0 - 1.0;
            let place = Vec2::new(along(x), along(y));
            heights[y * SIDE + x] = thickness(place, seed);
            detail[y * SIDE + x] = billows(place * 1.4, seed + 11.0);
        }
    }
    let mut result = Vec::with_capacity(SIDE * SIDE);
    for y in 0..SIDE {
        for x in 0..SIDE {
            // over a few texels, for the light goes into the smoke
            let at = |dx: i32, dy: i32| {
                let inside = |index: usize, step: i32| {
                    let first = (index / TILE * TILE) as i32;
                    (index as i32 + step).clamp(first, first + TILE as i32 - 1) as usize
                };
                heights[inside(y, dy) * SIDE + inside(x, dx)]
            };
            let slope = |x, y| at(x, y) - at(-x, -y);
            let gradient = Vec2::new(
                slope(3, 0) + 0.5 * (slope(3, 3) + slope(3, -3)),
                slope(0, 3) + 0.5 * (slope(3, 3) - slope(3, -3)),
            ) / (12.0 * 2.0 / TILE as f32);
            let normal = (-gradient * 0.8).extend(1.0).normalize();
            let thick = heights[y * SIDE + x];
            result.push([
                normal.x * 0.5 + 0.5,
                normal.y * 0.5 + 0.5,
                (1.0 - (-2.4 * thick).exp()) / 0.91,
                detail[y * SIDE + x],
            ]);
        }
    }
    result
}

/// The next smaller level.
fn halved(texels: &[[f32; 4]], side: usize) -> Vec<[f32; 4]> {
    let half = side / 2;
    (0..half * half)
        .map(|index| {
            let (x, y) = (index % half * 2, index / half * 2);
            let four = [
                texels[y * side + x],
                texels[y * side + x + 1],
                texels[(y + 1) * side + x],
                texels[(y + 1) * side + x + 1],
            ];
            [0, 1, 2, 3].map(|channel| four.iter().map(|texel| texel[channel]).sum::<f32>() * 0.25)
        })
        .collect()
}

/// Makes the picture on the card.
pub(crate) fn picture(gpu: &Gpu) -> wgpu::TextureView {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("puffs"),
        size: wgpu::Extent3d {
            width: SIDE as u32,
            height: SIDE as u32,
            depth_or_array_layers: 1,
        },
        mip_level_count: LEVELS,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        ..TEXTURE
    });
    let (mut level, mut side) = (texels(), SIDE);
    for mip_level in 0..LEVELS {
        let bytes: Vec<u8> = level
            .iter()
            .flatten()
            .map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8)
            .collect();
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                mip_level,
                ..texture.as_image_copy()
            },
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(side as u32 * 4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: side as u32,
                height: side as u32,
                depth_or_array_layers: 1,
            },
        );
        level = halved(&level, side);
        side /= 2;
    }
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_puffs_with_soft_edges() {
        let texels = texels();
        for tile in 0..4 {
            let (left, top) = (tile % 2 * TILE, tile / 2 * TILE);
            let at = |x: usize, y: usize| texels[(top + y) * SIDE + left + x];
            let mut sum = 0.0;
            for y in 0..TILE {
                for x in 0..TILE {
                    let texel = at(x, y);
                    assert!(
                        texel.iter().all(|value| (0.0..=1.001).contains(value)),
                        "{texel:?}"
                    );
                    let edge = x.min(y).min(TILE - 1 - x).min(TILE - 1 - y);
                    if edge == 0 {
                        assert!(texel[2] < 0.12, "nothing is cut off at the edge: {texel:?}");
                    }
                    sum += texel[2];
                }
            }
            let average = sum / (TILE * TILE) as f32;
            assert!((0.2..0.5).contains(&average), "puff {tile}: {average}");
            assert!(at(TILE / 2, TILE / 2)[2] > 0.5);
        }
        let small = halved(&texels, SIDE);
        assert_eq!(small.len(), TILE * TILE);
    }
}
