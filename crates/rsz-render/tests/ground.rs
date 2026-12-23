// SPDX-License-Identifier: MPL-2.0
//! What lies on the ground and on things: src/ground.

mod common;

use common::*;
use glam::{DVec3, Vec2, Vec3};
use rsz_render::frame::{Instance, Weather};
use rsz_render::ground::*;
use rsz_render::material::{Features, MaterialDesc, Role};
use rsz_render::mesh::MeshVertex;
use rsz_render::sky::{Moment, Sky};
use rsz_render::*;

type Mesh = (Vec<MeshVertex>, Vec<u32>);

/// Appends a box.
fn block(mesh: &mut Mesh, low: Vec3, high: Vec3) {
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
        let base = mesh.0.len() as u32;
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            mesh.0.push(MeshVertex {
                position: centre + (normal + side * x + up * y) * half,
                normal,
                uv: Vec2::new(x, y) * Vec2::new((side * half).length(), (up * half).length()),
            });
        }
        mesh.1.extend([0, 1, 2, 0, 2, 3].map(|corner| base + corner));
    }
}

fn blocks(all: &[(Vec3, Vec3)]) -> Mesh {
    let mut mesh = Mesh::default();
    for &(low, high) in all {
        block(&mut mesh, low, high);
    }
    mesh
}

/// Land by a height for each place, with squares of `step` metres.
fn land(half: f32, step: f32, height: impl Fn(f32, f32) -> f32) -> Mesh {
    let count = (2.0 * half / step) as u32;
    let mut mesh = Mesh::default();
    for z in 0..=count {
        for x in 0..=count {
            let (px, pz) = (x as f32 * step - half, z as f32 * step - half);
            let slope = |dx: f32, dz: f32| height(px + dx, pz + dz) - height(px - dx, pz - dz);
            mesh.0.push(MeshVertex {
                position: Vec3::new(px, height(px, pz), pz),
                normal: Vec3::new(-slope(0.1, 0.0), 0.2, -slope(0.0, 0.1)).normalize(),
                uv: Vec2::new(px, pz) * 0.25,
            });
        }
    }
    let across = count + 1;
    for z in 0..count {
        for x in 0..count {
            let a = z * across + x;
            mesh.1
                .extend([a, a + across, a + 1, a + 1, a + across, a + across + 1]);
        }
    }
    mesh
}

/// Chance by a number, 0 to 1.
fn chance(number: u32) -> f32 {
    let mut state = number.wrapping_mul(0x9e37_79b1) ^ 0x5bd1_e995;
    state = (state ^ state >> 15).wrapping_mul(0x2c1b_3c6d);
    state = (state ^ state >> 12).wrapping_mul(0x297a_2d39);
    ((state ^ state >> 15) & 0xffff) as f32 / 65535.0
}

/// A texture of grains around a colour.
fn grains(stage: &mut Stage, name: &str, colour: [f32; 3], spread: f32, grain: u32) -> MaterialId {
    let side = 256_u32;
    let texels = (0..side * side)
        .flat_map(|index| {
            let (x, y) = (index % side, index / side);
            let of = |grain: u32| chance((y / grain) * side + x / grain + grain * 7919);
            let light = 1.0 + spread * ((of(grain) + 0.5 * of(1) + 0.5 * of(grain * 4)) - 1.0);
            let byte = |value: f32| (value * light).clamp(0.0, 255.0) as u8;
            [byte(colour[0]), byte(colour[1]), byte(colour[2]), 255]
        })
        .collect();
    let texture = stage.renderer.resources.texture(name, Role::Diffuse);
    let made = PreparedTexture::of_rgba(side, side, texels).expect("a texture");
    stage.renderer.resources.supply_texture(texture, made);
    stage.renderer.resources.material(MaterialDesc::of_texture(texture))
}

/// Where the scenes stand: far from the origin of the world.
const HERE: DVec3 = DVec3::new(20_480.0, 100.0, -30_700.0);

