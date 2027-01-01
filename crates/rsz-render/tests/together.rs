// SPDX-License-Identifier: MPL-2.0
//! All effects at once: each has something to do in the same picture. `wgpu` checks whatever is recorded and ends the program at the first
//! fault, so a picture that comes out is one without any.

mod common;
#[path = "ground/scene.rs"]
#[allow(dead_code, reason = "tests/ground.rs takes the rest")]
mod scene;

use common::*;
use glam::{DMat4, DVec3, Mat4, Vec2, Vec3};
use rsz_model::{Kind, Light, Model, Submodel};
use rsz_render::avatar::{Avatar, Motion};
use rsz_render::frame::{
    Fog, GroundFog, Instance, Lamp, LampShape, Shelter, SubmodelState, Surrounding, Weather, Wire,
};
use rsz_render::ground::{GroundInput, Mark, SurfaceWater, Way};
use rsz_render::lamps::{CabSpace, LampEffectInput};
use rsz_render::material::{Features, MaterialDesc, ModelMaterials, Role};
use rsz_render::mesh::PrepareOptions;
use rsz_render::particles::{Emitter, EmitterTemplate, ParticleInput, Passing};
use rsz_render::picture::PictureInput;
use rsz_render::sky::Sky;
use rsz_render::sky_volume::{CloudLayer, CloudShape, SkyVolumeInput};
use rsz_render::windscreen::{Blade, Panes, WetCab, WindscreenInput};
use rsz_render::*;
use scene::{HERE, drifted, from_to, marks_in_the_yard, over_the_yard, winter, yard};

/// What the weather is like, and from where one looks.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Day {
    /// Without a cloud.
    Bare,
    Clear,
    Rain,
    Snow,
    Fog,
    Night,
    /// A wet night with fog, seen through the windscreen of a cab.
    Cab,
}

const DAYS: [Day; 6] = [Day::Clear, Day::Rain, Day::Snow, Day::Fog, Day::Night, Day::Cab];

struct Station {
    stage: Stage,
    ways: Vec<Way>,
    marks: Vec<Mark>,
    instances: Vec<Instance>,
    cab: Vec<Instance>,
    panes: Panes,
    avatars: Vec<Avatar>,
    lamps: Vec<Lamp>,
    wires: Vec<Wire>,
}

/// Where the cab stands, and half of its windscreen.
const CAB: DVec3 = DVec3::new(0.0, 2.4, -14.0);
const GLASS: Vec2 = Vec2::new(0.9, 0.5);

fn settings(quality: Quality, anti_aliasing: AntiAliasing) -> Settings {
    Settings {
        anti_aliasing,
        upload_bytes: 1 << 30,
        ..Settings::of(quality)
    }
}

impl Station {
    fn new(size: (u32, u32), settings: Settings) -> Option<Self> {
        Self::on(Stage::new(size, settings)?)
    }

