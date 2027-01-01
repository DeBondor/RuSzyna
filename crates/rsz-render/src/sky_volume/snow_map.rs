// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/snowwakefield.cpp, rendering/common/snowwakefield.h
//! A map around the camera of the snow which hangs in the air, for the cells of the fog. Red: extinction at the ground; green and
//! blue: the heights of its top over the rails and of the rails, times alpha: how much of the texel is covered.

use glam::{DVec3, Vec4};

use crate::gpu::Gpu;
use crate::targets::{COLOUR, TEXTURE};

use super::snow_haze::{Cloud, SnowHaze};

/// Side of the map, metres, for any number of texels.
const SIDE: f64 = 768.0;
/// Texels the camera may get from the middle before the map is laid around it again, and metres up or down.
const DRIFT_TEXELS: f64 = 24.0;
const DRIFT_HEIGHT: f64 = 48.0;
/// The least radius of a slice, texels: a narrower one would come and go between them.
const LEAST_RADIUS: f32 = 1.6;
/// Metres by which one sees farther before the map is made again for it.
const SIGHT_STEP: f64 = 2.0;
/// Share of the map the haze fades out over at its edge, and how much it billows.
const EDGE: f32 = 0.06;
const BILLOWS: f32 = 0.55;

/// A part of the map: its first column and row, and those past it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Part {
    from: [usize; 2],
    to: [usize; 2],
}

impl Part {
    fn is_empty(&self) -> bool {
        self.from[0] >= self.to[0] || self.from[1] >= self.to[1]
    }

    fn with(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        Self {
            from: std::array::from_fn(|axis| self.from[axis].min(other.from[axis])),
            to: std::array::from_fn(|axis| self.to[axis].max(other.to[axis])),
        }
    }
}

/// The map before it goes to the card.
#[derive(Debug)]
struct Sheet {
    side: usize,
    /// Of a texel, metres.
    texel: f64,
    /// The corner with the least `x` and `z`, at the height the heights are from.
    corner: DVec3,
    /// Sums of the weights, and of the weighted densities, tops and heights of the rails. Zeros between two uses.
    sums: Vec<[f32; 4]>,
    /// The columns of each row which something reaches.
    rows: Vec<[usize; 2]>,
}

impl Sheet {
    fn new(side: usize) -> Self {
        Self {
            side,
            texel: SIDE / side as f64,
            corner: DVec3::ZERO,
            sums: vec![[0.0; 4]; side * side],
            rows: vec![[side, 0]; side],
        }
    }

    /// Lays it around the camera, on whole texels, so that the haze doesn't crawl over them.
    fn lay(&mut self, camera: DVec3) {
        let snap = |value: f64| ((value - 0.5 * SIDE) / self.texel).floor() * self.texel;
        self.corner = DVec3::new(snap(camera.x), camera.y.floor(), snap(camera.z));
    }

    fn strayed(&self, camera: DVec3) -> bool {
        let off = camera - self.corner - DVec3::new(0.5 * SIDE, 0.0, 0.5 * SIDE);
        off.x.abs().max(off.z.abs()) > DRIFT_TEXELS * self.texel || off.y.abs() > DRIFT_HEIGHT
    }

    /// Adds a slice; gives the part it reaches.
    fn add(&mut self, cloud: &Cloud) -> Part {
        let at = cloud.centre - self.corner;
        let (u, v) = ((at.x / self.texel) as f32, (at.z / self.texel) as f32);
        let radius = (cloud.radius / self.texel as f32).max(LEAST_RADIUS);
        // a number below 0 becomes 0
        let low = |middle: f32| (middle - radius).floor() as usize;
        let high = |middle: f32| ((middle + radius).ceil() as usize).min(self.side);
        let part = Part {
            from: [low(u), low(v)],
            to: [high(u), high(v)],
        };
        if part.is_empty() {
            return Part::default();
        }
        let scale = 1.0 / (radius * radius);
        for row in part.from[1]..part.to[1] {
            let dv = row as f32 + 0.5 - v;
            let reached = &mut self.rows[row];
            *reached = [reached[0].min(part.from[0]), reached[1].max(part.to[0])];
            let first = row * self.side;
            let texels = &mut self.sums[first + part.from[0]..first + part.to[0]];
            for (column, sum) in (part.from[0]..).zip(texels) {
                let du = column as f32 + 0.5 - u;
                let share = 1.0 - (du * du + dv * dv) * scale;
                if share > 0.0 {
                    let weight = share * share;
                    let values = [1.0, cloud.density, cloud.top, at.y as f32];
                    for (to, value) in sum.iter_mut().zip(values) {
                        *to += weight * value;
                    }
                }
            }
        }
        part
    }

