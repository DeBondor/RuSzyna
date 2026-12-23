// SPDX-License-Identifier: MPL-2.0
//! From the size a scene is drawn at to the size it is shown at: src/upscaling.

mod common;

use common::*;
use glam::{DMat4, DVec3, Vec2, Vec3, Vec4};
use rsz_render::frame::{Instance, Weather, Wire};
use rsz_render::material::{MaterialDesc, Role};
use rsz_render::mesh::MeshVertex;
use rsz_render::overlay::Overlay;
use rsz_render::upscale::{UpscaleInputs, Upscaler};
use rsz_render::*;

#[test]
fn a_smaller_scene_fills_the_same_picture() {
    let sizes = |anti_aliasing, scale| {
        let settings = Settings {
            anti_aliasing,
            render_scale: scale,
            ..plain_settings()
        };
        let mut stage = Stage::new((160, 90), settings)?;
        let red = stage.plate(Vec2::splat(1.5), [220, 20, 20, 255]);
        let green = stage.plate(Vec2::splat(1.5), [20, 200, 20, 255]);
        let instances = [
            thing(1, red, at(4.0, 0.0, 10.0)),
            thing(2, green, at(-4.0, 1.0, 10.0)),
        ];
        let frame = Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        };
        let drawn = stage.draw(&Frame { cut: true, ..frame }).drawn;
        for _ in 0..12 {
            stage.draw(&frame);
        }
        Some((drawn, stage.read()))
    };
    for anti_aliasing in [
        AntiAliasing::None,
        AntiAliasing::Samples(4),
        AntiAliasing::Temporal,
    ] {
        let Some((drawn, whole)) = sizes(anti_aliasing, 1.0) else {
            return;
        };
        assert_eq!(drawn, (160, 90));
        for scale in [0.5, 0.67] {
            let (drawn, small) = sizes(anti_aliasing, scale).expect("there is a card");
            assert_eq!(
                drawn,
                ((160.0 * scale).round() as u32, (90.0 * scale).round() as u32)
            );
            let count = |picture: &Picture, is: fn([i32; 3]) -> bool| {
                let pixels = (0..90).flat_map(|y| (0..160).map(move |x| (x, y)));
                pixels.filter(|&(x, y)| is(picture.pixel(x, y))).count() as f32
            };
            for is in [is_red, is_green] {
                let (a, b) = (count(&whole, is), count(&small, is));
                // the edges are softer, so some of the pixels on them don't count
                assert!(
                    a > 500.0 && (b / a - 1.0).abs() < 0.2,
                    "{anti_aliasing:?} {scale}: {a} {b}"
                );
            }
        }
    }
}

/// Moves the picture by 16 offsets and leaves it as it is: the mean of 16 frames has 16 samples a pixel.
#[derive(Debug)]
struct Sixteen;

impl Upscaler for Sixteen {
    fn jitter_length(&self, _: (u32, u32), _: (u32, u32)) -> u32 {
        16
    }

    fn always(&self) -> bool {
        false
    }

    fn upscale(
        &mut self,
        _: &Gpu,
        _: &mut wgpu::CommandEncoder,
        _: &UpscaleInputs<'_>,
        _: &wgpu::TextureView,
    ) {
    }
}

/// What is hard for an upscaler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Subject {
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

const SUBJECTS: [Subject; 5] = [
    Subject::Wires,
    Subject::Fence,
    Subject::Train,
    Subject::Rain,
    Subject::Text,
];

