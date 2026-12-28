// SPDX-License-Identifier: MPL-2.0
//! Draws scenes made in code into PNG files, to look at: `cargo run --example gallery -- <folder> [name...]`, with
//! `--low`, `--temporal` and `--scale <0.25..1>` to try other settings.

use std::sync::Arc;

use glam::{DMat4, DQuat, DVec3, Mat3, Vec2, Vec3, Vec4};
use rsz_render::avatar::{Avatar, Motion};
use rsz_render::capture::Offscreen;
use rsz_render::frame::{Fog, GroundFog, Instance, Lamp, SubmodelState, Surrounding, Weather, Wire};
use rsz_render::material::{Features, MaterialDesc, Role};
use rsz_render::mesh::{MeshVertex, PreparedModel};
use rsz_render::overlay::{Align, Rect};
use rsz_render::sky::{Moment, Sky};
use rsz_render::*;

type Failure = Box<dyn std::error::Error>;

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
            let offset = (normal + side * x + up * y) * half;
            let size = Vec2::new((side * half).length(), (up * half).length());
            vertices.push(MeshVertex {
                position: centre + offset,
                normal,
                uv: Vec2::new(x, y) * size * uv,
            });
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|corner| base + corner));
    }
    (vertices, indices)
}

fn ball(centre: Vec3, radius: f32) -> (Vec<MeshVertex>, Vec<u32>) {
    let (rings, sides) = (24_u32, 48_u32);
    let mut vertices = Vec::new();
    for ring in 0..=rings {
        for side in 0..=sides {
            let (v, u) = (ring as f32 / rings as f32, side as f32 / sides as f32);
            let (around, down) = (u * std::f32::consts::TAU, v * std::f32::consts::PI);
            let normal = Vec3::new(down.sin() * around.cos(), -down.cos(), -down.sin() * around.sin());
            vertices.push(MeshVertex {
                position: centre + normal * radius,
                normal,
                uv: Vec2::new(u * 4.0, v * 2.0),
            });
        }
    }
    let mut indices = Vec::new();
    for ring in 0..rings {
        for side in 0..sides {
            let a = ring * (sides + 1) + side;
            let b = a + sides + 1;
            indices.extend([a, a + 1, b + 1, a, b + 1, b]);
        }
    }
    (vertices, indices)
}

/// Corners and triangles.
type Mesh = (Vec<MeshVertex>, Vec<u32>);

struct Stage {
    gpu: Gpu,
    renderer: Renderer,
}

/// Texels by their place.
fn paint(side: u32, colour: impl Fn(u32, u32) -> [u8; 4]) -> PreparedTexture {
    let texels = (0..side * side)
        .flat_map(|index| colour(index % side, index / side))
        .collect();
    PreparedTexture::of_rgba(side, side, texels).unwrap_or_else(|| PreparedTexture::plain([255, 0, 255, 255]))
}

fn noise(x: u32, y: u32) -> u8 {
    let mut state = x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77);
    state = (state ^ state >> 15).wrapping_mul(0x2c1b_3c6d);
    (state >> 24) as u8
}

impl Stage {
    fn texture(&mut self, name: &str, role: Role, texture: PreparedTexture) -> TextureId {
        let id = self.renderer.resources.texture(name, role);
        self.renderer.resources.supply_texture(id, texture);
        id
    }

    fn colour(&mut self, rgb: [u8; 3]) -> MaterialId {
        let name = format!("{rgb:?}");
        let texture = self.texture(
            &name,
            Role::Diffuse,
            PreparedTexture::plain([rgb[0], rgb[1], rgb[2], 255]),
        );
        self.renderer
            .resources
            .material(MaterialDesc::of_texture(texture))
    }

    fn glossy(&mut self, rgb: [u8; 3], gloss: [u8; 3]) -> MaterialId {
        let texture = self.texture(
            &format!("{rgb:?}"),
            Role::Diffuse,
            PreparedTexture::plain([rgb[0], rgb[1], rgb[2], 255]),
        );
        let gloss_map = self.texture(
            &format!("gloss {gloss:?}"),
            Role::Gloss,
            PreparedTexture::plain([gloss[0], gloss[1], gloss[2], 255]),
        );
        let desc = MaterialDesc {
            features: Features::GLOSS,
            specular: Some(1.0),
            reflection: 1.0,
            glossiness: 1.0,
            ..MaterialDesc::default()
        };
        self.renderer
            .resources
            .material(desc.with(Role::Diffuse, texture).with(Role::Gloss, gloss_map))
    }

