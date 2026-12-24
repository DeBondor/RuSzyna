// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/exposure.cpp (white_balance),
// rendering/vulkan14/vulkan14frame.cpp (render_post)
//! What a camera does to the finished picture: the blur of movement, coloured fringes, the light it takes for white.

use bytemuck::{Pod, Zeroable};
use glam::{DMat3, DVec2, DVec3};

use super::{Filling, PictureSettings, WhiteBalance, numbers};
use crate::effects::{Steps, Work};
use crate::gpu::Gpu;
use crate::layouts::{EXACT, SMOOTH};
use crate::shaders::{Base, Program, wgsl};
use crate::targets::{COLOUR, picture as new_picture};

pub(super) const BLUR: Program = Program::new("blur", Base::None, &[wgsl!("picture/blur")]);
pub(super) const LENS: Program = Program::new("lens", Base::None, &[wgsl!("picture/lens")]);

/// The longest smear, in heights of the picture. Tiles are half as large.
const LONGEST: f32 = 0.06;
/// Half of a smear in pixels.
const SMEAR: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Shutter {
    open: [f32; 4],
}

/// The same as `Lens` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Colours {
    white: [[f32; 4]; 3],
    fringes: [f32; 4],
}

#[derive(Debug)]
struct Blur {
    tiles: Filling,
    around: Filling,
    blur: Filling,
    shutter: wgpu::Buffer,
    /// The size of the scene, and the two pictures of its tiles.
    pictures: Option<((u32, u32), [wgpu::TextureView; 2])>,
}

impl Blur {
    fn new(gpu: &Gpu) -> Self {
        let filling = |fragment, pictures: &[_], sampler, target| {
            Filling::new(gpu, &BLUR, fragment, pictures, sampler, target)
        };
        let depth = wgpu::TextureSampleType::Depth;
        let all = [(1, SMOOTH), (2, EXACT), (3, depth), (5, EXACT)];
        Self {
            tiles: filling("fs_tiles", &[(2, EXACT)], None, SMEAR),
            around: filling("fs_around", &[(5, EXACT)], None, SMEAR),
            blur: filling("fs_blur", &all, Some(4), COLOUR),
            shutter: numbers::<Shutter>(gpu, "blur"),
            pictures: None,
        }
    }

    fn draw(&mut self, work: &mut Work<'_, '_>, picture: &mut Steps<'_>, settings: &PictureSettings) {
        let look = work.scene.look;
        let gpu = look.gpu;
        let drawn = look.drawn;
        let side = ((drawn.1 as f32 * LONGEST * 0.5) as u32).max(4);
        let [tiles, around] = match &mut self.pictures {
            Some((size, pictures)) if *size == drawn => &*pictures,
            pictures => {
                let size = (drawn.0.div_ceil(side), drawn.1.div_ceil(side));
                let made = ["tiles", "around"].map(|label| new_picture(&gpu.device, label, size, SMEAR, 1));
                &pictures.insert((drawn, made)).1
            }
        };
        // a short frame at a high rate shows less movement than the open shutter sees
        let share = (settings.motion_blur / look.elapsed).min(4.0);
        let shutter = Shutter {
            open: [
                share,
                look.camera.near,
                side as f32,
                settings.motion_blur_samples as f32,
            ],
        };
        gpu.queue
            .write_buffer(&self.shutter, 0, bytemuck::bytes_of(&shutter));
        let mark = work.timers.start(work.encoder, "motion blur");
        let layers = work.layers;
        self.tiles
            .draw(work, &self.shutter, &[(2, &layers.motion)], tiles);
        self.around.draw(work, &self.shutter, &[(5, tiles)], around);
        let (from, to) = picture.step(gpu);
        let pictures = [(1, from), (2, &layers.motion), (3, &layers.depth), (5, around)];
        self.blur.draw(work, &self.shutter, &pictures, to);
        work.timers.stop(work.encoder, mark);
    }
}

#[derive(Debug, Default)]
pub(super) struct Lens {
    blur: Option<Blur>,
    lens: Option<(Filling, wgpu::Buffer)>,
}

impl Lens {
    pub fn set(&mut self, gpu: &Gpu, settings: &PictureSettings) {
        if settings.motion_blur <= 0.0 {
            self.blur = None;
        } else if self.blur.is_none() {
            self.blur = Some(Blur::new(gpu));
        }
        if !settings.lens() {
            self.lens = None;
        } else if self.lens.is_none() {
            let filling = Filling::new(gpu, &LENS, "fs_lens", &[(1, SMOOTH)], Some(2), COLOUR);
            self.lens = Some((filling, numbers::<Colours>(gpu, "lens")));
        }
    }

    pub fn is_on(&self) -> bool {
        self.blur.is_some() || self.lens.is_some()
    }

    pub fn draw(&mut self, work: &mut Work<'_, '_>, picture: &mut Steps<'_>, settings: &PictureSettings) {
        let look = work.scene.look;
        let gpu = look.gpu;
        if let Some(blur) = &mut self.blur
            && !look.cut
            && look.elapsed > 0.0
        {
            blur.draw(work, picture, settings);
        }
        if let Some((filling, buffer)) = &self.lens {
            let matrix = white_matrix(settings.white).transpose();
            let row = |row: DVec3| row.as_vec3().extend(0.0).to_array();
            let colours = Colours {
                white: [row(matrix.x_axis), row(matrix.y_axis), row(matrix.z_axis)],
                fringes: [settings.fringes, 0.0, 0.0, 0.0],
            };
            gpu.queue.write_buffer(buffer, 0, bytemuck::bytes_of(&colours));
            let mark = work.timers.start(work.encoder, "lens");
            let (from, to) = picture.step(gpu);
            filling.draw(work, buffer, &[(1, from)], to);
            work.timers.stop(work.encoder, mark);
        }
    }
}