    fn on(mut stage: Stage) -> Option<Self> {
        let ways = yard(&mut stage).ways;
        let place = |x: f64, y: f64, z: f64| HERE + DVec3::new(x, y, z);

        // a signal, whose point of light looks to the south
        let mut light = Submodel::new(
            "light",
            Kind::Light(Light {
                cos_falloff: 0.0,
                cos_hotspot: 0.5,
                ..Light::default()
            }),
        );
        light.diffuse = Vec3::new(1.0, 0.1, 0.1);
        light.transform = Mat4::from_rotation_y(std::f32::consts::PI);
        let mut model = Model::default();
        model.add(None, light);
        let mut signal = PreparedModel::new(&model, &ModelMaterials::default(), &PrepareOptions::default());
        let black = stage.colour([12, 12, 12, 255]);
        let (mut board, indices) = plate(Vec2::new(0.3, 0.5));
        for corner in &mut board {
            corner.position.z = 0.1;
        }
        signal.add_mesh(&board, &indices, black);
        let signal = stage.supply("signal", signal);

        // a wagon which mirrors, on the track
        let resources = &mut stage.renderer.resources;
        let paint = resources.texture("paint", Role::Diffuse);
        resources.supply_texture(paint, PreparedTexture::plain([30, 70, 120, 255]));
        let paint = resources.material(MaterialDesc {
            features: Features::NONE,
            reflection: 0.5,
            glossiness: 60.0,
            ..MaterialDesc::of_texture(paint)
        });
        let wagon = scene::blocks(&[(Vec3::new(-1.4, 1.0, -8.0), Vec3::new(1.4, 4.0, 8.0))]);
        let wagon = stage.model("wagon", wagon, paint);

        // the cab: a floor, a roof and a desk around the glass
        let grey = stage.colour([110, 112, 116, 255]);
        let walls = scene::blocks(&[
            (Vec3::new(-1.3, -1.2, -1.0), Vec3::new(1.3, -1.1, 1.0)),
            (Vec3::new(-1.3, 0.62, -1.0), Vec3::new(1.3, 0.7, 1.0)),
            (Vec3::new(-1.3, -1.1, 0.7), Vec3::new(1.3, -0.52, 1.0)),
            (Vec3::new(-0.5, -0.52, 0.8), Vec3::new(-0.42, -0.45, 0.88)),
        ]);
        let walls = stage.model("cab", walls, grey);
        let resources = &mut stage.renderer.resources;
        let clear = resources.texture("clear glass", Role::Diffuse);
        resources.supply_texture(clear, PreparedTexture::plain([255, 255, 255, 0]));
        let glass = resources.material(MaterialDesc {
            features: Features::WIPED | Features::TWO_SIDED,
            opacity: Some(0.0),
            special: glam::Vec4::new(200.0, 1.0, 0.0, 0.0),
            ..MaterialDesc::of_texture(clear)
        });
        let mut pane = plate(GLASS);
        for corner in &mut pane.0 {
            corner.position.z = 0.95;
            corner.uv.y = 1.0 - corner.uv.y;
        }
        let corners = &pane.0;
        let triangles = pane.1.as_chunks::<3>().0.iter().map(|three| {
            (
                three.map(|index| corners[index as usize].position),
                three.map(|index| corners[index as usize].uv),
            )
        });
        let panes = Panes::of_mesh(triangles, Vec3::ZERO, None);
        let glass = stage.model("windscreen", pane, glass);

        let world = |x: f64, y: f64, z: f64| DMat4::from_translation(place(x, y, z));
        let instances = vec![
            thing(1, wagon, world(0.0, 0.4, 26.0)),
            Instance {
                states: [SubmodelState {
                    submodel: 0,
                    emission: Some(1.0),
                    ..SubmodelState::default()
                }]
                .into(),
                ..thing(2, signal, world(3.4, 3.2, 15.0))
            },
        ];
        let inside = |id, model| Instance {
            place: Surrounding::Inside,
            ..thing(id, model, DMat4::from_translation(HERE + CAB))
        };
        let cab = vec![inside(3, walls), inside(4, glass)];
        let lamps = (0..5)
            .map(|number| Lamp {
                position: place(-3.2, 5.0, f64::from(number) * 9.0),
                colour: Vec3::new(1.0, 0.75, 0.4) * 14.0,
                range: 22.0,
                shadows: true,
                beam: 0.5,
                shape: LampShape::Cone {
                    direction: Vec3::NEG_Y,
                    inner: 0.9,
                    outer: 1.2,
                },
                ..Lamp::default()
            })
            .chain([
                Lamp::headlight(place(0.7, 1.6, 17.9), Vec3::new(0.0, -0.06, -1.0), Vec3::ONE, 1.5),
                Lamp {
                    position: HERE + CAB + DVec3::new(0.0, 0.5, 0.0),
                    colour: Vec3::splat(0.4),
                    range: 3.0,
                    shadows: true,
                    ..Lamp::default()
                },
            ])
            .collect();
        let avatars = (0..3)
            .map(|number| Avatar {
                motion: Motion {
                    walk: 1.0,
                    ..Motion::default()
                },
                ..Avatar::new(number, world(-3.0 - number as f64, 0.1, 6.0 + number as f64))
            })
            .collect();
        let wires = [0.0, 1.3]
            .map(|up| Wire {
                from: place(0.0, 5.6 + up, -60.0),
                to: place(0.0, 5.6 + up, 120.0),
                ..Wire::default()
            })
            .to_vec();
        Some(Self {
            stage,
            ways,
            marks: marks_in_the_yard(),
            instances,
            cab,
            panes,
            avatars,
            lamps,
            wires,
        })
    }

