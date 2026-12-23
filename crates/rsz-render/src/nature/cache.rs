// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/grassfield.cpp, rendering/vulkan14/vulkan14grass.cpp
//! The squares of the ground on the card.

use std::collections::HashMap;

use bytemuck::Pod;
use glam::{DVec2, Vec2, Vec4};
use wgpu::util::DeviceExt;

use super::tiles::{Ground, GroundLayer, GroundTile, Samples};
use crate::gpu::Gpu;
use crate::targets::TEXTURE;

/// Bytes of squares sent in a frame at most, but one square at least.
const BUDGET: u64 = 8 << 20;
/// A part of a square is about so wide, metres: what is left out or drawn of its grass at a time.
const PATCH: f64 = 8.0;

/// A part of a square with grass.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Patch {
    pub low: f32,
    pub high: f32,
    /// The highest density of each kind in it, 0 to 1.
    pub most: [f32; 4],
}

/// Its pictures.
#[derive(Debug)]
pub(super) struct TileViews {
    pub heights: wgpu::TextureView,
    pub normals: wgpu::TextureView,
    pub weights: wgpu::TextureView,
    pub holes: wgpu::TextureView,
    pub density: wgpu::TextureView,
}

/// A square on the card.
#[derive(Debug)]
pub(super) struct KeptTile {
    version: u32,
    seen: u64,
    pub corner: DVec2,
    pub size: f64,
    pub cells: usize,
    pub low: f32,
    pub high: f32,
    pub skirts: Vec<f32>,
    pub layers: Vec<GroundLayer>,
    pub has_holes: bool,
    /// Samples along a side less one: of the paint, the holes, the grass.
    pub sides: [usize; 3],
    pub kinds: Vec<u16>,
    /// Along a side.
    pub patch_count: usize,
    pub patches: Vec<Patch>,
    pub views: TileViews,
    /// The groups for the ground and for the grass, with what they depend on.
    pub ground_group: Option<((u32, u32), wgpu::BindGroup)>,
    pub grass_group: Option<([u32; 5], wgpu::BindGroup)>,
}

/// A number of 16 bits. Only for numbers from -1 to 1, those too small being 0.
fn half(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = (bits >> 16 & 0x8000) as u16;
    let exponent = (bits >> 23 & 255) as i32 - 112;
    if exponent <= 0 || !value.is_finite() {
        return sign;
    }
    // rounded; what is carried over goes to the exponent, as it should
    sign | ((exponent as u32) << 10 | (bits >> 13 & 0x3ff)).wrapping_add(bits >> 12 & 1) as u16
}

/// Smaller levels of a picture whose texels are the points of a grid. Those at the edges stay where they are, so that neighbours fit.
fn levels<T: Copy>(
    side: usize,
    texels: Vec<T>,
    count: u32,
    mean: impl Fn([T; 4]) -> T,
) -> Vec<(usize, Vec<T>)> {
    let mut levels = vec![(side, texels)];
    for _ in 1..count {
        let Some((side, last)) = levels.last() else { break };
        let (side, next) = (*side, (*side / 2).max(1));
        let mut smaller = Vec::with_capacity(next * next);
        for z in 0..next {
            for x in 0..next {
                let at = |x: usize, z: usize| last[z.min(side - 1) * side + x.min(side - 1)];
                smaller.push(mean([
                    at(2 * x, 2 * z),
                    at(2 * x + 1, 2 * z),
                    at(2 * x, 2 * z + 1),
                    at(2 * x + 1, 2 * z + 1),
                ]));
            }
        }
        levels.push((next, smaller));
    }
    levels
}

/// The most smaller levels of a picture of a square: farther away its edges would no longer fit those of the neighbours.
const LEVELS: u32 = 4;

fn level_count(side: usize) -> u32 {
    (side.max(1).ilog2() + 1).min(LEVELS)
}

/// A picture of one or two layers, each with its levels.
fn picture<T: Pod>(
    gpu: &Gpu,
    label: &str,
    format: wgpu::TextureFormat,
    layers: &[Vec<(usize, Vec<T>)>],
    array: bool,
) -> wgpu::TextureView {
    let first = layers.first();
    let side = first.and_then(|levels| levels.first()).map_or(1, |level| level.0);
    let mut bytes: Vec<u8> = Vec::new();
    for (_, texels) in layers.iter().flatten() {
        bytes.extend_from_slice(bytemuck::cast_slice(texels));
    }
    let texture = gpu.device.create_texture_with_data(
        &gpu.queue,
        &wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: side as u32,
                height: side as u32,
                depth_or_array_layers: layers.len() as u32,
            },
            mip_level_count: first.map_or(1, Vec::len) as u32,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            ..TEXTURE
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &bytes,
    );
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: array.then_some(wgpu::TextureViewDimension::D2Array),
        ..wgpu::TextureViewDescriptor::default()
    })
}

