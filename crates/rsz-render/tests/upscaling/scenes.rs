// SPDX-License-Identifier: MPL-2.0
//! Moving scenes which are hard for an upscaler.

use glam::{DVec3, Vec2, Vec3, Vec4};
use rsz_render::frame::{Instance, Weather, Wire};
use rsz_render::material::{MaterialDesc, Role};
use rsz_render::mesh::MeshVertex;
use rsz_render::overlay::Overlay;
use rsz_render::*;

use crate::common::*;

/// What is hard for an upscaler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    /// Wires over a line, seen from a train.
    Wires,
    /// A fence of thin bars and one of holes in a texture, passed by.
    Fence,
    /// A train which passes behind poles.
    Train,
    /// The same in the rain.
    Rain,
    /// Text on a screen, from a swaying seat.
    Text,
}

pub const SUBJECTS: [Subject; 5] = [
    Subject::Wires,
    Subject::Fence,
    Subject::Train,
    Subject::Rain,
    Subject::Text,
];

/// Things and where they are at a time.
pub struct World {
    subject: Subject,
    still: Vec<Instance>,
    train: Option<ModelId>,
    wires: Vec<Wire>,
}

/// A box with the texture `uv` times a metre.
fn block(low: Vec3, high: Vec3, uv: f32) -> (Vec<MeshVertex>, Vec<u32>) {
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    let (centre, half) = ((low + high) * 0.5, (high - low) * 0.5);
    for (normal, side) in [
        (Vec3::X, Vec3::NEG_Z),
        (Vec3::NEG_X, Vec3::Z),
        (Vec3::Z, Vec3::X),
        (Vec3::NEG_Z, Vec3::NEG_X),
        (Vec3::Y, Vec3::X),
        (Vec3::NEG_Y, Vec3::X),
    ] {
        let up = normal.cross(side);
        let base = vertices.len() as u32;
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let size = Vec2::new((side * half).length(), (up * half).length());
            vertices.push(MeshVertex {
                position: centre + (normal + side * x + up * y) * half,
                normal,
                uv: Vec2::new(x, -y) * size * uv,
            });
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|corner| base + corner));
    }
    (vertices, indices)
}

/// Texels by their place.
fn painted(stage: &mut Stage, name: &str, side: u32, texel: impl Fn(u32, u32) -> [u8; 4]) -> MaterialId {
    let texture = stage.renderer.resources.texture(name, Role::Diffuse);
    let rgba = (0..side * side)
        .flat_map(|index| texel(index % side, index / side))
        .collect();
    let made = PreparedTexture::of_rgba(side, side, rgba).expect("as many texels as it has");
    stage.renderer.resources.supply_texture(texture, made);
    stage
        .renderer
        .resources
        .material(MaterialDesc::of_texture(texture))
}

