// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/vulkan14/vulkan14frame.cpp (the moon: m_moontexture and its disc),
// shaders/ogl46/light_common.glsl (headlightmap)
//! The two pictures light is drawn with: the face of the moon, and how the lamps at the head of a train light what is ahead. The installation
//! has both; until the application gives them there are ones made of formulas.

use crate::gpu::Gpu;
use crate::targets::TEXTURE;

/// Side of both, pixels.
const SIDE: usize = 256;
/// Radius of the moon in its picture as it is kept, in sides. The same as in sky.wgsl.
const MOON_RADIUS: f32 = 0.46;
/// Radius of the moon in `textures/fx/moon`, in the middle of it, in sides.
const MOON_IN_FILE: f32 = 0.1635;

/// A picture the application has read: RGBA8 rows without gaps, the top row first.
#[derive(Clone, Copy, Debug)]
pub struct Rgba<'a> {
    /// Pixels.
    pub width: u32,
    /// Pixels.
    pub height: u32,
    /// `width * height * 4` bytes.
    pub texels: &'a [u8],
}

impl Rgba<'_> {
    fn is_sound(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.texels.len() as u64 == u64::from(self.width) * u64::from(self.height) * 4
    }

    /// The square of `half` a side around the middle, in sides of the picture, as the card gets it: each texel is the mean of what it covers.
    fn square(&self, half: f32) -> Vec<u8> {
        let spans = |side: u32| -> Vec<(usize, usize)> {
            let at = |index: usize| {
                let share = 0.5 - half + 2.0 * half * index as f32 / SIDE as f32;
                ((share * side as f32) as usize).min(side as usize - 1)
            };
            (0..SIDE)
                .map(|index| (at(index), at(index + 1).max(at(index) + 1).min(side as usize)))
                .collect()
        };
        let (columns, rows) = (spans(self.width), spans(self.height));
        let mut out = Vec::with_capacity(SIDE * SIDE * 4);
        for (top, bottom) in rows {
            for &(left, right) in &columns {
                let mut sums = [0_u32; 3];
                for y in top..bottom {
                    for x in left..right {
                        let at = (y * self.width as usize + x) * 4;
                        for (sum, value) in sums.iter_mut().zip(&self.texels[at..]) {
                            *sum += u32::from(*value);
                        }
                    }
                }
                let count = ((bottom - top) * (right - left)).max(1) as u32;
                out.extend(sums.map(|sum| (sum / count) as u8));
                out.push(255);
            }
        }
        out
    }
}

/// Both of them in an array: the moon, then the headlights.
#[derive(Debug)]
pub(crate) struct LightPictures {
    pub view: wgpu::TextureView,
}

impl LightPictures {
    /// Of those which are given and sound; the others are made of formulas.
    pub fn new(gpu: &Gpu, moon: Option<Rgba<'_>>, headlights: Option<Rgba<'_>>) -> Self {
        let moon = moon.filter(Rgba::is_sound).map_or_else(moon_by_formula, |moon| {
            moon.square(MOON_IN_FILE / MOON_RADIUS * 0.5)
        });
        let headlights = headlights
            .filter(Rgba::is_sound)
            .map_or_else(headlights_by_formula, |picture| picture.square(0.5));
        let levels = SIDE.ilog2() + 1;
        let side = SIDE as u32;
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("pictures of light"),
            size: wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 2,
            },
            mip_level_count: levels,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            ..TEXTURE
        });
        for (layer, mut texels) in [moon, headlights].into_iter().enumerate() {
            for level in 0..levels {
                let side = side >> level;
                gpu.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        mip_level: level,
                        origin: wgpu::Origin3d {
                            x: 0,
                            y: 0,
                            z: layer as u32,
                        },
                        ..texture.as_image_copy()
                    },
                    &texels,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(side * 4),
                        rows_per_image: Some(side),
                    },
                    wgpu::Extent3d {
                        width: side,
                        height: side,
                        depth_or_array_layers: 1,
                    },
                );
                texels = halved(&texels, side as usize);
            }
        }
        Self {
            view: texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..wgpu::TextureViewDescriptor::default()
            }),
        }
    }
}