fn mean_of_bytes(four: [[u8; 4]; 4]) -> [u8; 4] {
    [0, 1, 2, 3].map(|channel| {
        let sum: u32 = four.iter().map(|texel| u32::from(texel[channel])).sum();
        ((sum + 2) / 4) as u8
    })
}

fn views(gpu: &Gpu, ground: &Ground) -> TileViews {
    let bytes = |samples: Option<&Samples>| {
        let (side, texels) = samples.map_or((1, vec![[0; 4]]), |samples| {
            (samples.side, samples.texels.clone())
        });
        levels(side, texels, level_count(side), mean_of_bytes)
    };
    let weights: Vec<_> = if ground.paint.is_empty() {
        vec![vec![(1, vec![[255, 0, 0, 0]])]]
    } else {
        ground.paint.iter().map(|samples| bytes(Some(samples))).collect()
    };
    let side = ground.cells + 1;
    let normals = levels(
        side,
        ground.normals.clone(),
        level_count(side),
        |four: [Vec2; 4]| four.into_iter().sum::<Vec2>() * 0.25,
    );
    let normals: Vec<(usize, Vec<[u16; 2]>)> = normals
        .into_iter()
        .map(|(side, texels)| {
            (
                side,
                texels
                    .into_iter()
                    .map(|normal| [half(normal.x), half(normal.y)])
                    .collect(),
            )
        })
        .collect();
    // the edges of a hole are led between its samples: no smaller levels
    let holes = ground.holes.as_ref();
    let holes: Vec<(usize, Vec<u8>)> = vec![holes.map_or((1, vec![0]), |samples| {
        (
            samples.side,
            samples.texels.iter().map(|texel| texel[0]).collect(),
        )
    })];
    let heights = vec![(ground.cells + 3, ground.heights.clone())];
    use wgpu::TextureFormat as F;
    TileViews {
        heights: picture(gpu, "heights", F::R32Float, &[heights], false),
        normals: picture(gpu, "normals of the ground", F::Rg16Float, &[normals], false),
        weights: picture(gpu, "paint of the ground", F::Rgba8Unorm, &weights, true),
        holes: picture(gpu, "holes in the ground", F::R8Unorm, &[holes], false),
        density: picture(
            gpu,
            "grass",
            F::Rgba8Unorm,
            &[bytes(ground.density.as_ref())],
            false,
        ),
    }
}

/// The parts of a square with what grows in each.
fn patches(ground: &Ground, size: f64) -> (usize, Vec<Patch>) {
    let Some(density) = &ground.density else {
        return (0, Vec::new());
    };
    let count = ((size / PATCH).round() as usize).clamp(1, 32);
    let last = density.side - 1;
    // the points of a grid of `cells` cells which touch a part
    let range =
        |index: usize, cells: usize| index * cells / count..=((index + 1) * cells).div_ceil(count).min(cells);
    let mut patches = Vec::with_capacity(count * count);
    for z in 0..count {
        for x in 0..count {
            let mut patch = Patch {
                low: f32::INFINITY,
                high: f32::NEG_INFINITY,
                most: [0.0; 4],
            };
            for row in range(z, ground.cells) {
                for column in range(x, ground.cells) {
                    let height = ground.heights[(row + 1) * (ground.cells + 3) + column + 1];
                    patch.low = patch.low.min(height);
                    patch.high = patch.high.max(height);
                }
            }
            let mut most = [0_u8; 4];
            for row in range(z, last) {
                for column in range(x, last) {
                    let texel = density.texels[row * density.side + column];
                    most = [0, 1, 2, 3].map(|kind| most[kind].max(texel[kind]));
                }
            }
            patch.most = most.map(|value| f32::from(value) / 255.0);
            patches.push(patch);
        }
    }
    (count, patches)
}

fn keep(gpu: &Gpu, tile: &GroundTile, frame: u64) -> KeptTile {
    let ground = &*tile.ground;
    let last = |samples: Option<&Samples>| samples.map_or(0, |samples| samples.side - 1);
    let (patch_count, patches) = patches(ground, tile.size);
    KeptTile {
        version: tile.version,
        seen: frame,
        corner: tile.corner,
        size: tile.size,
        cells: ground.cells,
        low: ground.low,
        high: ground.high,
        skirts: ground.skirts.clone(),
        layers: ground.layers.clone(),
        has_holes: ground.holes.is_some(),
        sides: [
            last(ground.paint.first()),
            last(ground.holes.as_ref()),
            last(ground.density.as_ref()),
        ],
        kinds: ground.kinds.clone(),
        patch_count,
        patches,
        views: views(gpu, ground),
        ground_group: None,
        grass_group: None,
    }
}