    /// Draws so many frames, the first one after a cut.
    fn draw(&mut self, day: Day, frames: usize) -> Picture {
        let smoke = EmitterTemplate::parse("smokesource_test", "", &rsz_text::Diagnostics::default());
        let place = |x: f64, y: f64, z: f64| HERE + DVec3::new(x, y, z);
        let clouds = [CloudLayer {
            cover: if matches!(day, Day::Rain | Day::Snow | Day::Cab) {
                1.0
            } else {
                0.5
            },
            base: 1200.0,
            top: 2400.0,
            density: 1.0,
            shape: CloudShape::CUMULUS,
        }];
        let instances: Vec<Instance> = if day == Day::Cab {
            self.instances.iter().chain(&self.cab).cloned().collect()
        } else {
            self.instances.clone()
        };
        let dry = [Shelter {
            centre: HERE + CAB - DVec3::Y * 0.25,
            rotation: glam::DQuat::IDENTITY,
            half: Vec3::new(1.3, 0.95, 0.95),
        }];
        for number in 0..frames {
            let emitters = [
                Emitter {
                    rate: 40.0,
                    burning: true,
                    ..Emitter::new(11, &smoke, place(-16.0, 5.0, 27.0))
                },
                Emitter {
                    axis: Vec3::X,
                    rate: 60.0,
                    ..Emitter::new(12, &EmitterTemplate::STEAM_JET, place(1.5, 1.0, 20.0))
                },
            ];
            let passing = [Passing {
                snow: if day == Day::Snow { 0.6 } else { 0.0 },
                leaves: 0.2,
                water: if day == Day::Rain { 0.5 } else { 0.0 },
                ..Passing::new(
                    13,
                    place(0.0, 0.4, 26.0),
                    Vec3::NEG_Z,
                    20.0,
                    Vec3::new(16.0, 2.8, 3.8),
                )
            }];
            let wet = matches!(day, Day::Rain | Day::Cab);
            let weather = Weather {
                rain: if wet { 0.8 } else { 0.0 },
                snow: if day == Day::Snow { 0.7 } else { 0.0 },
                wetness: if wet { 1.0 } else { 0.0 },
                snow_cover: if day == Day::Snow { 1.0 } else { 0.0 },
                wind: Vec2::new(3.0, 1.0),
                gusts: None,
                dry: if day == Day::Cab { &dry } else { &[] },
            };
            let moment = |sky: Sky, overcast| Sky { overcast, ..sky };
            let sky = match day {
                Day::Bare => moment(noon(), 0.0),
                Day::Clear => moment(noon(), 0.3),
                Day::Rain => moment(noon(), 1.5),
                Day::Snow => moment(winter(), 1.4),
                Day::Fog => moment(winter(), 0.6),
                Day::Night => moment(night(), 0.2),
                Day::Cab => moment(night(), 1.5),
            };
            let foggy = matches!(day, Day::Fog | Day::Cab);
            let phase = (number % 30) as f32 / 30.0;
            let blade = GLASS.x * (1.0 - 2.0 * phase);
            let blades = [Blade {
                from: Vec3::new(blade, -GLASS.y, 0.95),
                to: Vec3::new(blade, GLASS.y * 0.6, 0.95),
            }];
            let mut camera = if day == Day::Cab {
                from_to([0.0, 2.45, -14.3], [0.0, 2.3, 0.0])
            } else {
                over_the_yard()
            };
            camera.position.x += number as f64 * 0.004;
            camera.near = 0.05;
            let transform = DMat4::from_translation(HERE + CAB);
            self.stage.draw(&Frame {
                camera,
                sky,
                weather,
                fog: Fog {
                    visibility: if foggy { 900.0 } else { 15_000.0 },
                    ground: foggy.then_some(GroundFog {
                        visibility: 120.0,
                        thickness: 6.0,
                    }),
                    level: HERE.y,
                },
                instances: &instances,
                avatars: &self.avatars,
                lamps: if matches!(day, Day::Night | Day::Cab | Day::Fog) {
                    &self.lamps
                } else {
                    &[]
                },
                wires: &self.wires,
                cut: number == 0,
                picture: PictureInput::default(),
                sky_volume: SkyVolumeInput {
                    clouds: if day == Day::Bare { &[] } else { &clouds },
                    ..SkyVolumeInput::default()
                },
                particles: ParticleInput {
                    emitters: &emitters,
                    passing: &passing,
                    ..ParticleInput::default()
                },
                ground: GroundInput {
                    snow: Some(if day == Day::Snow {
                        drifted(0.2)
                    } else {
                        drifted(0.0)
                    }),
                    water: wet.then_some(SurfaceWater {
                        film: 1.0,
                        standing: Some(0.8),
                        ice: 0.0,
                    }),
                    ways: &self.ways,
                    marks: if number == 0 && day == Day::Snow {
                        &self.marks
                    } else {
                        &[]
                    },
                    ..GroundInput::default()
                },
                lamp_effects: LampEffectInput {
                    cab: (day == Day::Cab).then_some(CabSpace {
                        transform,
                        low: Vec3::new(-1.3, -1.2, -1.0),
                        high: Vec3::new(1.3, 0.7, 1.0),
                    }),
                    still_version: 1,
                    meter: None,
                    daylight: None,
                },
                windscreen: WindscreenInput {
                    cab: (day == Day::Cab).then_some(WetCab {
                        velocity: Vec3::Z * 12.0,
                        blades: &blades,
                        ..WetCab::new(transform, &self.panes)
                    }),
                },
                ..Frame::default()
            });
        }
        self.stage.read()
    }
}

