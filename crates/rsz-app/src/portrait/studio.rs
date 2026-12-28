// SPDX-License-Identifier: MPL-2.0
//! The studio: a camera so far away that nothing gets smaller with the distance, soft light which is the same for every vehicle, and a
//! wall behind it which is white in one shot and black in the other.

use std::sync::Arc;

use rsz_core::glam::{DMat4, DVec3, Vec2, Vec3, Vec4};
use rsz_model::{Geometry, Kind, Model, Submodel, Vertex};
use rsz_render::capture::{CaptureError, Offscreen, read_texture};
use rsz_render::contact::ContactSettings;
use rsz_render::frame::{Fog, Instance, Lamp, Shade, SubmodelState};
use rsz_render::ground::GroundSettings;
use rsz_render::lamps::LampEffectSettings;
use rsz_render::material::{Features, MaterialDesc, ModelMaterials};
use rsz_render::mesh::PrepareOptions;
use rsz_render::particles::ParticleSettings;
use rsz_render::picture::PictureSettings;
use rsz_render::sky::Sky;
use rsz_render::sky_volume::SkyVolumeSettings;
use rsz_render::windscreen::WindscreenSettings;
use rsz_render::{AntiAliasing, Camera, Frame, Gpu, ModelId, PreparedModel, Renderer, Settings, TextureId};

use super::matte::{Reading, Shot, cut_out};

/// The camera is so far from the middle of the vehicle, metres. The parts of a side which are half a metre deeper than the others are
/// less than a third of a pixel out of their place at the ends of a coach.
const AWAY: f64 = 950.0;
/// The wall behind the vehicle is, metres.
const WALL: f32 = 40.0;
/// The lamps are, metres.
const LAMPS: f64 = 90.0;
/// The light from all sides, the key light and the fill light on a wall turned to the camera. Together 1.
const SHARES: [f32; 3] = [0.40, 0.44, 0.16];
/// The most bytes of textures and models on the card. Over it the renderer takes large textures at half their size, so the studio is tidied
/// long before.
const ON_CARD: u64 = 1024 << 20;
/// Frames in which nothing but the wall is seen, at most, until the renderer lets go of all the rest.
const MOST_IDLE: usize = 200;
/// Frames drawn at most while textures and models get to the card.
const MOST_FRAMES: usize = 60;

/// The darkest colours get so much more light under the frame and above it. Bogies are black, in the shade and full of detail; a black
/// roof is only black.
const LIFTS: [f32; 2] = [2.4, 0.3];
/// The first holds up to this height over the rail and the second from that one on, metres.
const LIT: [f32; 2] = [0.95, 1.35];

/// Where the parts of the key light are, as seen from the vehicle: towards the camera, up, and to the left in the picture. It is a wide
/// one, so what stands out has soft shadows.
const KEY: [[f64; 3]; 6] = [
    [1.0, 1.05, 0.55],
    [1.0, 1.35, 0.20],
    [1.0, 0.80, 0.85],
    [1.0, 1.70, 0.60],
    [1.0, 1.10, -0.10],
    [1.0, 0.65, 0.35],
];
/// The fill light, for what is under the frame.
const FILL: [[f64; 3]; 2] = [[1.0, 0.0, -0.45], [1.0, -0.22, 0.3]];

/// What is seen: a part of the plane along the track, metres from the middle of the vehicle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framing {
    /// From the middle of the vehicle to the middle of the picture, to the right.
    pub right: f64,
    /// Height of its middle over the rail.
    pub up: f64,
    /// Its size.
    pub size: [f64; 2],
    /// The size in pixels.
    pub pixels: [u32; 2],
    /// Each pixel is made of so many by so many.
    pub finer: u32,
}

/// The studio with its lamps lit.
pub struct Studio {
    /// The card.
    pub gpu: Gpu,
    /// The renderer.
    pub renderer: Renderer,
    wall: ModelId,
    canvases: [TextureId; 2],
    card: ModelId,
    lamps: Vec<Lamp>,
    reading: Reading,
}