impl KeptTile {
    /// From the camera to its box; 0 inside.
    pub fn distance(&self, camera: glam::DVec3, above: f64) -> f32 {
        let low = glam::DVec3::new(self.corner.x, f64::from(self.low), self.corner.y);
        let high = low + glam::DVec3::new(self.size, f64::from(self.high - self.low) + above, self.size);
        camera.clamp(low, high).distance(camera) as f32
    }

    /// Its corner from the camera with the height 0 of the world, and its side.
    pub fn place(&self, camera: glam::DVec3) -> Vec4 {
        Vec4::new(
            (self.corner.x - camera.x) as f32,
            -camera.y as f32,
            (self.corner.y - camera.z) as f32,
            self.size as f32,
        )
    }
}

/// All squares on the card.
#[derive(Debug, Default)]
pub(super) struct Cache {
    pub tiles: HashMap<u64, KeptTile>,
}

impl Cache {
    /// Sends the squares which are new or have changed, the nearest first, and drops those which are no longer given. `at_once`: all of
    /// them, however long it takes.
    pub fn update(
        &mut self,
        gpu: &Gpu,
        tiles: &[GroundTile],
        camera: glam::DVec3,
        frame: u64,
        at_once: bool,
    ) {
        let mut waiting: Vec<(f64, &GroundTile)> = Vec::new();
        for tile in tiles {
            if !(tile.corner.is_finite() && tile.size.is_finite() && tile.size > 0.0) {
                continue;
            }
            match self.tiles.get_mut(&tile.id) {
                Some(kept) => {
                    kept.seen = frame;
                    // what changed is drawn as it was until the new one is there
                    if kept.version == tile.version {
                        continue;
                    }
                }
                None => {}
            }
            let place = DVec2::new(camera.x, camera.z);
            let nearest = place.clamp(tile.corner, tile.corner + tile.size);
            waiting.push((nearest.distance(place), tile));
        }
        self.tiles.retain(|_, kept| kept.seen == frame);
        waiting.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut sent = 0;
        for (_, tile) in waiting {
            if sent >= BUDGET && !at_once {
                break;
            }
            sent += tile.ground.bytes();
            self.tiles.insert(tile.id, keep(gpu, tile, frame));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tiles::tests::hills;
    use super::*;

    #[test]
    fn numbers_of_16_bits() {
        for (value, bits) in [
            (0.0, 0),
            (1.0, 0x3c00),
            (-1.0, 0xbc00),
            (0.5, 0x3800),
            (0.333_333_3, 0x3555),
            (0.999_99, 0x3c00),
            (1e-9, 0),
            (-0.1, 0xae66),
        ] {
            assert_eq!(half(value), bits, "{value}");
        }
        assert_eq!(half(f32::NAN) & 0x7fff, 0);
    }

    #[test]
    fn smaller_levels_are_means() {
        let made = levels(5, (0..25).map(|value| value as f32).collect(), 3, |four| {
            four.iter().sum::<f32>() / 4.0
        });
        assert_eq!(made.iter().map(|level| level.0).collect::<Vec<_>>(), [5, 2, 1]);
        assert_eq!(made[1].1, [3.0, 5.0, 13.0, 15.0]);
        assert_eq!(made[2].1, [9.0]);
        assert_eq!((level_count(1), level_count(5), level_count(251)), (1, 3, 4));
    }

    #[test]
    fn parts_know_what_grows_in_them() {
        let side = 17;
        // only in the corner of the lowest x and z
        let density: Vec<u8> = (0..side * side)
            .map(|index| {
                if index % side < 3 && index / side < 3 {
                    128
                } else {
                    0
                }
            })
            .collect();
        let ground = hills(16).grown(vec![5], side, &density).expect("sound grass");
        let (count, parts) = patches(&ground, 32.0);
        assert_eq!((count, parts.len()), (4, 16));
        assert!((parts[0].most[0] - 128.0 / 255.0).abs() < 1e-6);
        assert!(parts[1..].iter().all(|part| part.most == [0.0; 4]));
        assert!(parts[3].low > parts[0].low && parts[0].high >= 2.0);
        assert_eq!(patches(&hills(16), 32.0).0, 0);
    }
}