    fn model(&mut self, name: &str, meshes: &[(MaterialId, Mesh)]) -> ModelId {
        let mut model = PreparedModel::default();
        for (material, (vertices, indices)) in meshes {
            model.add_mesh(vertices, indices, *material);
        }
        let id = self.renderer.resources.model(name);
        self.renderer.resources.supply_model(id, model);
        id
    }

    fn picture(&mut self, frame: &Frame<'_>, size: (u32, u32)) -> Result<rsz_texture::Image, Failure> {
        let target = Offscreen::new(&self.gpu, size.0, size.1);
        // the first frames bring the textures, and the screens need the exposure of the frame before
        let warm = if self.renderer.settings().anti_aliasing == AntiAliasing::Temporal {
            24
        } else {
            3
        };
        let mut stats = Stats::default();
        for number in 0..warm {
            let cut = number == 1;
            stats = self.renderer.render(
                &Frame {
                    cut,
                    time: frame.time + f64::from(number) / 60.0,
                    ..*frame
                },
                &target.target(),
            );
        }
        println!("{stats:?}");
        Ok(target.read(&self.gpu)?)
    }
}

fn at(x: f64, y: f64, z: f64) -> DMat4 {
    DMat4::from_translation(DVec3::new(x, y, z))
}

const FAR: DVec3 = DVec3::new(61_234.5, 0.0, -48_765.4);

