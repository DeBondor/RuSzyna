// SPDX-License-Identifier: MPL-2.0
//! Small scenes drawn without a window, for the tests which look at pixels.
#![allow(dead_code, reason = "each test program takes a part of it")]

use std::sync::OnceLock;

use glam::{DMat4, DVec3, Vec2, Vec3};
use rsz_render::capture::{Offscreen, read_texture};
use rsz_render::frame::Instance;
use rsz_render::material::{MaterialDesc, Role};
use rsz_render::mesh::MeshVertex;
use rsz_render::sky::{Moment, Sky};
use rsz_render::*;

/// The card, or nothing with a message when there is none: a machine without one can't check the pictures.
pub fn gpu() -> Option<Gpu> {
    static GPU: OnceLock<Option<Gpu>> = OnceLock::new();
    GPU.get_or_init(own_gpu).clone()
}

/// The card as nobody else in this program has it, for a test which measures what is held on it.
pub fn own_gpu() -> Option<Gpu> {
    match Gpu::headless(&GpuOptions::default()) {
        Ok(gpu) => {
            println!("drawing on {}", gpu.name());
            Some(gpu)
        }
        Err(error) => {
            println!("SKIPPED, there is no graphics card to draw on: {error}");
            None
        }
    }
}

/// A renderer with a target.
pub struct Stage {
    pub renderer: Renderer,
    pub target: Offscreen,
    pub time: f64,
}

/// Settings in which the brightness of a pixel depends on nothing but what is there.
pub fn plain_settings() -> Settings {
    Settings {
        auto_exposure: false,
        bloom: false,
        upload_bytes: 1 << 30,
        upload_time: f32::INFINITY,
        anti_aliasing: AntiAliasing::None,
        picture: rsz_render::picture::PictureSettings::nothing(),
        ground: rsz_render::ground::GroundSettings::nothing(),
        particles: rsz_render::particles::ParticleSettings::nothing(),
        sky_volume: rsz_render::sky_volume::SkyVolumeSettings::nothing(),
        lamp_effects: rsz_render::lamps::LampEffectSettings::nothing(),
        windscreen: rsz_render::windscreen::WindscreenSettings::nothing(),
        contact: rsz_render::contact::ContactSettings::nothing(),
        rays: rsz_render::RaySettings::nothing(),
        ..Settings::default()
    }
}

/// Noon of a summer day in Poland.
pub fn noon() -> Sky {
    Sky {
        moment: Moment {
            year: 2024,
            month: 6,
            day: 21,
            hours: 10.7,
        },
        ..Sky::default()
    }
}

/// A winter night without the moon.
pub fn night() -> Sky {
    Sky {
        moment: Moment {
            year: 2024,
            month: 1,
            day: 11,
            hours: 22.0,
        },
        ..Sky::default()
    }
}

pub fn at(x: f64, y: f64, z: f64) -> DMat4 {
    DMat4::from_translation(DVec3::new(x, y, z))
}

/// A camera at the origin which looks north: up is up, and west (`+x`) is on the left.
pub fn north() -> Camera {
    Camera::looking_at(DVec3::ZERO, DVec3::Z)
}

/// A rectangle which faces the south, with its middle in the origin.
pub fn plate(half: Vec2) -> (Vec<MeshVertex>, Vec<u32>) {
    let corner = |x: f32, y: f32| MeshVertex {
        position: Vec3::new(-x * half.x, y * half.y, 0.0),
        normal: Vec3::NEG_Z,
        uv: Vec2::new(x * 0.5 + 0.5, y * 0.5 + 0.5),
    };
    (
        vec![
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ],
        vec![0, 1, 2, 0, 2, 3],
    )
}

/// A square of level ground.
pub fn floor(half: f32) -> (Vec<MeshVertex>, Vec<u32>) {
    let corner = |x: f32, z: f32| MeshVertex {
        position: Vec3::new(x, 0.0, z) * half,
        normal: Vec3::Y,
        uv: Vec2::new(x, z),
    };
    (
        vec![
            corner(-1.0, -1.0),
            corner(-1.0, 1.0),
            corner(1.0, 1.0),
            corner(1.0, -1.0),
        ],
        vec![0, 1, 2, 0, 2, 3],
    )
}

impl Stage {
    pub fn new(size: (u32, u32), settings: Settings) -> Option<Self> {
        Some(Self::on(&gpu()?, size, settings))
    }

    /// On a card of the caller's choice.
    pub fn on(gpu: &Gpu, size: (u32, u32), settings: Settings) -> Self {
        Self {
            renderer: Renderer::new(gpu, settings),
            target: Offscreen::new(gpu, size.0, size.1),
            time: 50.0,
        }
    }

    pub fn colour(&mut self, rgba: [u8; 4]) -> MaterialId {
        let texture = self
            .renderer
            .resources
            .texture(&format!("{rgba:?}"), Role::Diffuse);
        self.renderer
            .resources
            .supply_texture(texture, PreparedTexture::plain(rgba));
        let desc = MaterialDesc::of_texture(texture);
        // with an opacity of 0 as the limit, all of it is drawn with the translucent things
        let desc = if rgba[3] < 255 {
            MaterialDesc {
                opacity: Some(0.0),
                ..desc
            }
        } else {
            desc
        };
        self.renderer.resources.material(desc)
    }

    pub fn model(&mut self, name: &str, mesh: (Vec<MeshVertex>, Vec<u32>), material: MaterialId) -> ModelId {
        let mut model = PreparedModel::default();
        model.add_mesh(&mesh.0, &mesh.1, material);
        self.supply(name, model)
    }