/// Heads of the rails over the ballast.
const RAIL: f32 = 0.18;

/// A track to the north, a road beside it, a house, a roof on posts, a noise barrier, a bank and a ditch.
struct Yard {
    ways: Vec<Way>,
    /// What moves, or nothing.
    instances: Vec<Instance>,
}

fn yard_height(x: f32, z: f32) -> f32 {
    let ditch = -0.7 * (-((x - 9.0) / 1.1).powi(2)).exp();
    let bank = 3.0 * (((x - 14.0) / 5.0).clamp(0.0, 1.0));
    let waves = 0.03 * (x * 0.9).sin() * (z * 0.7).cos();
    if x.abs() < 3.0 { 0.0 } else { ditch + bank + waves }
}

fn yard(stage: &mut Stage) -> Yard {
    let soil = grains(stage, "soil", [96.0, 84.0, 52.0], 0.5, 3);
    let stones = grains(stage, "stones", [112.0, 106.0, 100.0], 0.9, 2);
    let tar = grains(stage, "tar", [62.0, 62.0, 64.0], 0.35, 1);
    let wood = stage.colour([92, 70, 52, 255]);
    let steel = stage.colour([120, 100, 88, 255]);
    let plaster = stage.colour([176, 150, 118, 255]);
    let tiles = stage.colour([120, 52, 40, 255]);
    let concrete = stage.colour([150, 150, 146, 255]);

    let mut things: Vec<ModelId> = Vec::new();
    things.push(stage.model("land", land(180.0, 1.0, yard_height), soil));
    things.push(stage.model(
        "ballast",
        blocks(&[(Vec3::new(-2.0, -0.3, -180.0), Vec3::new(2.0, 0.25, 180.0))]),
        stones,
    ));
    let sleepers: Vec<_> = (-100..100)
        .map(|index| {
            let z = index as f32 * 0.6;
            (Vec3::new(-1.3, 0.2, z - 0.12), Vec3::new(1.3, 0.28, z + 0.12))
        })
        .collect();
    things.push(stage.model("sleepers", blocks(&sleepers), wood));
    let head = 0.25 + RAIL;
    let rails = [-0.7175_f32 - 0.035, 0.7175 + 0.035].map(|x| {
        (
            Vec3::new(x - 0.035, 0.27, -180.0),
            Vec3::new(x + 0.035, head, 180.0),
        )
    });
    things.push(stage.model("rails", blocks(&rails), steel));
    things.push(stage.model(
        "road",
        blocks(&[(Vec3::new(-10.5, -0.3, -180.0), Vec3::new(-4.5, 0.1, 180.0))]),
        tar,
    ));
    things.push(stage.model(
        "house",
        blocks(&[
            (Vec3::new(-20.0, -1.0, 22.0), Vec3::new(-13.0, 4.0, 32.0)),
            (Vec3::new(-20.5, 4.0, 21.5), Vec3::new(-12.5, 4.3, 32.5)),
        ]),
        plaster,
    ));
    // a roof on posts over a platform
    things.push(stage.model(
        "roof",
        blocks(&[(Vec3::new(-19.0, 3.2, 4.0), Vec3::new(-12.0, 3.4, 16.0))]),
        tiles,
    ));
    things.push(stage.model(
        "posts",
        blocks(&[
            (Vec3::new(-18.5, 0.0, 4.5), Vec3::new(-18.3, 3.2, 4.7)),
            (Vec3::new(-12.7, 0.0, 4.5), Vec3::new(-12.5, 3.2, 4.7)),
            (Vec3::new(-18.5, 0.0, 15.3), Vec3::new(-18.3, 3.2, 15.5)),
            (Vec3::new(-12.7, 0.0, 15.3), Vec3::new(-12.5, 3.2, 15.5)),
        ]),
        steel,
    ));
    things.push(stage.model(
        "barrier",
        blocks(&[(Vec3::new(5.0, -0.5, 14.0), Vec3::new(5.6, 2.2, 40.0))]),
        concrete,
    ));
    let still = things
        .iter()
        .map(|&model| thing(0, model, at(HERE.x, HERE.y, HERE.z)))
        .collect();
    let gpu = stage.renderer.gpu.clone();
    stage.renderer.scenery.add(&gpu, still, &[]);
    let way = |x: f64, y: f64, half_width, kind| Way {
        from: HERE + DVec3::new(x, y, -180.0),
        to: HERE + DVec3::new(x, y, 180.0),
        half_width,
        kind,
        snow: None,
    };
    Yard {
        ways: vec![
            way(0.0, f64::from(head), 1.3, WayKind::Rails),
            way(-7.5, 0.1, 3.0, WayKind::Road),
        ],
        instances: Vec::new(),
    }
}