/// Everything that can be told of any sound picture.
fn check(picture: &Picture, day: Day, what: &str) {
    let (width, height) = (picture.width, picture.height);
    let whole = picture.average(0..width, 0..height);
    let bright = match day {
        Day::Night | Day::Cab => 4.0..330.0,
        _ => 120.0..640.0,
    };
    assert!(bright.contains(&whole), "{what} {day:?}: {whole}");
    // a square of nothing in the middle of a picture is a number which is none, spread by a blur
    let black = (0..height / 8 * (width / 8))
        .filter(|cell| {
            let (x, y) = (cell % (width / 8) * 8, cell / (width / 8) * 8);
            picture.average(x..x + 8, y..y + 8) == 0.0
        })
        .count();
    let most = if matches!(day, Day::Night | Day::Cab) {
        0.6
    } else {
        0.02
    };
    assert!(
        (black as f32) < most * (width * height / 64) as f32,
        "{what} {day:?}: {black} black squares"
    );
}

fn at_level(quality: Quality, kind: AntiAliasing) {
    let Some(mut station) = Station::new((480, 270), settings(quality, kind)) else {
        return;
    };
    for day in DAYS {
        let picture = station.draw(day, 14);
        picture.save(&format!("together {quality:?} {day:?} {kind:?}"));
        check(&picture, day, &format!("{quality:?} {kind:?}"));
    }
}

/// One test for each, so that they can run side by side.
macro_rules! levels {
    ($($name:ident: $quality:ident, $kind:expr;)*) => {
        $(#[test]
        fn $name() {
            at_level(Quality::$quality, $kind);
        })*
    };
}