    /// What the shader reads of `filled`, in the rows of `given`, which holds it; the sums are zeros again afterwards.
    fn take(&mut self, filled: Part, given: Part) -> Vec<[u16; 4]> {
        let width = given.to[0] - given.from[0];
        let mut made = vec![[0; 4]; width * (given.to[1] - given.from[1])];
        for row in filled.from[1]..filled.to[1] {
            let [from, to] = std::mem::replace(&mut self.rows[row], [self.side, 0]);
            if from >= to {
                continue;
            }
            let sums = &mut self.sums[row * self.side + from..row * self.side + to];
            let first = (row - given.from[1]) * width + from - given.from[0];
            for (sum, texel) in sums.iter_mut().zip(&mut made[first..]) {
                let [weight, density, top, base] = std::mem::take(sum);
                if weight > 1e-4 {
                    // along a track the weights add up to more than 1, so the haze is even there and fades to its sides and ends
                    let cover = weight.min(1.0);
                    let share = cover / weight;
                    *texel = [density * share, top * share, base * share, cover].map(half);
                }
            }
        }
        made
    }
}

/// A number as a half, without rounding, the tiny ones and the endless ones.
fn half(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = (bits >> 16 & 0x8000) as u16;
    match (bits >> 23 & 0xff) as i32 - 112 {
        ..=0 => sign,
        31.. => sign | 0x7bff,
        exponent => sign | (exponent as u16) << 10 | (bits >> 13 & 0x3ff) as u16,
    }
}

/// The map on the card.
#[derive(Debug)]
pub(super) struct SnowMap {
    pub view: wgpu::TextureView,
    sheet: Sheet,
    /// The part of the texture which isn't zeros.
    held: Part,
    /// The haze it was made of, and how far one saw.
    made: Option<(u64, f64)>,
}