fn settings() -> Settings {
    Settings {
        anti_aliasing: AntiAliasing::None,
        shadow_cascades: 0,
        lamp_shadows: 0,
        reflections: true,
        clouds: false,
        beams: false,
        bloom: false,
        auto_exposure: false,
        anisotropy: 16,
        detail_distance: 20.0,
        smallest: 0.0,
        precipitation: 0,
        stars: 0,
        upload_bytes: 1 << 30,
        upload_time: f32::INFINITY,
        memory_budget: ON_CARD,
        picture: PictureSettings {
            occlusion_directions: 4,
            occlusion_steps: 8,
            occlusion_radius: 1.0,
            ..PictureSettings::nothing()
        },
        sky_volume: SkyVolumeSettings::nothing(),
        particles: ParticleSettings::nothing(),
        ground: GroundSettings::nothing(),
        lamp_effects: LampEffectSettings::nothing(),
        windscreen: WindscreenSettings::nothing(),
        contact: ContactSettings {
            steps: 0,
            lamp_steps: 32,
            lamps: 8,
            length: 0.9,
            range: 1000.0,
        },
        ..Settings::default()
    }
}

/// A rectangle which faces the camera, with its middle in the origin.
fn plate(half: Vec2) -> Model {
    let corner = |z: f32, y: f32| Vertex {
        position: Vec3::new(0.0, y * half.y, z * half.x),
        normal: Vec3::X,
        uv: Vec2::new(0.5 - z * 0.5, y * 0.5 + 0.5),
        tangent: Vec4::new(0.0, 0.0, -1.0, 1.0),
    };
    let corners = vec![
        corner(1.0, -1.0),
        corner(-1.0, -1.0),
        corner(-1.0, 1.0),
        corner(1.0, 1.0),
    ];
    let mut model = Model::default();
    // seen from both sides, whichever is the front one
    let sides = vec![0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2];
    if let Some(geometry) = Geometry::new(corners, Some(sides)) {
        model.add(None, Submodel::new("plate", Kind::Mesh(geometry)));
    }
    model
}

fn lamps(places: &[[f64; 3]], strength: f32, casts: bool) -> impl Iterator<Item = Lamp> {
    let each = strength / places.len() as f32;
    places.iter().map(move |place| {
        let way = DVec3::from(*place).normalize();
        Lamp {
            // so that all of them give a wall turned to the camera the same light
            colour: Vec3::splat(each * (LAMPS * LAMPS / way.x) as f32),
            position: way * LAMPS + DVec3::Y * 2.0,
            radius: 6.0,
            range: 2000.0,
            shadows: casts,
            ..Lamp::default()
        }
    })
}

fn frame<'f>(camera: Camera, instances: &'f [Instance], lamps: &'f [Lamp]) -> Frame<'f> {
    Frame {
        camera,
        sky: Sky {
            overcast: 1.0,
            ..Sky::default()
        },
        fog: Fog {
            visibility: 1e8,
            ground: None,
            level: 0.0,
        },
        shade: Shade { sun: 0.0, sky: 1.0 },
        instances,
        lamps,
        // the pictures have nothing to do with each other
        cut: true,
        ..Frame::default()
    }
}

/// How much more light the darkest colours get at a height over the rail.
fn lift_at(height: f32) -> f32 {
    let up = ((height - LIT[0]) / (LIT[1] - LIT[0])).clamp(0.0, 1.0);
    LIFTS[0] + (LIFTS[1] - LIFTS[0]) * up * up * (3.0 - 2.0 * up)
}

impl Framing {
    fn camera(&self) -> Camera {
        let middle = DVec3::new(0.0, self.up, -self.right);
        let half = Vec2::new(self.size[0] as f32, self.size[1] as f32) * 0.5;
        Camera {
            fov: 2.0 * (half.y / AWAY as f32).atan(),
            aspect: Some(half.x / half.y),
            near: 100.0,
            ..Camera::looking_at(middle + DVec3::X * AWAY, middle)
        }
    }

    fn drawn(&self) -> (u32, u32) {
        (self.pixels[0] * self.finer, self.pixels[1] * self.finer)
    }
}

/// The average of the middle of a shot.
fn middle_of(bytes: &[u8], width: usize) -> [f32; 3] {
    let shot = Shot { bytes, width };
    let height = bytes.len() / (width * 8).max(1);
    let (columns, rows) = (width / 4..width - width / 4, height / 4..height - height / 4);
    shot.average(columns, rows)
}