/// The next level of a picture of so many texels a side.
fn halved(texels: &[u8], side: usize) -> Vec<u8> {
    let half = side / 2;
    (0..half * half * 4)
        .map(|index| {
            let (x, y, channel) = (index / 4 % half * 2, index / 4 / half * 2, index % 4);
            let at = |x: usize, y: usize| u32::from(texels[(y * side + x) * 4 + channel]);
            ((at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1) + 2) / 4) as u8
        })
        .collect()
}

fn made(colour: impl Fn(f32, f32) -> [f32; 3]) -> Vec<u8> {
    (0..SIDE * SIDE)
        .flat_map(|index| {
            let at = |index: usize| (index as f32 + 0.5) / SIDE as f32;
            let [r, g, b] =
                colour(at(index % SIDE), at(index / SIDE)).map(|value| (value * 255.0).round() as u8);
            [r, g, b, 255]
        })
        .collect()
}

/// A grey ball with dark seas.
fn moon_by_formula() -> Vec<u8> {
    made(|x, y| {
        let seas = [0.0, 1.3, 2.9]
            .into_iter()
            .zip([5.0, 9.0, 21.0])
            .map(|(shift, size)| ((x * size + shift).sin() * (y * size * 1.2 - shift).cos()) / size * 5.0)
            .sum::<f32>();
        [0.66 - 0.16 * (seas * 1.5).clamp(-1.0, 1.0); 3]
    })
}

/// A round pool of light for each lamp: the left one, the one high up, the right one. They overlap in the middle.
fn headlights_by_formula() -> Vec<u8> {
    let pools = [(0.38, 0.57), (0.5, 0.31), (0.62, 0.57)];
    made(|x, y| {
        pools.map(|(across, down): (f32, f32)| {
            let away = (x - across).hypot(y - down);
            ((0.455 - away) / 0.29).clamp(0.0, 1.0)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_moon_is_cut_out_of_the_middle_of_its_picture() {
        // 3 by 3 discs as in the installation, the one in the middle white
        let side = 600_usize;
        let texels: Vec<u8> = (0..side * side)
            .flat_map(|index| {
                let at = |index: usize| index as f32 / side as f32 - 0.5;
                let is_moon = at(index % side).hypot(at(index / side)) < MOON_IN_FILE;
                [if is_moon { 255 } else { 0 }; 4]
            })
            .collect();
        let picture = Rgba {
            width: side as u32,
            height: side as u32,
            texels: &texels,
        };
        let cut = picture.square(MOON_IN_FILE / MOON_RADIUS * 0.5);
        let light = |share: f32| cut[(SIDE / 2 * SIDE + (share * SIDE as f32) as usize) * 4];
        assert_eq!(cut.len(), SIDE * SIDE * 4);
        assert_eq!(
            (light(0.5), light(0.5 + MOON_RADIUS - 0.02), light(0.99)),
            (255, 255, 0)
        );
    }

    #[test]
    fn a_broken_picture_is_not_taken() {
        let broken = Rgba {
            width: 4,
            height: 4,
            texels: &[0; 12],
        };
        assert!(!broken.is_sound());
    }

    #[test]
    fn each_lamp_has_a_pool_of_its_own() {
        let picture = headlights_by_formula();
        let at = |x: f32, y: f32| &picture[((y * 256.0) as usize * SIDE + (x * 256.0) as usize) * 4..][..3];
        assert!(at(0.05, 0.5)[0] > 30 && at(0.05, 0.5)[2] == 0, "the left one");
        assert!(at(0.95, 0.5)[2] > 30 && at(0.95, 0.5)[0] == 0, "the right one");
        assert!(at(0.5, 0.05)[1] > 30 && at(0.5, 0.95)[1] == 0, "the one high up");
    }
}