/// A clear day in January, the sun in the south-west and low.
fn winter() -> Sky {
    Sky {
        moment: Moment {
            year: 2024,
            month: 1,
            day: 20,
            hours: 12.3,
        },
        ..Sky::default()
    }
}

fn from_to(from: [f64; 3], to: [f64; 3]) -> Camera {
    Camera::looking_at(HERE + DVec3::from_array(from), HERE + DVec3::from_array(to))
}

fn over_the_yard() -> Camera {
    from_to([1.5, 3.2, -9.0], [-3.0, 0.4, 12.0])
}

fn drifted(depth: f32) -> Snow {
    Snow {
        depth,
        drift: 0.8,
        drift_wind: Vec2::new(-9.0, 2.0),
        ..Snow::default()
    }
}

#[test]
fn more_snow_covers_more_of_the_ground() {
    let Some(mut stage) = Stage::new((160, 90), plain_settings()) else {
        return;
    };
    let soil = stage.colour([90, 70, 50, 255]);
    let ground = stage.model("ground", floor(60.0), soil);
    let wall = stage.plate(Vec2::new(3.0, 1.0), [90, 70, 50, 255]);
    let instances = [
        thing(1, ground, at(0.0, 0.0, 0.0)),
        thing(2, wall, at(0.0, 1.0, 14.0)),
    ];
    let camera = Camera::looking_at(DVec3::new(0.0, 6.0, 0.0), DVec3::new(0.0, 0.0, 14.0));
    let mut white = |snow_cover| {
        let picture = stage.shoot(&Frame {
            camera,
            sky: noon(),
            instances: &instances,
            weather: Weather {
                snow_cover,
                ..Weather::default()
            },
            ..Frame::default()
        });
        picture.save(&format!("snow cover {snow_cover}"));
        // snow is a little blue, the soil is brown
        let is_white = |[r, g, b]: [i32; 3]| r > 90 && b + 12 > g && b + 25 > r;
        let below = (40..90).flat_map(|y| (0..160).map(move |x| (x, y)));
        below.filter(|&(x, y)| is_white(picture.pixel(x, y))).count()
    };
    let covers = [0.0, 0.3, 0.6, 1.0].map(&mut white);
    assert_eq!(covers[0], 0, "{covers:?}");
    assert!(covers.is_sorted(), "{covers:?}");
    assert!(covers[1] < 6000 && covers[3] > 6000, "{covers:?}");
    assert!(covers[3] < 8000, "the wall stays bare: {covers:?}");
}