/// How far off the daylight a tint of 1 is, in the chromaticities of 1960.
const TINT: f64 = 0.02;

/// Chromaticity (`x`, `y`) of the daylight of a temperature in kelvins.
fn daylight(kelvins: f64) -> DVec2 {
    let t = kelvins.clamp(4000.0, 25_000.0);
    let x = if t <= 7000.0 {
        -4.6070e9 / (t * t * t) + 2.9678e6 / (t * t) + 0.09911e3 / t + 0.244063
    } else {
        -2.0064e9 / (t * t * t) + 1.9018e6 / (t * t) + 0.24748e3 / t + 0.237040
    };
    DVec2::new(x, -3.0 * x * x + 2.87 * x - 0.275)
}

fn xy_to_uv(xy: DVec2) -> DVec2 {
    DVec2::new(4.0 * xy.x, 6.0 * xy.y) / (-2.0 * xy.x + 12.0 * xy.y + 3.0)
}

fn uv_to_xy(uv: DVec2) -> DVec2 {
    DVec2::new(3.0 * uv.x, 2.0 * uv.y) / (2.0 * uv.x - 8.0 * uv.y + 4.0)
}

/// From linear Rec. 709 to the responses of the cones (Bradford).
const TO_CONES: DMat3 = DMat3::from_cols(
    DVec3::new(0.42272529, 0.05569978, 0.02138264),
    DVec3::new(0.49134532, 0.96153405, 0.08764187),
    DVec3::new(0.02735794, 0.02318381, 0.98050813),
);

/// What the cones say of a light.
fn cones(light: WhiteBalance) -> DVec3 {
    let (kelvins, tint) = (f64::from(light.temperature), f64::from(light.tint));
    let mut uv = xy_to_uv(daylight(kelvins));
    if tint != 0.0 {
        let along = xy_to_uv(daylight(kelvins + 100.0)) - xy_to_uv(daylight(kelvins - 100.0));
        // towards green, so that taking the light for white takes the green out
        let normal = DVec2::new(-along.y, along.x).normalize_or(DVec2::Y);
        uv += normal * (normal.y.signum() * tint * TINT);
    }
    let xy = uv_to_xy(uv);
    let light = DVec3::new(xy.x / xy.y, 1.0, (1.0 - xy.x - xy.y) / xy.y);
    DMat3::from_cols(
        DVec3::new(0.8951, -0.7502, 0.0389),
        DVec3::new(0.2664, 1.7135, -0.0685),
        DVec3::new(-0.1614, 0.0367, 1.0296),
    ) * light
}

/// What linear colours are multiplied by, so that a light becomes the white of the screen (von Kries).
fn white_matrix(light: WhiteBalance) -> DMat3 {
    if light == WhiteBalance::NEUTRAL {
        return DMat3::IDENTITY;
    }
    let gains = cones(WhiteBalance::NEUTRAL) / cones(light);
    TO_CONES.inverse() * DMat3::from_diagonal(gains) * TO_CONES
}

/// The rows of what takes the white balance back, for what has to be seen in its own colours: the screens of cabs.
pub(super) fn colours_back(light: WhiteBalance) -> [glam::Vec4; 3] {
    let matrix = white_matrix(light).inverse().transpose();
    [matrix.x_axis, matrix.y_axis, matrix.z_axis].map(|row| row.as_vec3().extend(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_daylight_is_where_the_tables_have_it() {
        // D50, D55, D65, D75
        for (kelvins, x, y) in [
            (5003.0, 0.34567, 0.35850),
            (5503.0, 0.33242, 0.34743),
            (6504.0, 0.31271, 0.32902),
            (7504.0, 0.29902, 0.31485),
        ] {
            let found = daylight(kelvins);
            assert!(
                (found - DVec2::new(x, y)).abs().max_element() < 4e-4,
                "{kelvins}: {found}"
            );
        }
        let there = DVec2::new(0.31, 0.33);
        assert!((uv_to_xy(xy_to_uv(there)) - there).length() < 1e-12);
    }

    #[test]
    fn a_bluer_white_makes_the_picture_warmer_and_a_tint_moves_the_green() {
        let grey = |white| white_matrix(white) * DVec3::splat(0.5);
        assert_eq!(grey(WhiteBalance::NEUTRAL), DVec3::splat(0.5));
        let warm = grey(WhiteBalance::WARM);
        assert!(warm.x > warm.y && warm.y > warm.z, "{warm}");
        let cold = grey(WhiteBalance {
            temperature: 5000.0,
            tint: 0.0,
        });
        assert!(cold.x < cold.y && cold.y < cold.z, "{cold}");
        for (tint, less) in [(1.0, true), (-1.0, false)] {
            let tinted = grey(WhiteBalance {
                temperature: 6500.0,
                tint,
            });
            assert_eq!(tinted.y < (tinted.x + tinted.z) * 0.5, less, "{tinted}");
        }
        // it is no matter of brightness
        let light = |colour: DVec3| colour.dot(DVec3::new(0.2126, 0.7152, 0.0722));
        assert!((light(warm) - 0.5).abs() < 0.01, "{}", light(warm));
    }
}