impl Studio {
    /// Lights the lamps and measures what they give.
    pub fn open(gpu: Gpu) -> Result<Self, CaptureError> {
        let mut renderer = Renderer::new(&gpu, settings());
        let resources = &mut renderer.resources;
        let options = PrepareOptions::default();
        let nothing = ModelMaterials::default();
        let wall = resources.model("portrait|wall");
        let half = Vec2::splat(200.0);
        resources.supply_model(wall, PreparedModel::new(&plate(half), &nothing, &options));
        let white = resources.material(MaterialDesc {
            features: Features::COLOURED | Features::MATTE,
            colour: Some(Vec4::ONE),
            ..MaterialDesc::default()
        });
        let mut own = PreparedModel::default();
        let corner = |z: f32, y: f32| rsz_render::mesh::MeshVertex {
            position: Vec3::new(0.0, y, z),
            normal: Vec3::X,
            uv: Vec2::ZERO,
        };
        let corners = [
            corner(2.0, -2.0),
            corner(-2.0, -2.0),
            corner(-2.0, 2.0),
            corner(2.0, 2.0),
        ];
        own.add_mesh(&corners, &[0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2], white);
        let card = resources.model("portrait|card");
        resources.supply_model(card, own);
        let canvases = [u8::MAX, 0].map(|light| {
            let canvas = resources.canvas(4, 4);
            let texels = [light, light, light, u8::MAX].repeat(16);
            resources.paint(canvas, &texels);
            canvas
        });
        let mut studio = Self {
            gpu,
            renderer,
            wall,
            canvases,
            card,
            lamps: Vec::new(),
            reading: Reading {
                white: [1.0; 3],
                black: [0.0; 3],
                gain: [1.0; 3],
            },
        };
        studio.measure()?;
        Ok(studio)
    }

    /// Finds out how bright the walls are, and sets the lamps and the exposure so that a white card shows white, without any tint.
    fn measure(&mut self) -> Result<(), CaptureError> {
        let framing = Framing {
            right: 0.0,
            up: 2.0,
            size: [1.6, 0.9],
            pixels: [32, 18],
            finer: 1,
        };
        let width = framing.pixels[0] as usize;
        let middle = |studio: &mut Self, things: &[Instance], wall: usize| {
            let bytes = studio.shoot(&framing, things, wall)?;
            Ok::<_, CaptureError>(middle_of(&bytes, width))
        };
        self.settle(&framing, &[]);
        let (white, black) = (middle(self, &[], 0)?, middle(self, &[], 1)?);
        let place = DMat4::from_translation(DVec3::Y * 2.0);
        let card = [Instance::new(2, self.card, place)];
        self.settle(&framing, &card);
        let around = middle(self, &card, 1)?;
        let light = |colour: [f32; 3]| {
            let own = [0, 1, 2].map(|channel| colour[channel] - black[channel]);
            own[0] * 0.2126 + own[1] * 0.7152 + own[2] * 0.0722
        };
        let whole = (light(around) / SHARES[0]).max(1e-3);
        self.lamps = lamps(&KEY, whole * SHARES[1], true)
            .chain(lamps(&FILL, whole * SHARES[2], false))
            .collect();
        let lit = middle(self, &card, 1)?;
        self.reading = Reading {
            white,
            black,
            gain: [0, 1, 2].map(|channel| 1.0 / (lit[channel] - black[channel]).max(1e-3)),
        };
        tracing::debug!("the studio: {:?}, around {around:?}, lit {lit:?}", self.reading);
        Ok(())
    }

    fn with_wall(&self, things: &[Instance], wall: usize) -> Vec<Instance> {
        let place = DMat4::from_translation(DVec3::NEG_X * f64::from(WALL));
        let state = SubmodelState {
            submodel: 0,
            screen: self.canvases.get(wall).copied(),
            ..SubmodelState::default()
        };
        let wall = Instance {
            states: Arc::from([state]),
            shadows: false,
            ..Instance::new(1, self.wall, place)
        };
        std::iter::once(wall).chain(things.iter().cloned()).collect()
    }

    /// Draws once without looking at the picture, so that the renderer finds out what it lacks.
    pub fn look(&mut self, framing: &Framing, things: &[Instance]) {
        let things = self.with_wall(things, 0);
        let (width, height) = framing.drawn();
        let target = Offscreen::new(&self.gpu, width, height);
        let frame = frame(framing.camera(), &things, &self.lamps);
        self.renderer.render(&frame, &target.target());
    }

