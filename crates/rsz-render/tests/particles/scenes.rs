// SPDX-License-Identifier: MPL-2.0
//! Scenes of what flies through the air, to look at with `RSZ_RENDER_PICTURES` set to a folder, and what they cost the card.

use super::*;

pub struct Yard {
    pub stage: Stage,
    pub things: Vec<Instance>,
    /// How far north the train is.
    way: f64,
}

/// A box of 20 x 3 x 4 m on the ground, made of its six sides.
fn hull(size: Vec3) -> (Vec<mesh::MeshVertex>, Vec<u32>) {
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    let half = size * 0.5;
    for normal in [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z] {
        let across = if normal.y.abs() > 0.5 { Vec3::X } else { Vec3::Y };
        let along = across.cross(normal);
        let first = vertices.len() as u32;
        for (u, v) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            vertices.push(mesh::MeshVertex {
                position: (normal + across * v - along * u) * half + Vec3::Y * (half.y + 0.9),
                normal,
                uv: Vec2::ZERO,
            });
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|index| first + index));
    }
    (vertices, indices)
}

impl Yard {
    /// A track with a train of `count` vehicles on it, their middles 21 m apart along `z`, the first at 0.
    pub fn new(size: (u32, u32), settings: Settings, count: usize) -> Option<Self> {
        let mut stage = Stage::new(
            size,
            Settings {
                upload_bytes: 1 << 30,
                ..settings
            },
        )?;
        let grass = stage.colour([92, 104, 66, 255]);
        let ballast = stage.colour([112, 106, 98, 255]);
        let steel = stage.colour([120, 120, 125, 255]);
        let paint = stage.colour([54, 88, 70, 255]);
        let ground = stage.model("grass", floor(1500.0), grass);
        let bed = stage.model("bed", hull(Vec3::new(3.4, 0.3, 800.0)), ballast);
        let rail = stage.model("rail", hull(Vec3::new(0.07, 0.16, 800.0)), steel);
        let body = stage.model("body", hull(Vec3::new(3.0, 3.2, 20.0)), paint);
        let mut things = vec![
            thing(1, ground, at(0.0, -0.45, 0.0)),
            thing(2, bed, at(0.0, -1.35, 0.0)),
            thing(3, rail, at(0.75, -1.06, 0.0)),
            thing(4, rail, at(-0.75, -1.06, 0.0)),
        ];
        for index in 0..count {
            things.push(thing(10 + index as u64, body, at(0.0, 0.0, -21.0 * index as f64)));
        }
        Some(Self {
            stage,
            things,
            way: 0.0,
        })
    }

    /// Empties the air, and puts the train where it is at its first place after so many seconds.
    pub fn begin(&mut self, frame: &Frame<'_>, speed: f64, seconds: f64) {
        self.way = -speed * seconds;
        self.stage.draw(&Frame {
            camera: Camera::looking_at(DVec3::X * 1e5, DVec3::ZERO),
            particles: ParticleInput::default(),
            cut: true,
            ..*frame
        });
    }