/// Things and where they are at a time.
struct World {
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
    fn new(stage: &mut Stage, subject: Subject) -> Self {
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
                for index in 0..12 {
                    let ahead = 20.0 + 45.0 * f64::from(index);
                    world.still.push(thing(10 + index, post, at(4.0, 0.0, ahead)));
                    world.still.push(thing(40 + index, post, at(-4.0, 0.0, ahead)));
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
    fn with<R>(&self, time: f64, cut: bool, then: impl FnOnce(&Frame<'_>) -> R) -> R {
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

/// The picture of a frame, as light between 0 and 1.
fn light(picture: &Picture) -> Vec<f32> {
    let table: Vec<f32> = (0..256)
        .map(|value| {
            let value = value as f32 / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        })
        .collect();
    let texels = picture.rgba.as_chunks::<4>().0.iter();
    texels
        .flat_map(|texel| [0, 1, 2].map(|channel| table[usize::from(texel[channel])]))
        .collect()
}

fn encoded(light: f32) -> f32 {
    if light <= 0.003_130_8 {
        light * 12.92
    } else {
        1.055 * light.powf(1.0 / 2.4) - 0.055
    }
}

/// Frames with 16 samples a pixel, as they are seen: 0 to 1, three numbers a pixel.
fn references(size: (u32, u32), subject: Subject, times: &[f64]) -> Option<Vec<Vec<f32>>> {
    let mut stage = Stage::new(size, plain_settings())?;
    let world = World::new(&mut stage, subject);
    stage.renderer.set_upscaler(Some(Box::new(Sixteen)));
    for _ in 0..4 {
        world.with(times[0], true, |frame| draw(&mut stage, frame));
    }
    let pictures = times.iter().map(|&time| {
        let mut sum = vec![0.0; size.0 as usize * size.1 as usize * 3];
        for _ in 0..16 {
            world.with(time, false, |frame| draw(&mut stage, frame));
            for (sum, light) in sum.iter_mut().zip(light(&stage.read())) {
                *sum += light / 16.0;
            }
        }
        sum.into_iter().map(encoded).collect()
    });
    Some(pictures.collect())
}

/// Draws a frame with its own time.
fn draw(stage: &mut Stage, frame: &Frame<'_>) -> Stats {
    stage.renderer.render(frame, &stage.target.target())
}

/// How far the frames of an upscaler are from what they should be.
#[derive(Clone, Copy, Debug, Default)]
struct Verdict {
    /// Peak signal to noise, decibels: higher is better.
    likeness: f32,
    /// How much more or less than it should the picture changes from frame to frame, thousandths: lower is better.
    flicker: f32,
    /// Contrast of neighbouring pixels against that of the reference: 1 is best, below is soft.
    sharpness: f32,
}

fn judge(size: (u32, u32), frames: &[Vec<f32>], references: &[Vec<f32>]) -> Verdict {
    let mut verdict = Verdict::default();
    let row = size.0 as usize * 3;
    let (mut squares, mut contrast) = (0.0_f64, [0.0_f64; 2]);
    for (frame, reference) in frames.iter().zip(references) {
        squares += frame
            .iter()
            .zip(reference)
            .map(|(a, b)| f64::from(a - b).powi(2))
            .sum::<f64>();
        for (sum, picture) in contrast.iter_mut().zip([frame, reference]) {
            *sum += picture
                .windows(4)
                .map(|w| f64::from(w[3] - w[0]).abs())
                .sum::<f64>();
            *sum += picture
                .windows(row + 1)
                .map(|w| f64::from(w[row] - w[0]).abs())
                .sum::<f64>();
        }
    }
    let count = (frames.len() * frames[0].len()) as f64;
    verdict.likeness = (-10.0 * (squares / count).log10()) as f32;
    verdict.sharpness = (contrast[0] / contrast[1]) as f32;
    let mut change = 0.0_f64;
    for (pair, wanted) in frames.windows(2).zip(references.windows(2)) {
        for index in 0..pair[0].len() {
            change +=
                f64::from((pair[1][index] - pair[0][index]) - (wanted[1][index] - wanted[0][index])).abs();
        }
    }
    verdict.flicker = (change / (count - frames[0].len() as f64) * 1000.0) as f32;
    verdict
}

/// Frames drawn for the history to fill, and those judged after them.
const WARM: u32 = 40;
const JUDGED: u32 = 6;

fn moment(number: u32) -> f64 {
    f64::from(number) / 60.0
}

/// The judged frames of some settings.
fn frames(size: (u32, u32), subject: Subject, settings: Settings) -> Option<Vec<Vec<f32>>> {
    let mut stage = Stage::new(size, settings)?;
    let world = World::new(&mut stage, subject);
    world.with(0.0, true, |frame| draw(&mut stage, frame));
    let mut pictures = Vec::new();
    for number in 0..WARM + JUDGED {
        world.with(moment(number), number == 1, |frame| draw(&mut stage, frame));
        if number >= WARM {
            pictures.push(light(&stage.read()).into_iter().map(encoded).collect());
        }
    }
    Some(pictures)
}

fn save(size: (u32, u32), picture: &[f32], name: &str) {
    let rgba = picture
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|texel| {
            let [r, g, b] = texel.map(|value| (value * 255.0).round() as u8);
            [r, g, b, 255]
        })
        .collect();
    Picture {
        width: size.0 as usize,
        height: size.1 as usize,
        rgba,
    }
    .save(name);
}

/// Prints how each way of anti-aliasing and upscaling does in each scene: `cargo test --test upscaling -- --ignored --nocapture`.
#[test]
#[ignore = "a comparison to read, not a check"]
fn all_ways_against_sixteen_samples() {
    let size = (960, 540);
    let times: Vec<f64> = (WARM..WARM + JUDGED).map(moment).collect();
    let only = std::env::var("RSZ_SUBJECT").ok();
    for subject in SUBJECTS {
        if only.as_ref().is_some_and(|only| *only != format!("{subject:?}")) {
            continue;
        }
        let Some(references) = references(size, subject, &times) else {
            return;
        };
        save(size, &references[0], &format!("{subject:?} reference"));
        let line = |name: &str, settings: Settings| {
            let frames = frames(size, subject, settings).expect("there is a card");
            save(size, &frames[0], &format!("{subject:?} {name}"));
            let Verdict {
                likeness,
                flicker,
                sharpness,
            } = judge(size, &frames, &references);
            println!(
                "{subject:?}: {name:<28} {likeness:6.2} dB, flicker {flicker:5.2}, sharpness {sharpness:.2}"
            );
        };
        for (name, settings) in ways() {
            line(&name, settings);
        }
    }
}

/// All settings worth a comparison.
fn ways() -> Vec<(String, Settings)> {
    let mut ways = vec![
        ("nothing".to_owned(), plain_settings()),
        (
            "4 samples".to_owned(),
            Settings {
                anti_aliasing: AntiAliasing::Samples(4),
                ..plain_settings()
            },
        ),
    ];
    for scale in [1.0, 0.67, 0.5] {
        ways.push((
            format!("temporal {scale}"),
            Settings {
                anti_aliasing: AntiAliasing::Temporal,
                render_scale: scale,
                ..plain_settings()
            },
        ));
    }
    ways
}