    /// Bytes on the card: of textures and of models.
    pub fn on_card(&self) -> [u64; 2] {
        let holdings = self.renderer.resources.holdings();
        [holdings.texture_bytes, holdings.model_bytes]
    }

    /// Lets go of the vehicles on the card when all of it is more than so many bytes. They are asked for again when they are seen.
    pub fn make_room(&mut self, most: u64) {
        let held = |studio: &Self| studio.on_card().iter().sum::<u64>();
        let before = held(self);
        if before <= most {
            return;
        }
        let usual = self.renderer.settings().clone();
        self.renderer.set_settings(Settings {
            memory_budget: 0,
            ..usual.clone()
        });
        let framing = Framing {
            right: 0.0,
            up: 2.0,
            size: [1.6, 0.9],
            pixels: [32, 18],
            finer: 1,
        };
        for _ in 0..MOST_IDLE {
            self.look(&framing, &[]);
            if held(self) < before.min(most.max(1 << 20)) / 2 {
                break;
            }
        }
        self.renderer.set_settings(usual);
        // it takes textures whole again
        self.look(&framing, &[]);
        tracing::debug!(
            "{} MB of {} MB left the card",
            (before - held(self)) >> 20,
            before >> 20
        );
    }

    /// Draws until all which was given is on the card.
    fn settle(&mut self, framing: &Framing, things: &[Instance]) {
        for _ in 0..MOST_FRAMES {
            self.look(framing, things);
            if !self.renderer.resources.holdings().busy {
                return;
            }
        }
    }

    fn shoot(
        &mut self,
        framing: &Framing,
        things: &[Instance],
        wall: usize,
    ) -> Result<Vec<u8>, CaptureError> {
        let things = self.with_wall(things, wall);
        let (width, height) = framing.drawn();
        let target = Offscreen::new(&self.gpu, width, height);
        let frame = frame(framing.camera(), &things, &self.lamps);
        self.renderer.render(&frame, &target.target());
        let pictures = self.renderer.pictures().ok_or(CaptureError::Mapping)?;
        read_texture(&self.gpu, pictures.colour.texture(), 8)
    }

    /// The picture of some things without anything behind them.
    pub fn picture(
        &mut self,
        framing: &Framing,
        things: &[Instance],
    ) -> Result<rsz_texture::Image, CaptureError> {
        let white = self.shoot(framing, things, 0)?;
        let black = self.shoot(framing, things, 1)?;
        let width = framing.drawn().0 as usize;
        let shot = |bytes| Shot { bytes, width };
        let metres = framing.size[1] / f64::from(framing.pixels[1].max(1));
        let top = framing.up + framing.size[1] * 0.5;
        let lift = |row: usize| lift_at((top - row as f64 * metres) as f32);
        let finer = framing.finer as usize;
        cut_out(shot(&white), shot(&black), finer, &self.reading, lift).ok_or(CaptureError::Mapping)
    }

    /// The longest side of a picture the card can draw, pixels.
    pub fn largest(&self) -> u32 {
        self.gpu.device.limits().max_texture_dimension_2d.min(8192)
    }

    /// Where a vehicle is put: with its front to the left, or turned.
    pub fn place(turned: bool) -> DMat4 {
        if turned {
            DMat4::from_rotation_y(std::f64::consts::PI)
        } else {
            DMat4::IDENTITY
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_under_the_frame_gets_much_light() {
        assert_eq!(lift_at(0.0), LIFTS[0]);
        assert!((lift_at(3.0) - LIFTS[1]).abs() < 1e-5);
        let steps: Vec<f32> = (0..300).map(|step| lift_at(step as f32 * 0.01)).collect();
        assert!(
            steps
                .windows(2)
                .all(|pair| pair[1] <= pair[0] && pair[0] - pair[1] < 0.1)
        );
    }

    #[test]
    fn the_camera_sees_what_is_framed() {
        let framing = Framing {
            right: 1.0,
            up: 2.0,
            size: [16.0, 4.0],
            pixels: [640, 160],
            finer: 4,
        };
        let camera = framing.camera();
        assert_eq!(camera.aspect, Some(4.0));
        assert!((2.0 * AWAY * f64::from(camera.fov * 0.5).tan() - 4.0).abs() < 1e-3);
        assert_eq!(framing.drawn(), (2560, 640));
    }
}