/// A yard with houses, a coach, balls, a fence, trees and people, far from the origin of the world.
fn yard(stage: &mut Stage) -> (Vec<Instance>, Vec<Avatar>, Vec<Wire>) {
    let grass = stage.texture(
        "grass",
        Role::Diffuse,
        paint(256, |x, y| {
            let n = noise(x, y) / 4;
            [60 + n / 2, 84 + n, 34 + n / 3, 255]
        }),
    );
    let grass = stage.renderer.resources.material(MaterialDesc::of_texture(grass));
    let bricks = stage.texture(
        "bricks",
        Role::Diffuse,
        paint(64, |x, y| {
            let shift = if y / 16 % 2 == 0 { 0 } else { 16 };
            let joint = y % 16 < 2 || (x + shift) % 32 < 2;
            let n = noise(x / 32, y / 16) / 8;
            if joint {
                [150, 145, 138, 255]
            } else {
                [140 + n, 62 + n, 48, 255]
            }
        }),
    );
    let bricks = stage
        .renderer
        .resources
        .material(MaterialDesc::of_texture(bricks));
    let fence = stage.texture(
        "fence",
        Role::Diffuse,
        paint(64, |x, y| {
            if x % 16 < 5 || y % 32 < 5 {
                [90, 70, 50, 255]
            } else {
                [90, 70, 50, 0]
            }
        }),
    );
    let fence = stage.renderer.resources.material(MaterialDesc {
        opacity: Some(0.5),
        features: Features::MATTE | Features::TWO_SIDED,
        ..MaterialDesc::of_texture(fence)
    });
    let glass = stage.texture("glass", Role::Diffuse, PreparedTexture::plain([90, 120, 110, 70]));
    let glass = stage.renderer.resources.material(
        MaterialDesc {
            opacity: Some(0.0),
            features: Features::REFLECTION,
            reflection: 1.0,
            glossiness: 200.0,
            specular: Some(1.0),
            ..MaterialDesc::default()
        }
        .with(Role::Diffuse, glass),
    );
    let (roof, wall) = (stage.colour([90, 40, 36]), stage.colour([200, 194, 180]));
    let (paint_red, dark) = (
        stage.glossy([150, 24, 28], [255, 200, 0]),
        stage.colour([40, 40, 44]),
    );
    let chrome = stage.glossy([210, 210, 214], [255, 235, 255]);
    let gold = stage.glossy([220, 160, 70], [255, 170, 255]);
    let plastic = stage.glossy([30, 90, 170], [128, 150, 0]);

    let mut ground = PreparedModel::default();
    let corner = |x: f32, z: f32| MeshVertex {
        position: Vec3::new(x, 0.0, z),
        normal: Vec3::Y,
        uv: Vec2::new(x, z) / 4.0,
    };
    ground.add_mesh(
        &[
            corner(-3000.0, -3000.0),
            corner(-3000.0, 3000.0),
            corner(3000.0, 3000.0),
            corner(3000.0, -3000.0),
        ],
        &[0, 1, 2, 0, 2, 3],
        grass,
    );
    let ground_id = stage.renderer.resources.model("ground");
    stage.renderer.resources.supply_model(ground_id, ground);

    let house = stage.model(
        "house",
        &[
            (
                bricks,
                block(Vec3::new(-5.0, 0.0, -4.0), Vec3::new(5.0, 6.0, 4.0), 0.5),
            ),
            (
                roof,
                block(Vec3::new(-5.6, 6.0, -4.6), Vec3::new(5.6, 6.6, 4.6), 1.0),
            ),
            (
                wall,
                block(Vec3::new(-1.0, 0.0, 3.9), Vec3::new(1.0, 2.4, 4.1), 1.0),
            ),
        ],
    );
    let coach = stage.model(
        "coach",
        &[
            (
                paint_red,
                block(Vec3::new(-1.4, 0.9, -10.0), Vec3::new(1.4, 2.0, 10.0), 0.5),
            ),
            (
                paint_red,
                block(Vec3::new(-1.4, 2.9, -10.0), Vec3::new(1.4, 3.4, 10.0), 0.5),
            ),
            (
                glass,
                block(Vec3::new(-1.38, 2.0, -9.9), Vec3::new(1.38, 2.9, 9.9), 0.5),
            ),
            (
                dark,
                block(Vec3::new(-1.2, 0.3, -8.0), Vec3::new(1.2, 0.9, -5.0), 0.5),
            ),
            (
                dark,
                block(Vec3::new(-1.2, 0.3, 5.0), Vec3::new(1.2, 0.9, 8.0), 0.5),
            ),
        ],
    );
    let balls = [chrome, gold, plastic].map(|material| {
        let name = format!("ball {material:?}");
        stage.model(&name, &[(material, ball(Vec3::new(0.0, 0.8, 0.0), 0.8))])
    });
    let fence = stage.model(
        "fence",
        &[(
            fence,
            block(Vec3::new(-6.0, 0.0, -0.01), Vec3::new(6.0, 1.5, 0.01), 0.5),
        )],
    );

    let base = DMat4::from_translation(FAR);
    let mut instances = vec![Instance::new(1, ground_id, base)];
    for number in 0..8 {
        let place = at(
            -24.0 - f64::from(number % 2) * 18.0,
            0.0,
            10.0 + f64::from(number) * 22.0,
        );
        instances.push(Instance::new(10 + number as u64, house, base * place));
        instances.push(Instance::new(
            30 + number as u64,
            house,
            base * at(26.0, 0.0, 30.0 + f64::from(number) * 40.0),
        ));
    }
    for number in 0..3 {
        instances.push(Instance::new(
            50 + number as u64,
            coach,
            base * at(5.0, 0.0, 14.0 + f64::from(number) * 21.0),
        ));
        instances.push(Instance::new(
            60 + number as u64,
            balls[number as usize],
            base * at(-1.0 - f64::from(number) * 2.0, 0.0, 9.0),
        ));
    }
    instances.push(Instance::new(70, fence, base * at(-9.0, 0.0, 12.0)));

    let motions = [
        Motion::default(),
        Motion {
            walk: 1.0,
            phase: 0.2,
            ..Motion::default()
        },
        Motion {
            walk: 1.0,
            run: 1.0,
            phase: 0.2,
            ..Motion::default()
        },
        Motion {
            wave: 1.0,
            ..Motion::default()
        },
        Motion {
            sit: 1.0,
            seat: 0.45,
            ..Motion::default()
        },
    ];
    let avatars = (0..8)
        .map(|number| {
            let place = at(3.0 - f64::from(number) * 0.95, 0.0, 5.5)
                * DMat4::from_rotation_y(std::f64::consts::PI + 0.3);
            Avatar {
                motion: motions[number as usize % 5],
                ..Avatar::new(number as u64, base * place)
            }
        })
        .collect();
    let mut wires = Vec::new();
    for span in 0..30 {
        let (from, to) = (f64::from(span) * 50.0, f64::from(span + 1) * 50.0);
        for (x, height, sag) in [(5.0, 6.8, 1.2), (5.0, 5.6, 0.0), (9.5, 6.8, 1.2), (9.5, 5.6, 0.0)] {
            for piece in 0..8 {
                let spot = |piece: i32| {
                    let t = f64::from(piece) / 8.0;
                    FAR + DVec3::new(x, height - sag * 4.0 * t * (1.0 - t), from + (to - from) * t)
                };
                wires.push(Wire {
                    from: spot(piece),
                    to: spot(piece + 1),
                    ..Wire::default()
                });
            }
        }
    }
    (instances, avatars, wires)
}

