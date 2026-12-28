// SPDX-License-Identifier: MPL-2.0
//! Measures the time of a frame with many things in view, drawn into a texture, and of each of its passes on the card:
//! `cargo run --release -p rsz-render --example frame-time -- [instances] [WxH] [--low-power | --software] [--only=<level>]`.
//!
//! `--weather=drizzle | clear | rain | snow | night`; `--effects=all | none | but-<name> | only-<name>` takes the effects of a level away to
//! see what they cost, with the names of the fields of `Settings`; several with commas between them, drawn in turn, some frames each.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::{DMat4, DVec3, Mat4, Vec2, Vec3};
use rsz_render::avatar::{Avatar, Motion};
use rsz_render::capture::Offscreen;
use rsz_render::frame::{Fog, Instance, Lamp, Weather};
use rsz_render::material::{Features, MaterialDesc, Role};
use rsz_render::mesh::{MeshVertex, PrepareOptions};
use rsz_render::sky::{Moment, Sky};
use rsz_render::*;

type Failure = Box<dyn std::error::Error>;

/// Kinds of things, each with its own triangles and materials.
const KINDS: usize = 40;

/// A tube which wavers, of some 3000 triangles.
fn tube(kind: usize, part: usize) -> (Vec<MeshVertex>, Vec<u32>) {
    let (rings, sides) = (32_u32, 48_u32);
    let mut vertices = Vec::new();
    for ring in 0..=rings {
        for side in 0..=sides {
            let (v, u) = (ring as f32 / rings as f32, side as f32 / sides as f32);
            let around = u * std::f32::consts::TAU;
            let radius = 0.5 + 0.2 * (v * (3.0 + (kind % 7) as f32) + part as f32).sin();
            let normal = Vec3::new(around.sin(), 0.0, around.cos());
            let position = normal * radius + Vec3::new(part as f32 * 1.3 - 1.3, v * 3.0, 0.0);
            vertices.push(MeshVertex {
                position,
                normal,
                uv: Vec2::new(u * 2.0, v * 4.0),
            });
        }
    }
    let quads = (0..rings).flat_map(|ring| (0..sides).map(move |side| ring * (sides + 1) + side));
    let indices = quads
        .flat_map(|a| [a, a + 1, a + sides + 2, a, a + sides + 2, a + sides + 1])
        .collect();
    (vertices, indices)
}

/// Turns of each renderer, the first half without the clock, and the frames of one.
const ROUNDS: u32 = 12;
const TURN: u32 = 26;

/// Far from the origin of the world.
const ORIGIN: DVec3 = DVec3::new(50_000.0, 0.0, -70_000.0);

/// A renderer with some of the effects, and its times.
struct Runner<'a> {
    set: &'a str,
    renderer: Renderer,
    models: Vec<ModelId>,
    cpu: Vec<Duration>,
    whole: Vec<Duration>,
    passes: Passes,
    stats: Stats,
}