    /// The end of so many seconds from the beginning.
    pub fn scene(
        &mut self,
        frame: &Frame<'_>,
        speed: f64,
        along: bool,
        seconds: f64,
        input: impl Fn(f64) -> (Vec<Emitter<'static>>, Vec<Passing>, Vec<ElectricArc>),
    ) -> Picture {
        self.begin(frame, speed, seconds);
        self.roll(frame, speed, along, seconds, input)
    }

    /// Goes on for `seconds` with the train at a speed towards the north, the camera going along with it or standing.
    pub fn roll(
        &mut self,
        frame: &Frame<'_>,
        speed: f64,
        along: bool,
        seconds: f64,
        input: impl Fn(f64) -> (Vec<Emitter<'static>>, Vec<Passing>, Vec<ElectricArc>),
    ) -> Picture {
        let steps = (seconds * 60.0) as u32;
        for step in 0..steps {
            self.way += speed / 60.0;
            let way = self.way;
            let mut things = self.things.clone();
            for thing in &mut things[4..] {
                thing.transform.w_axis.z += way;
            }
            let (emitters, passing, arcs) = input(way);
            let mut camera = frame.camera;
            if along {
                camera.position.z += way;
            }
            self.stage.draw(&Frame {
                camera,
                elapsed: 1.0 / 60.0,
                instances: &things,
                cut: step == 0,
                particles: ParticleInput {
                    emitters: &emitters,
                    passing: &passing,
                    arcs: &arcs,
                    temperature: 8.0,
                    ..ParticleInput::default()
                },
                ..*frame
            });
        }
        self.stage.read()
    }
}

pub fn vehicle(index: usize, way: f64, speed: f32) -> Passing {
    Passing::new(
        index as u64,
        DVec3::new(0.0, 0.0, way - 21.0 * index as f64),
        Vec3::Z,
        speed,
        Vec3::new(20.0, 3.0, 4.2),
    )
}

pub fn evening() -> sky::Sky {
    sky::Sky {
        moment: sky::Moment {
            hours: 16.3,
            ..noon().moment
        },
        overcast: 0.3,
        ..sky::Sky::default()
    }
}

#[test]
#[ignore = "pictures to look at: set RSZ_RENDER_PICTURES"]
fn pictures_to_look_at() {
    let settings = Settings::of(Quality::High);
    let Some(mut yard) = Yard::new((1280, 720), settings, 4) else {
        return;
    };
    let camera = |eye: DVec3, look: DVec3| Camera {
        fov: 0.8,
        ..Camera::looking_at(eye, look)
    };
    let beside = camera(DVec3::new(15.0, 3.0, 17.0), DVec3::new(0.0, 3.6, -8.0));
    let frame = Frame {
        camera: beside,
        sky: evening(),
        ..Frame::default()
    };
    let diesel = kept(EmitterTemplate {
        spawn_rate: 45.0,
        inclination: [0.0, 25.0],
        velocity: [1.5, 2.6],
        size: [0.4, 0.9],
        opacity: [0.35, 0.8],
        colour: Vec3::splat(0.13),
        terminal_velocity: None,
        spread: 0.0,
        size_change: particles::Change {
            step: 0.8,
            min: 0.1,
            max: 15.0,
        },
        opacity_change: particles::Change {
            step: -0.15,
            min: 0.0,
            max: 1.0,
        },
        ..EmitterTemplate::STEAM
    });
    let smoke = move |template: &'static EmitterTemplate, speed: f32| {
        move |way: f64| {
            let emitters = vec![Emitter {
                vehicle_speed: Some(speed),
                ..Emitter::new(1, template, DVec3::new(0.0, 4.2, way + 5.0))
            }];
            (emitters, vec![vehicle(0, way, speed)], vec![])
        }
    };
    yard.scene(&frame, 0.0, false, 6.0, smoke(diesel, 0.0))
        .save("1 diesel standing");
    yard.scene(&frame, 8.0, true, 6.0, smoke(diesel, 8.0))
        .save("2 diesel at 30 km per hour");
    let steam = |way: f64| {
        let side = |x: f64, id| Emitter {
            axis: Vec3::new(x as f32, 0.05, 0.3),
            ..Emitter::new(
                id,
                &EmitterTemplate::STEAM_JET,
                DVec3::new(x * 1.4, 0.8, way + 9.0),
            )
        };
        let top = DVec3::new(0.0, 4.3, way + 7.0);
        let emitters = vec![
            Emitter::new(1, &EmitterTemplate::STEAM, top),
            Emitter::new(2, &EmitterTemplate::COAL_SMOKE, top),
            side(1.0, 3),
            side(-1.0, 4),
            Emitter::new(5, &EmitterTemplate::CINDERS, top),
        ];
        (emitters, vec![vehicle(0, way, 4.0)], vec![])
    };
    yard.scene(&frame, 4.0, true, 6.0, steam).save("3 steam");
    let headlight = |colour| {
        Lamp::headlight(
            DVec3::new(8.0, 1.8, 20.0),
            Vec3::new(-0.35, 0.12, -1.0),
            colour,
            1.6,
        )
    };
    let lamps = [
        headlight(Vec3::new(1.0, 0.9, 0.7)),
        Lamp {
            position: DVec3::new(-3.0, 5.0, 2.0),
            colour: Vec3::new(14.0, 7.0, 2.0),
            range: 30.0,
            ..Lamp::default()
        },
    ];
    let dark = Frame {
        sky: night(),
        lamps: &lamps,
        ..frame
    };
    yard.scene(&dark, 0.0, false, 6.0, steam).save("4 steam at night");

    let winter = Frame {
        weather: Weather {
            snow_cover: 1.0,
            ..Weather::default()
        },
        camera: camera(DVec3::new(11.0, 2.2, 14.0), DVec3::new(0.0, 1.5, -20.0)),
        ..frame
    };
    let wake = |snow: f32, leaves: f32, dust: f32, water: f32| {
        move |way: f64| {
            let passing = (0..4)
                .map(|index| Passing {
                    snow,
                    leaves,
                    dust,
                    water,
                    ..vehicle(index, way, 33.0)
                })
                .collect();
            (vec![], passing, vec![])
        }
    };
    yard.scene(&winter, 33.0, true, 5.0, wake(1.0, 0.0, 0.0, 0.0))
        .save("5 snow whirled up");
    let behind = Frame {
        camera: camera(DVec3::new(9.0, 3.0, -115.0), DVec3::new(0.0, 1.5, -60.0)),
        ..winter
    };
    yard.scene(&behind, 33.0, true, 5.0, wake(1.0, 0.0, 0.0, 0.0))
        .save("6 snow behind a train");
    let low = Frame {
        camera: camera(DVec3::new(5.5, 1.2, -78.0), DVec3::new(0.0, 0.8, -66.0)),
        ..frame
    };
    yard.scene(&low, 33.0, false, 5.0, wake(0.0, 1.0, 0.3, 0.0))
        .save("7 leaves");
    yard.scene(&behind, 33.0, true, 5.0, wake(0.0, 0.0, 1.0, 0.0))
        .save("8 dust");

    let sparks = |way: f64| {
        let arc = ElectricArc {
            id: 4,
            position: DVec3::new(0.2, 5.6, way + 4.0),
            velocity: Vec3::Z * 20.0,
            strength: 0.9,
            sparks: None,
        };
        let wheel = |id: u64, z: f64| Emitter {
            axis: Vec3::new(0.15, 0.1, -1.0).normalize(),
            carried: Vec3::Z * 12.0,
            rate: 260.0,
            ground: Some(-0.2),
            ..Emitter::new(id, &EmitterTemplate::WHEEL_SPARKS, DVec3::new(0.8, 0.02, way + z))
        };
        (
            vec![wheel(1, 7.0), wheel(2, 4.5), wheel(3, -6.0)],
            vec![],
            vec![arc],
        )
    };
    yard.scene(&Frame { lamps: &[], ..dark }, 20.0, true, 2.0, sparks)
        .save("9 arc and sparks at night");
    yard.scene(&frame, 20.0, true, 2.0, sparks)
        .save("10 arc and sparks by day");

    let covered = sky::Sky {
        overcast: 1.6,
        ..noon()
    };
    let rainy = |rain, snow, wind| Frame {
        sky: covered,
        weather: Weather {
            rain,
            snow,
            wetness: rain,
            snow_cover: snow,
            wind: Vec2::new(wind, 2.0),
            ..Weather::default()
        },
        camera: camera(DVec3::new(5.0, 1.7, 12.0), DVec3::new(0.5, 1.0, 0.0)),
        ..Frame::default()
    };
    let none = |_: f64| (vec![], vec![], vec![]);
    yard.scene(&rainy(1.0, 0.0, 4.0), 0.0, false, 1.0, none)
        .save("11 rain");
    yard.scene(&rainy(0.0, 1.0, 4.0), 0.0, false, 1.0, none)
        .save("12 snowfall");
    yard.scene(
        &Frame {
            sky: night(),
            lamps: &lamps,
            ..rainy(1.0, 0.0, 4.0)
        },
        0.0,
        false,
        1.0,
        none,
    )
    .save("13 rain at night");
    yard.scene(
        &Frame {
            sky: night(),
            lamps: &lamps,
            ..rainy(0.0, 1.0, 4.0)
        },
        0.0,
        false,
        1.0,
        none,
    )
    .save("14 snowfall at night");
}

/// How long the card works on it, at 1920x1080, for each level: `--ignored --nocapture --test-threads 1`.
#[test]
#[ignore = "a measurement"]
fn what_it_costs() {
    let camera = Camera {
        fov: 0.8,
        ..Camera::looking_at(DVec3::new(14.0, 3.0, 18.0), DVec3::new(0.0, 3.0, -12.0))
    };
    let chimneys = kept(EmitterTemplate {
        spawn_rate: 5.0,
        size: [3.0, 5.0],
        opacity: [0.2, 0.75],
        opacity_change: particles::Change {
            step: -0.02,
            min: 0.0,
            max: 1.0,
        },
        size_change: particles::Change {
            step: 1.5,
            min: 0.1,
            max: 20.0,
        },
        terminal_velocity: None,
        ..EmitterTemplate::STEAM
    });
    let smoke = |count: usize| {
        move |way: f64| {
            let engines = (0..count as u64).map(|index| Emitter {
                rate: 60.0,
                ..Emitter::new(
                    index,
                    &EmitterTemplate::COAL_SMOKE,
                    DVec3::new(
                        (index % 5) as f64 * -9.0,
                        4.2,
                        way + 5.0 - (index / 5) as f64 * 21.0,
                    ),
                )
            });
            let far = (0..count as u64).map(|index| Emitter {
                burning: true,
                ..Emitter::new(
                    1000 + index,
                    chimneys,
                    DVec3::new(-200.0 + index as f64 * 17.0, 20.0, -300.0),
                )
            });
            (engines.chain(far).collect::<Vec<_>>(), vec![], vec![])
        }
    };
    let wake = |way: f64| {
        let passing = (0..8)
            .map(|index| Passing {
                snow: 1.0,
                leaves: 0.5,
                ..vehicle(index, way, 30.0)
            })
            .collect();
        let arcs = vec![ElectricArc {
            id: 1,
            position: DVec3::new(0.0, 5.6, way),
            velocity: Vec3::Z * 30.0,
            strength: 1.0,
            sparks: None,
        }];
        (vec![], passing, arcs)
    };
    for quality in [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra] {
        let Some(mut yard) = Yard::new((1920, 1080), Settings::of(quality), 8) else {
            return;
        };
        yard.stage.renderer.measure(true);
        let frame = Frame {
            camera,
            sky: evening(),
            ..Frame::default()
        };
        let rain = Frame {
            weather: Weather {
                rain: 1.0,
                wind: Vec2::new(4.0, 0.0),
                ..Weather::default()
            },
            ..frame
        };
        let mut line = format!("{quality:?}:");
        let mut measure = |name: &str, frame: &Frame<'_>, speed, which: u32| {
            let mut times: Vec<[f32; 3]> = Vec::new();
            yard.begin(frame, speed, 0.0);
            for turn in 0..14 {
                // the picture from above is taken in every sixth frame
                let rain = f64::from(6 + turn % 7) / 60.0;
                match which {
                    0 => yard.roll(frame, speed, false, rain + 0.001, |_| (vec![], vec![], vec![])),
                    1 => yard.roll(
                        frame,
                        speed,
                        false,
                        if times.is_empty() { 5.0 } else { 0.35 },
                        smoke(1),
                    ),
                    2 => yard.roll(
                        frame,
                        speed,
                        false,
                        if times.is_empty() { 5.0 } else { 0.35 },
                        smoke(30),
                    ),
                    _ => yard.roll(
                        frame,
                        speed,
                        true,
                        if times.is_empty() { 4.0 } else { 0.35 },
                        wake,
                    ),
                };
                if let Some(last) = yard.stage.renderer.times() {
                    times.push([last.whole, last.of("particles"), last.of("rain from above")]);
                }
            }
            times.remove(0);
            times.sort_by(|a, b| a[1].total_cmp(&b[1]));
            let middle = times[times.len() / 2];
            // it is taken only now and then
            let above = times.iter().map(|time| time[2]).fold(0.0, f32::max);
            line += &format!(
                " {name} {:.2} of {:.2} (from above {:.2});",
                middle[1] + 0.0,
                middle[0],
                above
            );
        };
        measure("nothing", &frame, 0.0, 0);
        measure("an engine and a chimney", &frame, 0.0, 1);
        measure("30 engines and 30 chimneys", &frame, 0.0, 2);
        measure("snow, leaves and an arc of 8 coaches", &frame, 30.0, 3);
        measure("rain", &rain, 0.0, 0);
        println!("{line}");
    }
}