levels! {
    low_draws_every_weather: Low, AntiAliasing::None;
    low_draws_every_weather_with_samples: Low, AntiAliasing::Samples(4);
    low_draws_every_weather_blended: Low, AntiAliasing::Temporal;
    medium_draws_every_weather: Medium, AntiAliasing::None;
    medium_draws_every_weather_with_samples: Medium, AntiAliasing::Samples(4);
    medium_draws_every_weather_blended: Medium, AntiAliasing::Temporal;
    high_draws_every_weather: High, AntiAliasing::None;
    high_draws_every_weather_with_samples: High, AntiAliasing::Samples(4);
    high_draws_every_weather_blended: High, AntiAliasing::Temporal;
    ultra_draws_every_weather: Ultra, AntiAliasing::None;
    ultra_draws_every_weather_with_samples: Ultra, AntiAliasing::Samples(4);
    ultra_draws_every_weather_blended: Ultra, AntiAliasing::Temporal;
}

/// Pictures of the same scene and exposure, with some of the effects.
fn compared(day: Day, all: &[Settings]) -> Option<Vec<Picture>> {
    let mut pictures = Vec::new();
    for settings in all {
        let mut station = Station::new((480, 270), settings.clone())?;
        pictures.push(station.draw(day, 20));
    }
    Some(pictures)
}

fn high_but_steady() -> Settings {
    Settings {
        auto_exposure: false,
        bloom: false,
        ..settings(Quality::High, AntiAliasing::Samples(4))
    }
}

#[test]
fn nothing_is_darkened_or_lit_twice_in_the_open() {
    let steady = high_but_steady();
    let plain = Settings {
        anti_aliasing: AntiAliasing::Samples(4),
        ..plain_settings()
    };
    let Some(pictures) = compared(Day::Bare, &[plain, steady]) else {
        return;
    };
    for (name, picture) in ["plain", "all"].iter().zip(&pictures) {
        picture.save(&format!("open {name}"));
    }
    // the middle of the road, the ground and the ballast, in the sun, away from everything that stands there
    for (what, x, y) in [
        ("road", 318..342, 146..154),
        ("ground", 60..110, 225..250),
        ("ballast", 160..176, 230..250),
    ] {
        let [plain, all] = [0, 1].map(|index| pictures[index].average(x.clone(), y.clone()));
        println!("{what}: {plain} without the effects, {all} with them");
        assert!(
            (all / plain - 1.0).abs() < 0.08,
            "{what}: {plain} without the effects, {all} with them"
        );
    }
}

#[test]
fn a_shaded_place_is_as_dark_as_its_reasons_and_not_darker() {
    // under the roof beside the track: its shadow, the dark places and the corners all say something of the light there
    let steady = high_but_steady();
    let nothing = plain_settings();
    let base = Settings {
        picture: nothing.picture.clone(),
        lamp_effects: nothing.lamp_effects.clone(),
        contact: nothing.contact.clone(),
        ..steady.clone()
    };
    let only = |change: &dyn Fn(&mut Settings)| {
        let mut settings = base.clone();
        change(&mut settings);
        settings
    };
    let all = [
        base.clone(),
        only(&|settings| settings.lamp_effects = steady.lamp_effects.clone()),
        only(&|settings| {
            settings.picture = steady.picture.clone();
            settings.contact = steady.contact.clone();
        }),
        steady.clone(),
    ];
    let mut light = Vec::new();
    for settings in all {
        let Some(mut station) = Station::new((480, 270), settings) else {
            return;
        };
        station.draw(Day::Clear, 1);
        let frame = Frame {
            camera: from_to([-9.0, 2.0, 0.0], [-15.5, 0.6, 10.0]),
            sky: noon(),
            ..Frame::default()
        };
        for _ in 0..30 {
            station.stage.draw(&frame);
        }
        let picture = station.stage.read();
        picture.save(&format!("under the roof {}", light.len()));
        // the ground in the middle under the roof
        light.push(picture.average(225..255, 150..165));
    }
    let [base, dark, corners, together] = light[..] else {
        panic!("four pictures")
    };
    println!("without {base}, dark places {dark}, corners {corners}, together {together}");
    assert!(dark < base, "a roof keeps light out: {dark} of {base}");
    assert!(
        together > 0.85 * dark * (corners / base),
        "without {base}, dark places {dark}, corners {corners}, together {together}"
    );
}