impl SnowMap {
    pub fn new(gpu: &Gpu, side: u32) -> Self {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("snow in the air"),
            size: wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 1,
            },
            format: COLOUR,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            ..TEXTURE
        });
        Self {
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
            sheet: Sheet::new(side as usize),
            held: Part::default(),
            made: None,
        }
    }

    pub fn side(&self) -> u32 {
        self.sheet.side as u32
    }

    /// Goes on to the haze of a frame; `sight`: metres one sees at most.
    pub fn update(&mut self, gpu: &Gpu, haze: &SnowHaze, camera: DVec3, sight: f64) {
        let strayed = self.made.is_none() || self.sheet.strayed(camera);
        let same =
            |(version, saw): (u64, f64)| version == haze.version() && (saw - sight).abs() <= SIGHT_STEP;
        if !strayed && self.made.is_some_and(same) {
            return;
        }
        if strayed {
            self.sheet.lay(camera);
        }
        self.made = Some((haze.version(), sight));
        let mut filled = Part::default();
        let spread = 2.0 * self.sheet.texel;
        for cloud in haze.clouds() {
            let away = (cloud.centre - camera).with_y(0.0).length();
            if away - f64::from(cloud.radius) - spread < sight {
                filled = filled.with(self.sheet.add(&cloud));
            }
        }
        // where the haze is, and where it was and is no more
        let given = self.held.with(filled);
        if given.is_empty() {
            return;
        }
        let texels = self.sheet.take(filled, given);
        let [width, height] = [0, 1].map(|axis| (given.to[axis] - given.from[axis]) as u32);
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: self.view.texture(),
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: given.from[0] as u32,
                    y: given.from[1] as u32,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&texels),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(8 * width),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.held = filled;
    }

    /// There is snow on the map.
    pub fn is_there(&self) -> bool {
        !self.held.is_empty()
    }

    /// `snow_place` and `snow_more` of the shader.
    pub fn numbers(&self, camera: DVec3) -> [Vec4; 2] {
        if !self.is_there() {
            return [Vec4::ZERO; 2];
        }
        let middle = self.sheet.corner + DVec3::new(0.5 * SIDE, 0.0, 0.5 * SIDE) - camera;
        let middle = middle.as_vec3();
        [
            Vec4::new(middle.x, middle.z, middle.y, (1.0 / SIDE) as f32),
            Vec4::new(EDGE, BILLOWS, 0.0, 0.0),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(half: u16) -> f32 {
        let sign = if half & 0x8000 == 0 { 1.0 } else { -1.0 };
        let exponent = i32::from(half >> 10 & 31);
        if exponent == 0 {
            return 0.0;
        }
        sign * (1.0 + f32::from(half & 0x3ff) / 1024.0) * 2f32.powi(exponent - 15)
    }

    #[test]
    fn halves_are_the_numbers_they_were() {
        for value in [0.0, 1.0, -2.5, 0.0123, 48.7, 1000.0] {
            let back = whole(half(value));
            assert!((back - value).abs() <= value.abs() / 1000.0, "{value} {back}");
        }
        assert_eq!(whole(half(1e9)), 65504.0);
        assert_eq!(whole(half(1e-9)), 0.0);
    }

    fn cloud(x: f64, z: f64) -> Cloud {
        Cloud {
            centre: DVec3::new(x, 102.0, z),
            radius: 8.0,
            top: 4.0,
            density: 0.1,
        }
    }

    #[test]
    fn the_slices_of_a_track_make_an_even_haze() {
        let mut sheet = Sheet::new(256);
        sheet.lay(DVec3::new(1000.0, 100.0, -500.0));
        let along = (-40..=40).map(|step| cloud(1000.0, -500.0 + 2.5 * f64::from(step)));
        let filled = along.fold(Part::default(), |part, cloud| part.with(sheet.add(&cloud)));
        let texels = sheet.take(filled, filled);
        let width = filled.to[0] - filled.from[0];
        let at = |x: f64, z: f64| {
            let cell = |value: f64| (value / 3.0).floor() as usize;
            let (column, row) = (cell(x - sheet.corner.x), cell(z - sheet.corner.z));
            texels[(row - filled.from[1]) * width + column - filled.from[0]].map(whole)
        };
        for z in [-550.0, -500.0, -430.0] {
            let [density, top, base, cover] = at(1000.0, z);
            assert!(
                (density - 0.1).abs() < 1e-3 && (top - 4.0).abs() < 1e-2,
                "{density} {top}"
            );
            assert!((base - 2.0).abs() < 1e-2 && cover == 1.0, "{base} {cover}");
        }
        let [density, top, _, cover] = at(1006.5, -500.0);
        assert!(
            density < 0.05 && (top / cover - 4.0).abs() < 0.05,
            "{density} {top} {cover}"
        );
        assert!(
            sheet.sums.iter().all(|sum| *sum == [0.0; 4]),
            "clean for the next use"
        );
        assert!(sheet.rows.iter().all(|row| *row == [256, 0]));
    }

    #[test]
    fn what_lies_beyond_the_map_is_left_out() {
        let mut sheet = Sheet::new(256);
        sheet.lay(DVec3::ZERO);
        for (x, z) in [(-500.0, 0.0), (500.0, 0.0), (0.0, 9e9), (0.0, -9e9)] {
            assert!(sheet.add(&cloud(x, z)).is_empty());
        }
        // half over the edge
        let part = sheet.add(&cloud(-384.0, 383.0));
        assert!(
            !part.is_empty() && part.from[0] == 0 && part.to[1] == 256,
            "{part:?}"
        );
    }

    #[test]
    fn the_map_waits_for_the_camera() {
        let mut sheet = Sheet::new(256);
        sheet.lay(DVec3::new(10.0, 200.0, 10.0));
        assert!(!sheet.strayed(DVec3::new(70.0, 220.0, 10.0)));
        assert!(sheet.strayed(DVec3::new(90.0, 200.0, 10.0)));
        assert!(sheet.strayed(DVec3::new(10.0, 260.0, 10.0)));
    }

    /// A train of 200 m which went through the whole map at 30 m/s: what the processor does for it in a frame.
    #[test]
    #[ignore = "measures"]
    fn what_a_frame_costs_the_processor() {
        use super::super::snow_haze::Stir;
        use glam::{Vec2, Vec3};
        let mut haze = SnowHaze::default();
        let train = |frame: i32| -> Vec<Stir> {
            let cars = (0..10).map(|number| Stir {
                middle: DVec3::new(f64::from(frame - 900) * 0.5 + f64::from(number) * 20.0, 0.0, 10.0),
                front: Vec3::X,
                speed: 30.0,
                size: Vec3::new(20.0, 3.0, 4.0),
                strength: 1.0,
            });
            cars.collect()
        };
        for frame in 0..900 {
            haze.step(&train(frame), Vec2::ZERO, 1.0 / 60.0);
        }
        for side in [256, 512] {
            let mut sheet = Sheet::new(side);
            sheet.lay(DVec3::ZERO);
            let (mut steps, mut maps) = (Vec::new(), Vec::new());
            for frame in 900..1100 {
                let start = std::time::Instant::now();
                haze.step(&train(frame), Vec2::ZERO, 1.0 / 60.0);
                steps.push(start.elapsed());
                let start = std::time::Instant::now();
                let filled = haze
                    .clouds()
                    .fold(Part::default(), |part, cloud| part.with(sheet.add(&cloud)));
                assert!(!sheet.take(filled, filled).is_empty());
                maps.push(start.elapsed());
            }
            steps.sort();
            maps.sort();
            println!(
                "map of {side}: the haze {:?}, its map {:?}",
                steps[100], maps[100]
            );
        }
    }
}