/// Pictures to look at, of everything there is. They are drawn only for somebody who wants them.
#[test]
fn pictures() {
    if std::env::var_os("RSZ_RENDER_PICTURES").is_none() {
        return;
    }
    let settings = Settings {
        upload_bytes: 1 << 30,
        ..Settings::default()
    };
    let Some(mut stage) = Stage::new((1280, 720), settings) else {
        return;
    };
    let yard = yard(&mut stage);
    let shoot = |stage: &mut Stage, name: &str, camera: Camera, weather: Weather<'_>, ground: GroundInput<'_>| {
        let frame = Frame {
            camera,
            sky: winter(),
            instances: &yard.instances,
            weather,
            ground: GroundInput {
                ways: &yard.ways,
                ..ground
            },
            ..Frame::default()
        };
        stage.shoot(&frame).save(name);
    };
    let still = Weather::default();
    let snow = |snow| GroundInput {
        snow: Some(snow),
        ..GroundInput::default()
    };
    shoot(&mut stage, "yard bare", over_the_yard(), still, GroundInput::default());
    for (name, depth) in [("1 cm", 0.01), ("4 cm", 0.04), ("20 cm", 0.2)] {
        let lying = Snow {
            depth,
            ..Snow::default()
        };
        shoot(&mut stage, &format!("yard {name}"), over_the_yard(), still, snow(lying));
    }
    shoot(&mut stage, "yard drifts", over_the_yard(), still, snow(drifted(0.25)));
    let side = from_to([-9.0, 2.0, 0.0], [-15.0, 0.6, 14.0]);
    shoot(&mut stage, "yard roof", side, still, snow(drifted(0.25)));
    let water = |film, standing, ice| GroundInput {
        water: Some(SurfaceWater {
            film,
            standing: Some(standing),
            ice,
        }),
        ..GroundInput::default()
    };
    let rain = Weather {
        rain: 0.6,
        ..Weather::default()
    };
    let road = from_to([-7.5, 1.7, -8.0], [-8.0, 0.0, 6.0]);
    shoot(&mut stage, "road rain", road, rain, water(1.0, 0.9, 0.0));
    shoot(&mut stage, "road drying", road, still, water(0.5, 0.7, 0.0));
    shoot(&mut stage, "road nearly dry", road, still, water(0.1, 0.4, 0.0));
    shoot(&mut stage, "road ice", road, still, water(0.1, 0.8, 1.0));

    // marks, seen before and after more snow has fallen
    let marks = marks_in_the_yard();
    let mut lying = Snow {
        depth: 0.18,
        ..Snow::default()
    };
    let marked = |lying| GroundInput {
        marks: &marks,
        ..snow(lying)
    };
    let feet = from_to([-3.4, 1.6, -3.2], [-3.4, 0.1, -0.6]);
    shoot(&mut stage, "marks feet", feet, still, marked(lying));
    let near = from_to([-2.9, 1.7, -6.0], [-4.0, 0.0, 3.0]);
    shoot(&mut stage, "marks", near, still, marked(lying));
    lying.brought += 0.1;
    shoot(&mut stage, "marks filled", near, still, snow(lying));
}

/// Steps between the track and the road, a car over the grass and onto the road, and a plough on the road.
fn marks_in_the_yard() -> Vec<Mark> {
    let place = |x: f64, z: f64| HERE + DVec3::new(x, 0.0, z);
    let mut marks: Vec<Mark> = (0..24)
        .map(|step| {
            let left = step % 2 == 0;
            let (x, z) = (
                if left { -3.3 } else { -3.5 },
                f64::from(step) * 0.7 - 4.0,
            );
            Mark {
                from: place(x, z),
                to: place(x, z + 0.17),
                half_width: 0.055,
                kind: if left {
                    MarkKind::LeftFoot
                } else {
                    MarkKind::RightFoot
                },
            }
        })
        .collect();
    for wheel in [0.0, 1.5] {
        let path = |step: i32| {
            let z = f64::from(step) * 0.25;
            place(-3.8 - wheel - 1.6 * (1.0 + (z * 0.12).tanh()), z)
        };
        marks.extend((-80..160).map(|step| Mark {
            from: path(step),
            to: path(step + 1),
            half_width: 0.1,
            kind: MarkKind::Tyre,
        }));
    }
    marks.push(Mark {
        from: place(-8.6, -20.0),
        to: place(-8.6, 25.0),
        half_width: 1.2,
        kind: MarkKind::Plough,
    });
    marks
}