    pub fn supply(&mut self, name: &str, model: PreparedModel) -> ModelId {
        let id = self.renderer.resources.model(name);
        self.renderer.resources.supply_model(id, model);
        id
    }

    /// A plate of a colour facing the south.
    pub fn plate(&mut self, half: Vec2, rgba: [u8; 4]) -> ModelId {
        let material = self.colour(rgba);
        self.model(&format!("plate {half} {rgba:?}"), plate(half), material)
    }

    /// Draws the frame once.
    pub fn draw(&mut self, frame: &Frame<'_>) -> Stats {
        self.time += 1.0 / 60.0;
        // no window holds the frames back here: on a busy card hundreds of them would wait, each with its buffers, in some GB
        if ((self.time * 60.0) as u64).is_multiple_of(8) {
            let _ = self.renderer.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        }
        self.renderer.render(
            &Frame {
                time: self.time,
                ..*frame
            },
            &self.target.target(),
        )
    }

    pub fn read(&self) -> Picture {
        let image = self
            .target
            .read(&self.renderer.gpu)
            .expect("the picture is read back");
        Picture {
            width: image.width as usize,
            height: image.height as usize,
            rgba: image.rgba,
        }
    }

    /// Draws the frame until all is on the card, and gives the picture.
    pub fn shoot(&mut self, frame: &Frame<'_>) -> Picture {
        // the sky of another time is waited for only at a cut
        self.draw(&Frame { cut: true, ..*frame });
        self.draw(frame);
        self.draw(frame);
        self.read()
    }

    /// The bytes of a picture of the last frame.
    pub fn layer(&self, view: &wgpu::TextureView, texel: u32) -> Vec<u8> {
        read_texture(&self.renderer.gpu, view.texture(), texel).expect("a layer is read back")
    }

    /// The movement of a pixel in the last frame, in shares of the picture.
    pub fn motion(&self, x: usize, y: usize) -> Vec2 {
        let pictures = self.renderer.pictures().expect("a frame was drawn");
        let (bytes, width) = (
            self.layer(pictures.motion, 4),
            pictures.motion.texture().width() as usize,
        );
        let half = |offset: usize| {
            let index = (y * width + x) * 4 + offset;
            half_float(u16::from_le_bytes([bytes[index], bytes[index + 1]]))
        };
        Vec2::new(half(0), half(2))
    }
}

/// A number of 16 bits.
pub fn half_float(bits: u16) -> f32 {
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let (exponent, fraction) = (i32::from(bits >> 10 & 31), f32::from(bits & 1023) / 1024.0);
    match exponent {
        0 => sign * fraction * 2_f32.powi(-14),
        31 => f32::NAN,
        _ => sign * (1.0 + fraction) * 2_f32.powi(exponent - 15),
    }
}

/// What came out, the top row first.
#[derive(Clone, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl Picture {
    /// Red, green and blue of a pixel.
    pub fn pixel(&self, x: usize, y: usize) -> [i32; 3] {
        let index = (y * self.width + x) * 4;
        [0, 1, 2].map(|channel| i32::from(self.rgba[index + channel]))
    }

    pub fn middle(&self) -> [i32; 3] {
        self.pixel(self.width / 2, self.height / 2)
    }

    pub fn brightness(&self, x: usize, y: usize) -> i32 {
        self.pixel(x, y).iter().sum()
    }

    /// Average brightness of a part.
    pub fn average(&self, x: std::ops::Range<usize>, y: std::ops::Range<usize>) -> f32 {
        let count = (x.len() * y.len()) as f32;
        y.flat_map(|y| x.clone().map(move |x| (x, y)))
            .map(|(x, y)| self.brightness(x, y) as f32)
            .sum::<f32>()
            / count
    }

    /// The largest difference of a channel of a pixel.
    pub fn difference(&self, other: &Self) -> i32 {
        assert_eq!((self.width, self.height), (other.width, other.height));
        self.rgba
            .iter()
            .zip(&other.rgba)
            .map(|(a, b)| (i32::from(*a) - i32::from(*b)).abs())
            .max()
            .unwrap_or(0)
    }

    /// How many pixels differ by more than this.
    pub fn changed(&self, other: &Self, by: i32) -> usize {
        let differs = |(a, b): (&[u8; 4], &[u8; 4])| {
            a.iter()
                .zip(b)
                .any(|(a, b)| (i32::from(*a) - i32::from(*b)).abs() > by)
        };
        self.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(other.rgba.as_chunks::<4>().0)
            .filter(|&pair| differs(pair))
            .count()
    }

    pub fn save(&self, name: &str) {
        if let Ok(folder) = std::env::var("RSZ_RENDER_PICTURES") {
            let image = rsz_texture::Image {
                width: self.width as u32,
                height: self.height as u32,
                rgba: self.rgba.clone(),
            };
            let path = std::path::Path::new(&folder).join(format!("{name}.png"));
            std::fs::write(path, image.to_png().expect("a PNG")).expect("the picture is written");
        }
    }
}

pub fn is_red([r, g, b]: [i32; 3]) -> bool {
    r > 2 * g.max(b) && r > 60
}

pub fn is_green([r, g, b]: [i32; 3]) -> bool {
    2 * g > 3 * r.max(b) && g > 60
}

pub fn is_blue([r, g, b]: [i32; 3]) -> bool {
    2 * b > 3 * r.max(g) && b > 60
}

/// A thing in the open.
pub fn thing(id: u64, model: ModelId, place: DMat4) -> Instance {
    Instance::new(id, model, place)
}