fn main() -> Result<(), Failure> {
    let mut arguments = std::env::args().skip(1);
    let folder = std::path::PathBuf::from(arguments.next().ok_or("give a folder")?);
    let mut names = Vec::new();
    let mut settings = Settings::default();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--low" => settings = Settings::of(Quality::Low),
            "--temporal" => settings.anti_aliasing = AntiAliasing::Temporal,
            "--scale" => settings.render_scale = arguments.next().ok_or("--scale needs a number")?.parse()?,
            _ => names.push(argument),
        }
    }
    std::fs::create_dir_all(&folder)?;
    let gpu = Gpu::headless(&GpuOptions::default())?;
    println!("{}", gpu.name());
    let renderer = Renderer::new(
        &gpu,
        Settings {
            upload_bytes: 1 << 30,
            upload_time: f32::INFINITY,
            ..settings
        },
    );
    let mut stage = Stage { gpu, renderer };
    let (instances, avatars, wires) = yard(&mut stage);
    let canvas = stage.renderer.resources.canvas(512, 256);
    let camera = Camera::looking_at(
        FAR + DVec3::new(-3.0, 1.9, -3.0),
        FAR + DVec3::new(-0.5, 1.7, 10.0),
    );
    let day = |month, day, hours| Sky {
        moment: Moment {
            year: 2024,
            month,
            day,
            hours,
        },
        ..Sky::default()
    };
    let plain = Frame {
        camera,
        sky: day(6, 21, 8.5),
        instances: &instances,
        avatars: &avatars,
        wires: &wires,
        time: 100.0,
        ..Frame::default()
    };
    let night = Moment {
        year: 2024,
        month: 1,
        day: 25,
        hours: 20.0,
    };
    let headlights: Vec<Lamp> = [-0.8, 0.8]
        .iter()
        .map(|side| {
            let place = FAR + DVec3::new(5.0 + side, 1.3, 3.9);
            Lamp::headlight(
                place,
                Vec3::new(-0.12, -0.04, -1.0),
                Vec3::new(1.0, 0.9, 0.7),
                2.0,
            )
        })
        .chain((0..12).map(|number| Lamp {
            position: FAR + DVec3::new(-10.0, 4.0, 12.0 + f64::from(number) * 12.0),
            colour: Vec3::new(1.0, 0.7, 0.35) * 18.0,
            range: 25.0,
            ..Lamp::default()
        }))
        .collect();

    let mut overlay = Overlay::new();
    let white = Vec4::ONE;
    overlay.rect(
        Rect::new(20.0, 20.0, 560.0, 210.0),
        12.0,
        Vec4::new(0.05, 0.07, 0.1, 0.8),
    );
    overlay.outline(
        Rect::new(20.0, 20.0, 560.0, 210.0),
        12.0,
        2.0,
        Vec4::new(0.9, 0.6, 0.1, 1.0),
    );
    overlay.text(Vec2::new(40.0, 62.0), 24.0, white, "Zażółć gęślą jaźń 0123456789");
    overlay.text(Vec2::new(40.0, 96.0), 14.0, white, "ABCDEFGHIJKLMNOPQRSTUVWXYZ ĄĆĘŁŃÓŚŹŻ\nabcdefghijklmnopqrstuvwxyz ąćęłńóśźż\n!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~ °…„”–→");
    overlay.aligned_text(
        Vec2::new(560.0, 210.0),
        10.0,
        white,
        Align::Right,
        "the quick brown fox jumps over the lazy dog 60 km/h",
    );
    let mut dial = Overlay::new();
    dial.background(Vec4::new(0.02, 0.05, 0.08, 1.0));
    dial.disc(Vec2::new(128.0, 128.0), 110.0, Vec4::new(0.15, 0.2, 0.25, 1.0));
    for tick in 0..=12 {
        let (sin, cos) = (-2.2 + tick as f32 * 0.366_f32).sin_cos();
        let way = Vec2::new(sin, -cos);
        dial.line(
            Vec2::splat(128.0) + way * 92.0,
            Vec2::splat(128.0) + way * 104.0,
            3.0,
            white,
        );
    }
    dial.line(
        Vec2::splat(128.0),
        Vec2::new(185.0, 70.0),
        6.0,
        Vec4::new(1.0, 0.3, 0.1, 1.0),
    );
    dial.text(
        Vec2::new(270.0, 80.0),
        28.0,
        Vec4::new(0.3, 1.0, 0.4, 1.0),
        "SHP\n87 km/h\nCA",
    );
    stage.renderer.draw_canvas(canvas, &dial);

    let screen = {
        let material = stage.colour([10, 10, 10]);
        let mut model = PreparedModel::default();
        let corner = |x: f32, y: f32| MeshVertex {
            position: Vec3::new(-x, y, 0.0),
            normal: Vec3::NEG_Z,
            uv: Vec2::new(x * 0.5 + 0.5, y + 0.5),
        };
        model.add_mesh(
            &[
                corner(-1.0, -0.5),
                corner(1.0, -0.5),
                corner(1.0, 0.5),
                corner(-1.0, 0.5),
            ],
            &[0, 1, 2, 0, 2, 3],
            material,
        );
        let id = stage.renderer.resources.model("screen");
        stage.renderer.resources.supply_model(id, model);
        let state = SubmodelState {
            screen: Some(canvas),
            ..SubmodelState::default()
        };
        let place =
            DMat4::from_rotation_translation(DQuat::from_rotation_y(0.25), FAR + DVec3::new(-3.6, 2.4, 1.0));
        Instance {
            states: Arc::from([state]),
            place: Surrounding::Inside,
            ..Instance::new(99, id, place)
        }
    };
    let mut with_screen = instances.clone();
    with_screen.push(screen);

    let grey = Sky {
        overcast: 1.6,
        ..day(6, 21, 8.5)
    };
    let rain = Weather {
        rain: 0.9,
        wetness: 1.0,
        wind: Vec2::new(4.0, 1.0),
        ..Weather::default()
    };
    let snow = Weather {
        snow: 0.9,
        snow_cover: 0.9,
        wind: Vec2::new(2.0, 1.0),
        ..Weather::default()
    };
    let up = Camera {
        fov: 1.3,
        ..Camera::looking_at(FAR + DVec3::Y * 2.0, FAR + DVec3::new(20.0, 22.0, 30.0))
    };
    let scenes: Vec<(&str, Frame<'_>)> = vec![
        ("noon", plain),
        (
            "evening",
            Frame {
                sky: day(6, 21, 18.2),
                ..plain
            },
        ),
        (
            "clouds",
            Frame {
                camera: up,
                sky: Sky {
                    overcast: 0.45,
                    ..day(6, 21, 8.5)
                },
                ..plain
            },
        ),
        (
            "overcast",
            Frame {
                sky: Sky {
                    overcast: 1.0,
                    ..day(6, 21, 10.5)
                },
                ..plain
            },
        ),
        (
            "rain",
            Frame {
                sky: grey,
                weather: rain,
                fog: Fog {
                    visibility: 3000.0,
                    ..Fog::default()
                },
                ..plain
            },
        ),
        (
            "snow",
            Frame {
                sky: grey,
                weather: snow,
                fog: Fog {
                    visibility: 800.0,
                    ..Fog::default()
                },
                ..plain
            },
        ),
        (
            "fog",
            Frame {
                sky: day(10, 5, 7.0),
                fog: Fog {
                    visibility: 300.0,
                    ground: Some(GroundFog {
                        visibility: 60.0,
                        thickness: 6.0,
                    }),
                    level: 0.0,
                },
                ..plain
            },
        ),
        (
            "night",
            Frame {
                sky: Sky {
                    moment: night,
                    ..Sky::default()
                },
                lamps: &headlights,
                ..plain
            },
        ),
        (
            "wet-night",
            Frame {
                sky: Sky {
                    moment: night,
                    overcast: 1.5,
                    ..Sky::default()
                },
                lamps: &headlights,
                weather: rain,
                fog: Fog {
                    visibility: 1500.0,
                    ..Fog::default()
                },
                ..plain
            },
        ),
        (
            "stars",
            Frame {
                camera: Camera {
                    rotation: DQuat::from_mat3(
                        &(Mat3::from_rotation_y(3.0) * Mat3::from_rotation_x(0.6)).as_dmat3(),
                    ),
                    ..up
                },
                sky: Sky {
                    moment: Moment { day: 11, ..night },
                    ..Sky::default()
                },
                ..plain
            },
        ),
        (
            "interface",
            Frame {
                overlay: Some(&overlay),
                instances: &with_screen,
                ..plain
            },
        ),
    ];
    for (name, frame) in scenes {
        if !names.is_empty() && !names.iter().any(|wanted| wanted == name) {
            continue;
        }
        let picture = stage.picture(&frame, (1280, 720))?;
        std::fs::write(folder.join(format!("{name}.png")), picture.to_png()?)?;
    }
    Ok(())
}