impl World {
    /// The things of a subject.
    pub fn new(stage: &mut Stage, subject: Subject) -> Self {
        let mut world = Self {
            subject,
            still: Vec::new(),
            train: None,
            wires: Vec::new(),
        };
        let grass = painted(stage, "grass", 256, |x, y| {
            let noise =
                (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263)).wrapping_mul(1_274_126_177) >> 24;
            [
                70 + noise as u8 / 6,
                95 + noise as u8 / 4,
                45 + noise as u8 / 8,
                255,
            ]
        });
        let (mut vertices, indices) = floor(400.0);
        for vertex in &mut vertices {
            vertex.uv *= 100.0;
        }
        let ground = stage.model("ground", (vertices, indices), grass);
        world.still.push(thing(1, ground, at(0.0, 0.0, 0.0)));
        let dark = stage.colour([60, 62, 66, 255]);
        let post = stage.model(
            "post",
            block(Vec3::new(-0.12, 0.0, -0.12), Vec3::new(0.12, 7.5, 0.12), 1.0),
            dark,
        );
        match subject {
            Subject::Wires => {
                for index in 0..12_u32 {
                    let ahead = 20.0 + 45.0 * f64::from(index);
                    world
                        .still
                        .push(thing(10 + u64::from(index), post, at(4.0, 0.0, ahead)));
                    world
                        .still
                        .push(thing(40 + u64::from(index), post, at(-4.0, 0.0, ahead)));
                }
                for (side, top) in [
                    (0.0, 5.6),
                    (0.0, 7.0),
                    (2.4, 6.2),
                    (-2.4, 6.2),
                    (-4.0, 7.4),
                    (4.0, 7.4),
                ] {
                    let place = |step: u32| {
                        let ahead = f64::from(step) * 7.5 - 25.0;
                        let sag = ((ahead - 20.0) / 45.0 * std::f64::consts::PI).sin().powi(2) * 0.8;
                        DVec3::new(side, top - sag, ahead)
                    };
                    world.wires.extend((0..70).map(|step| Wire {
                        from: place(step),
                        to: place(step + 1),
                        thickness: 0.014,
                        ..Wire::default()
                    }));
                }
            }
            Subject::Fence => {
                let wall = painted(stage, "wall", 64, |x, y| {
                    if (y / 8) % 2 == 0 && x % 32 > 1 {
                        [190, 170, 140, 255]
                    } else {
                        [120, 90, 75, 255]
                    }
                });
                let wall = stage.model(
                    "wall",
                    block(Vec3::new(-60.0, 0.0, 0.0), Vec3::new(60.0, 5.0, 1.0), 1.0),
                    wall,
                );
                world.still.push(thing(2, wall, at(0.0, 0.0, 30.0)));
                let lattice = painted(stage, "lattice", 128, |x, y| {
                    let line = |a: u32| a % 32 < 3;
                    [
                        205,
                        210,
                        215,
                        if line(x + y) || line(x + 128 - y) { 255 } else { 0 },
                    ]
                });
                let lattice = stage.model(
                    "lattice",
                    block(Vec3::new(-20.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.01), 1.0),
                    lattice,
                );
                world.still.push(thing(3, lattice, at(0.0, 0.0, 14.0)));
                let mut bars = PreparedModel::default();
                for index in 0..150 {
                    let x = index as f32 * 0.14;
                    let (vertices, indices) =
                        block(Vec3::new(x, 0.0, 0.0), Vec3::new(x + 0.02, 1.9, 0.02), 1.0);
                    bars.add_mesh(&vertices, &indices, dark);
                }
                let bars = stage.supply("bars", bars);
                world.still.push(thing(4, bars, at(0.0, 0.0, 14.0)));
            }
            Subject::Train | Subject::Rain => {
                let side = painted(stage, "side", 256, |x, y| match (x % 64, y) {
                    (10..54, 60..140) => [25, 30, 38, 255],
                    (_, 180..190) => [235, 200, 40, 255],
                    (_, y) if y < 150 => [225, 225, 220, 255],
                    _ => [35, 70, 140, 255],
                });
                let coach = block(Vec3::new(-12.0, 0.6, -1.4), Vec3::new(12.0, 4.2, 1.4), 0.5);
                world.train = Some(stage.model("coach", coach, side));
                for index in 0..9 {
                    world.still.push(thing(
                        10 + index,
                        post,
                        at(f64::from(index as u32) * 5.0 - 20.0, 0.0, 15.0),
                    ));
                }
            }
            Subject::Text => {
                let canvas = stage.renderer.resources.canvas(1024, 512);
                let mut overlay = Overlay::new();
                overlay.background(Vec4::new(0.03, 0.05, 0.08, 1.0));
                for (row, text) in [
                    "Prędkość 87 km/h",
                    "Ciśnienie 0,50 MPa",
                    "Napięcie 3312 V",
                    "Następna: Zalesie",
                ]
                .into_iter()
                .enumerate()
                {
                    let colour = [Vec4::ONE, Vec4::new(1.0, 0.75, 0.2, 1.0)][row % 2];
                    overlay.text(
                        Vec2::new(40.0, 40.0 + 110.0 * row as f32),
                        60.0 - 11.0 * row as f32,
                        colour,
                        text,
                    );
                }
                stage.renderer.draw_canvas(canvas, &overlay);
                let screen = stage
                    .renderer
                    .resources
                    .material(MaterialDesc::of_texture(canvas));
                let screen = stage.model("screen", plate(Vec2::new(0.6, 0.3)), screen);
                world.still.push(thing(2, screen, at(0.0, 2.0, 1.6)));
            }
        }
        world
    }

    /// The frame at a time.
    pub fn with<R>(&self, time: f64, cut: bool, then: impl FnOnce(&Frame<'_>) -> R) -> R {
        let mut instances = self.still.clone();
        let (camera, target) = match self.subject {
            Subject::Wires => {
                let place = DVec3::new(-1.0, 2.6, 14.0 * time);
                (place, place + DVec3::new(0.05 * time - 0.02, 0.09, 1.0))
            }
            Subject::Fence => {
                let place = DVec3::new(2.5 * time - 1.0, 1.7, 0.0);
                (place, place + DVec3::new(0.0, -0.02, 1.0))
            }
            Subject::Train | Subject::Rain => (DVec3::new(0.0, 2.0, 0.0), DVec3::new(0.0, 2.6, 20.0)),
            Subject::Text => {
                let sway = DVec3::new(0.03 * (time * 3.1).sin(), 2.0 + 0.02 * (time * 4.3).sin(), 0.0);
                (sway, DVec3::new(0.1, 2.0, 1.6))
            }
        };
        if let Some(train) = self.train {
            // the end of the train passes within the second
            for coach in 0..6 {
                let place = 22.0 * time - 8.0 - 25.0 * f64::from(coach);
                instances.push(thing(100 + u64::from(coach as u32), train, at(place, 0.0, 22.0)));
            }
        }
        let weather = Weather {
            rain: if self.subject == Subject::Rain { 0.8 } else { 0.0 },
            wetness: if self.subject == Subject::Rain { 0.8 } else { 0.0 },
            ..Weather::default()
        };
        then(&Frame {
            camera: Camera::looking_at(camera, target),
            time: 100.0 + time,
            sky: noon(),
            weather,
            instances: &instances,
            wires: &self.wires,
            cut,
            ..Frame::default()
        })
    }
}