/// The times of the passes on the card, in the order they come in.
#[derive(Default)]
struct Passes {
    last: u64,
    whole: Vec<f32>,
    names: Vec<(&'static str, bool)>,
    times: BTreeMap<(&'static str, bool), Vec<f32>>,
}

impl Passes {
    fn add(&mut self, times: Option<&Times>) {
        let Some(times) = times.filter(|times| times.frame > self.last) else {
            return;
        };
        self.last = times.frame;
        self.whole.push(times.whole);
        for pass in &times.passes {
            let key = (pass.name, pass.within);
            if !self.names.contains(&key) {
                self.names.push(key);
            }
            self.times.entry(key).or_default().push(pass.milliseconds);
        }
    }

    fn print(mut self) -> f32 {
        let median = |times: &mut Vec<f32>| {
            times.sort_by(f32::total_cmp);
            times.get(times.len() / 2).copied().unwrap_or(0.0)
        };
        let whole = median(&mut self.whole);
        if whole == 0.0 {
            println!("    the card has no clock");
            return 0.0;
        }
        let mut line = format!("    the card alone {whole:.2} ms:");
        for key in self.names {
            let time = self.times.get_mut(&key).map_or(0.0, median);
            // parts of the pass before them are in brackets
            if time >= 0.005 {
                line += &match key {
                    (name, true) => format!(" ({name} {time:.2})"),
                    (name, false) => format!(" {name} {time:.2}"),
                };
            }
        }
        println!("{line}");
        whole
    }
}

fn main() -> Result<(), Failure> {
    let (switches, arguments): (Vec<String>, Vec<String>) = std::env::args()
        .skip(1)
        .partition(|argument| argument.starts_with("--"));
    let given = |switch: &str| switches.iter().any(|other| other == switch);
    let only = switches.iter().find_map(|switch| switch.strip_prefix("--only="));
    let weather_name = switches
        .iter()
        .find_map(|switch| switch.strip_prefix("--weather="))
        .unwrap_or("drizzle");
    let sets: Vec<&str> = switches
        .iter()
        .find_map(|switch| switch.strip_prefix("--effects="))
        .unwrap_or("all")
        .split(',')
        .collect();
    // each has its own renderer with all its pictures, and this computer is not ours alone
    if sets.len() > 3 {
        return Err("at most three sets of effects at a time".into());
    }
    let (rain, snow, wetness, overcast) = match weather_name {
        "clear" | "night" => (0.0, 0.0, 0.0, 0.1),
        "rain" => (0.9, 0.0, 1.0, 1.6),
        "snow" => (0.0, 0.8, 0.0, 1.5),
        _ => (0.3, 0.0, 0.5, 0.4),
    };
    let mut arguments = arguments.into_iter();
    let count: usize = arguments.next().map_or(Ok(2000), |text| text.parse())?;
    let size = arguments.next().unwrap_or_else(|| "1920x1080".into());
    let (width, height) = size.split_once('x').ok_or("the size is WxH")?;
    let (width, height) = (width.parse()?, height.parse()?);
    let gpu = Gpu::headless(&GpuOptions {
        low_power: given("--low-power"),
        software: given("--software"),
        ..GpuOptions::default()
    })?;
    println!(
        "{}, {count} instances of {KINDS} models of 3 parts and 9216 triangles, {width}x{height}",
        gpu.name()
    );

    for (name, settings) in [
        ("low", Settings::of(Quality::Low)),
        ("medium", Settings::of(Quality::Medium)),
        ("high", Settings::of(Quality::High)),
        ("ultra", Settings::of(Quality::Ultra)),
        (
            "high, temporal",
            Settings {
                anti_aliasing: AntiAliasing::Temporal,
                ..Settings::of(Quality::High)
            },
        ),
    ] {
        if only.is_some_and(|only| only != name) {
            continue;
        }
        let mut runners: Vec<Runner> = Vec::new();
        for set in &sets {
            let mut renderer = Renderer::new(
                &gpu,
                with_effects(
                    &Settings {
                        upload_bytes: 1 << 30,
                        upload_time: f32::INFINITY,
                        ..settings.clone()
                    },
                    set,
                ),
            );
            let materials: Vec<MaterialId> = (0..KINDS * 3)
                .map(|number| {
                    let texture = renderer
                        .resources
                        .texture(&format!("texture {number}"), Role::Diffuse);
                    let texels = (0..256 * 256_usize)
                        .flat_map(|texel| {
                            let light = if (texel / 32 + texel / 8192) % 2 == 0 {
                                200
                            } else {
                                120
                            };
                            [
                                light,
                                (light as usize * (number % 5 + 3) / 8) as u8,
                                (light as usize * (number % 3 + 3) / 6) as u8,
                                255,
                            ]
                        })
                        .collect();
                    if let Some(texture_made) = PreparedTexture::of_rgba(256, 256, texels) {
                        renderer.resources.supply_texture(texture, texture_made);
                    }
                    let desc = MaterialDesc {
                        reflection: 0.3,
                        glossiness: 40.0,
                        features: Features::NONE,
                        ..MaterialDesc::default()
                    };
                    renderer.resources.material(desc.with(Role::Diffuse, texture))
                })
                .collect();
            let models: Vec<ModelId> = (0..KINDS)
                .map(|kind| {
                    let mut model = PreparedModel::new(
                        &rsz_model::Model::default(),
                        &material::ModelMaterials::default(),
                        &PrepareOptions::default(),
                    );
                    for part in 0..3 {
                        let (vertices, indices) = tube(kind, part);
                        model.add_mesh(&vertices, &indices, materials[kind * 3 + part]);
                    }
                    let id = renderer.resources.model(&format!("model {kind}"));
                    renderer.resources.supply_model(id, model);
                    id
                })
                .collect();
            let origin = ORIGIN;
            let soil = renderer.resources.texture("soil", Role::Diffuse);
            renderer
                .resources
                .supply_texture(soil, PreparedTexture::plain([110, 104, 84, 255]));
            let soil = renderer.resources.material(MaterialDesc::of_texture(soil));
            let corner = |x: f32, z: f32| MeshVertex {
                position: Vec3::new(x, 0.0, z) * 600.0,
                normal: Vec3::Y,
                uv: Vec2::ZERO,
            };
            let mut land = PreparedModel::default();
            land.add_mesh(
                &[
                    corner(-1.0, -1.0),
                    corner(-1.0, 1.0),
                    corner(1.0, 1.0),
                    corner(1.0, -1.0),
                ],
                &[0, 1, 2, 0, 2, 3],
                soil,
            );
            let id = renderer.resources.model("land");
            renderer.resources.supply_model(id, land);
            let still = vec![Instance::new(
                1 << 40,
                id,
                DMat4::from_translation(origin - DVec3::Y * 0.2),
            )];
            renderer.scenery.add(&gpu, still, &[]);
            runners.push(Runner {
                set,
                renderer,
                models,
                cpu: Vec::new(),
                whole: Vec::new(),
                passes: Passes::default(),
                stats: Stats::default(),
            });
        }
        let origin = ORIGIN;
        let models = runners[0].models.clone();
        // all in the view of 60 degrees, from 8 to some 400 m away
        let mut instances: Vec<Instance> = (0..count)
            .map(|index| {
                let ahead = 8.0 + 400.0 * (index as f64 / count as f64).powf(1.5);
                let aside = ((index as f64 * 0.618_034).fract() - 0.5) * 1.6 * ahead;
                let place = DMat4::from_translation(origin + DVec3::new(aside, 0.0, ahead));
                Instance {
                    pose: (index % 4 == 0).then(|| Arc::from([Mat4::IDENTITY; 3])),
                    ..Instance::new(index as u64, models[index % KINDS], place)
                }
            })
            .collect();
        let avatars: Vec<Avatar> = (0..20)
            .map(|index| {
                let place = DMat4::from_translation(origin + DVec3::new(f64::from(index) - 10.0, 0.0, 12.0));
                Avatar {
                    motion: Motion {
                        walk: 1.0,
                        ..Motion::default()
                    },
                    ..Avatar::new(index as u64, place)
                }
            })
            .collect();
        let lamps: Vec<Lamp> = (0..200)
            .map(|index| Lamp {
                position: origin
                    + DVec3::new(
                        f64::from(index % 20) * 8.0 - 80.0,
                        4.0,
                        10.0 + f64::from(index / 20) * 20.0,
                    ),
                colour: Vec3::new(4.0, 3.0, 1.0),
                range: 20.0,
                ..Lamp::default()
            })
            .collect();
        let camera = Camera {
            fov: 0.8,
            ..Camera::looking_at(origin + DVec3::Y * 3.0, origin + DVec3::new(0.0, 1.0, 60.0))
        };
        let target = Offscreen::new(&gpu, width, height);
        let clouds = rsz_render::sky_volume::layers_of(overcast);
        // in turn, some frames each, so that all find the card at the same clock and as busy with others. The first frames of a turn
        // don't count
        for round in 0..ROUNDS {
            for runner in &mut runners {
                let Runner {
                    renderer,
                    cpu,
                    whole,
                    passes,
                    stats,
                    ..
                } = runner;
                // the clock costs a little, so it goes only after the other times are taken
                renderer.measure(round >= ROUNDS / 2);
                for number in round * TURN..(round + 1) * TURN {
                    let time = f64::from(number) / 60.0;
                    // everything moves, as the vehicles do
                    for (index, instance) in instances.iter_mut().enumerate() {
                        instance.transform.w_axis.y = 0.2 * (time * 3.0 + index as f64).sin();
                    }
                    let frame = Frame {
                        camera,
                        time,
                        sky: Sky {
                            moment: Moment {
                                year: 2024,
                                month: 6,
                                day: 21,
                                hours: if weather_name == "night" { 22.0 } else { 9.0 },
                            },
                            overcast,
                            ..Sky::default()
                        },
                        fog: Fog {
                            visibility: match weather_name {
                                "clear" | "night" => 25_000.0,
                                "drizzle" => 8000.0,
                                _ => 4000.0,
                            },
                            ..Fog::default()
                        },
                        weather: Weather {
                            rain,
                            snow,
                            wetness,
                            snow_cover: if snow > 0.0 { 1.0 } else { 0.0 },
                            ..Weather::default()
                        },
                        sky_volume: rsz_render::sky_volume::SkyVolumeInput {
                            clouds: &clouds,
                            ..Default::default()
                        },
                        ground: rsz_render::ground::GroundInput {
                            snow: (snow > 0.0).then(|| rsz_render::ground::Snow {
                                depth: 0.2,
                                ..Default::default()
                            }),
                            water: (wetness > 0.0).then_some(rsz_render::ground::SurfaceWater {
                                film: wetness,
                                standing: Some(wetness * 0.8),
                                ice: 0.0,
                            }),
                            ..Default::default()
                        },
                        instances: &instances,
                        avatars: &avatars,
                        lamps: &lamps,
                        ..Frame::default()
                    };
                    let start = Instant::now();
                    *stats = renderer.render(&frame, &target.target());
                    let handed_over = start.elapsed();
                    gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
                    if (1..ROUNDS / 2).contains(&round) && number % TURN >= 6 {
                        cpu.push(handed_over);
                        whole.push(start.elapsed());
                    }
                    if number % TURN >= 6 {
                        passes.add(renderer.times());
                    }
                }
            }
        }
        let mut first = 0.0;
        for runner in runners {
            let Runner {
                set,
                renderer,
                mut cpu,
                mut whole,
                passes,
                stats,
                ..
            } = runner;
            let numbers = |times: &mut Vec<Duration>| {
                times.sort();
                let at =
                    |share: f64| times[((times.len() - 1) as f64 * share) as usize].as_secs_f64() * 1000.0;
                format!("{:.2} ms, 99 % within {:.2} ms", at(0.5), at(0.99))
            };
            println!(
                "{name}, {weather_name}, {set}: processor {}; with the card {}",
                numbers(&mut cpu),
                numbers(&mut whole)
            );
            println!("    {:?}, drawn at {:?}", stats.counts, stats.drawn);
            let time = passes.print();
            if first == 0.0 {
                first = time;
            } else {
                println!("    {:.2} times the first, {:+.2} ms", time / first, time - first);
            }
            drop(renderer);
            if let Some(path) = std::env::var_os("RSZ_RENDER_PICTURES") {
                let path = std::path::Path::new(&path).join(format!("frame-time {name} {weather_name}.png"));
                std::fs::write(path, target.read(&gpu)?.to_png()?)?;
            }
        }
    }
    Ok(())
}

/// The settings with some of the effects.
fn with_effects(all: &Settings, set: &str) -> Settings {
    use rsz_render::{contact, ground, lamps, nature, particles, picture, sky_volume, windscreen};
    let (but, only) = (set.strip_prefix("but-"), set.strip_prefix("only-"));
    let stays = |name: &str| match (but, only) {
        (Some(but), _) => but != name,
        (_, Some(only)) => only == name,
        _ => set != "none",
    };
    let mut settings = all.clone();
    if !stays("picture") {
        settings.picture = picture::PictureSettings::nothing();
    }
    if !stays("ground") {
        settings.ground = ground::GroundSettings::nothing();
    }
    if !stays("particles") {
        settings.particles = particles::ParticleSettings::nothing();
    }
    if !stays("sky_volume") {
        settings.sky_volume = sky_volume::SkyVolumeSettings::nothing();
    }
    if !stays("lamp_effects") {
        settings.lamp_effects = lamps::LampEffectSettings::nothing();
    }
    if !stays("windscreen") {
        settings.windscreen = windscreen::WindscreenSettings::nothing();
    }
    if !stays("nature") {
        settings.nature = nature::NatureSettings::of(Quality::Low);
    }
    if !stays("contact") {
        settings.contact = contact::ContactSettings::nothing();
    }
    settings
}