#[test]
fn it_goes_on_through_other_sizes_and_settings() {
    // a card of its own: the other tests of this program run at the same time, and what they hold would be counted too
    let Some(mut station) = own_gpu()
        .map(|gpu| Stage::on(&gpu, (480, 270), settings(Quality::High, AntiAliasing::Temporal)))
        .and_then(Station::on)
    else {
        return;
    };
    let gpu = station.stage.renderer.gpu.clone();
    let mut held = Vec::new();
    for turn in 0..7 {
        for (size, scale, quality, kind) in [
            ((480, 270), 1.0, Quality::High, AntiAliasing::Temporal),
            ((321, 183), 0.67, Quality::High, AntiAliasing::Temporal),
            ((640, 200), 0.5, Quality::Medium, AntiAliasing::Samples(4)),
            ((64, 400), 1.0, Quality::Low, AntiAliasing::None),
        ] {
            station.stage.target = rsz_render::capture::Offscreen::new(&gpu, size.0, size.1);
            station.stage.renderer.set_settings(Settings {
                render_scale: scale,
                ..settings(quality, kind)
            });
            let picture = station.draw(Day::Rain, 3);
            check(&picture, Day::Rain, &format!("turn {turn} {size:?} {scale}"));
        }
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the card goes on");
        held.push(
            gpu.device
                .generate_allocator_report()
                .map(|report| report.total_allocated_bytes),
        );
    }
    // how much is held at a moment differs by what the driver has not yet let go, but it does not grow from turn to turn
    let held: Vec<u64> = held.into_iter().flatten().collect();
    println!(
        "{:?} MB",
        held.iter().map(|bytes| bytes >> 20).collect::<Vec<_>>()
    );
    if let [_, early @ .., a, b, c] = &held[..] {
        let most = early.iter().copied().max().unwrap_or(0);
        assert!(*a.min(b).min(c) <= most + most / 20, "{held:?}");
    }
}

/// Who changes the light in the open: each group of effects alone. For somebody who wants to know, with `--ignored`.
#[test]
#[ignore = "prints numbers to look at"]
fn who_changes_the_light_in_the_open() {
    let steady = high_but_steady();
    let plain = Settings {
        anti_aliasing: AntiAliasing::Samples(4),
        ..plain_settings()
    };
    type Change<'a> = &'a dyn Fn(&mut Settings, &Settings);
    let groups: [(&str, Change<'_>); 8] = [
        ("nothing", &|_, _| {}),
        ("picture", &|to, from| to.picture = from.picture.clone()),
        ("ground", &|to, from| to.ground = from.ground.clone()),
        ("particles", &|to, from| to.particles = from.particles.clone()),
        ("sky volume", &|to, from| to.sky_volume = from.sky_volume.clone()),
        ("lamps", &|to, from| to.lamp_effects = from.lamp_effects.clone()),
        ("contact", &|to, from| to.contact = from.contact.clone()),
        ("everything", &|to, from| *to = from.clone()),
    ];
    for (name, change) in groups {
        let mut settings = plain.clone();
        change(&mut settings, &steady);
        let Some(pictures) = compared(Day::Bare, &[settings]) else {
            return;
        };
        let picture = &pictures[0];
        picture.save(&format!("open {name}"));
        println!(
            "{name}: road {:.0}, ground {:.0}, all {:.0}",
            picture.average(318..342, 146..154),
            picture.average(60..110, 225..250),
            picture.average(0..480, 0..270)
        );
    }
}