/// A lake with a sloping bank and stones on its bottom.
#[test]
fn pictures_of_a_lake() {
    if std::env::var_os("RSZ_RENDER_PICTURES").is_none() {
        return;
    }
    let settings = Settings {
        upload_bytes: 1 << 30,
        ..Settings::default()
    };
    let Some(mut stage) = Stage::new((1280, 720), settings) else {
        return;
    };
    let water = lake(&mut stage);
    let camera = from_to([2.0, 1.8, -9.0], [-4.0, -0.5, 10.0]);
    let mut shoot = |name: &str, weather: Weather<'_>, ground: GroundInput<'_>, sky| {
        let frame = Frame {
            camera,
            sky,
            instances: std::slice::from_ref(&water),
            weather,
            ground,
            ..Frame::default()
        };
        stage.shoot(&frame).save(name);
    };
    let wind = |speed| Weather {
        wind: Vec2::new(speed, 0.0),
        ..Weather::default()
    };
    shoot("lake calm", wind(0.0), GroundInput::default(), noon());
    shoot("lake wind", wind(12.0), GroundInput::default(), noon());
    let rain = Weather {
        rain: 0.8,
        ..wind(3.0)
    };
    shoot("lake rain", rain, GroundInput::default(), noon());
    for (name, ice, depth) in [("half", 0.5, 0.0), ("ice", 1.0, 0.0), ("snow", 1.0, 0.1)] {
        let ground = GroundInput {
            lakes: Lakes {
                ice,
                ..Lakes::default()
            },
            snow: Some(Snow {
                depth,
                drift: 0.6,
                ..Snow::default()
            }),
            ..GroundInput::default()
        };
        shoot(&format!("lake {name}"), wind(2.0), ground, winter());
    }
}

fn lake(stage: &mut Stage) -> Instance {
    let sand = grains(stage, "sand", [168.0, 150.0, 112.0], 0.4, 2);
    let stone = grains(stage, "stone", [120.0, 116.0, 110.0], 0.5, 4);
    let bottom = land(120.0, 1.0, |x, z| {
        let far = (x * x + (z - 45.0) * (z - 45.0)).sqrt();
        ((far - 50.0) * 0.09).clamp(-3.5, 1.5) + 0.08 * (x * 0.8).sin() * (z * 0.6).sin()
    });
    let stones: Vec<_> = (0..60)
        .map(|number| {
            let place = Vec3::new(
                chance(number) * 24.0 - 14.0,
                0.0,
                chance(number + 500) * 22.0 - 6.0,
            );
            let far = (place.x * place.x + (place.z - 45.0).powi(2)).sqrt();
            let size = 0.15 + 0.35 * chance(number + 900);
            let middle = place + Vec3::Y * ((far - 50.0) * 0.09).clamp(-3.5, 1.5);
            (middle - size, middle + size)
        })
        .collect();
    let models = [
        stage.model("bottom", bottom, sand),
        stage.model("stones in the lake", blocks(&stones), stone),
    ];
    let still = models
        .map(|model| thing(0, model, at(HERE.x, HERE.y, HERE.z)))
        .to_vec();
    let gpu = stage.renderer.gpu.clone();
    stage.renderer.scenery.add(&gpu, still, &[]);
    let green = stage
        .renderer
        .resources
        .texture("green", Role::Diffuse);
    stage
        .renderer
        .resources
        .supply_texture(green, PreparedTexture::plain([255, 255, 255, 255]));
    let desc = MaterialDesc {
        features: Features::WATER,
        colour: Some(glam::Vec4::new(0.25, 0.36, 0.32, 0.4)),
        effects: Vec3::new(1.4, 0.0, 0.0),
        reflection: 0.9,
        glossiness: 3500.0,
        specular: Some(350.0),
        ..MaterialDesc::of_texture(green)
    };
    let material = stage.renderer.resources.material(desc);
    let model = stage.model("water", floor(70.0), material);
    thing(77, model, at(HERE.x, HERE.y, HERE.z + 45.0))
}
