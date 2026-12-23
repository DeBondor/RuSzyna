// SPDX-License-Identifier: MPL-2.0
//! Where the snow and the water are looked at: a yard with a track, a road, a house and a roof, and a lake.

use glam::{DVec3, Vec2, Vec3};
use rsz_render::frame::Instance;
use rsz_render::ground::*;
use rsz_render::material::{Features, MaterialDesc, Role};
use rsz_render::mesh::MeshVertex;
use rsz_render::sky::{Moment, Sky};
use rsz_render::*;

use super::common::*;

pub type Mesh = (Vec<MeshVertex>, Vec<u32>);

/// Appends a box.
pub fn block(mesh: &mut Mesh, low: Vec3, high: Vec3) {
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

pub fn blocks(all: &[(Vec3, Vec3)]) -> Mesh {
    let mut mesh = Mesh::default();
    for &(low, high) in all {
        block(&mut mesh, low, high);
    }
    mesh
}

/// Land by a height for each place, with squares of `step` metres.
pub fn land(half: f32, step: f32, height: impl Fn(f32, f32) -> f32) -> Mesh {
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
pub fn chance(number: u32) -> f32 {
    let mut state = number.wrapping_mul(0x9e37_79b1) ^ 0x5bd1_e995;
    state = (state ^ state >> 15).wrapping_mul(0x2c1b_3c6d);
    state = (state ^ state >> 12).wrapping_mul(0x297a_2d39);
    ((state ^ state >> 15) & 0xffff) as f32 / 65535.0
}

/// A texture of grains around a colour.
pub fn grains(stage: &mut Stage, name: &str, colour: [f32; 3], spread: f32, grain: u32) -> MaterialId {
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
    stage
        .renderer
        .resources
        .material(MaterialDesc::of_texture(texture))
}

/// Where the scenes stand: far from the origin of the world.
pub const HERE: DVec3 = DVec3::new(20_480.0, 100.0, -30_700.0);

/// Heads of the rails over the ballast.
pub const RAIL: f32 = 0.18;

/// A track to the north, a road beside it, a house, a roof on posts, a noise barrier, a bank and a ditch.
pub struct Yard {
    pub ways: Vec<Way>,
    /// What moves, or nothing.
    pub instances: Vec<Instance>,
}

pub fn yard_height(x: f32, z: f32) -> f32 {
    let ditch = -0.7 * (-((x - 9.0) / 1.1).powi(2)).exp();
    let bank = 3.0 * (((x - 14.0) / 5.0).clamp(0.0, 1.0));
    let waves = 0.03 * (x * 0.9).sin() * (z * 0.7).cos();
    if x.abs() < 3.0 { 0.0 } else { ditch + bank + waves }
}

pub fn yard(stage: &mut Stage) -> Yard {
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
pub fn winter() -> Sky {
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

pub fn from_to(from: [f64; 3], to: [f64; 3]) -> Camera {
    Camera::looking_at(HERE + DVec3::from_array(from), HERE + DVec3::from_array(to))
}

pub fn over_the_yard() -> Camera {
    from_to([1.5, 3.2, -9.0], [-3.0, 0.4, 12.0])
}

pub fn drifted(depth: f32) -> Snow {
    Snow {
        depth,
        drift: 0.8,
        drift_wind: Vec2::new(-9.0, 2.0),
        ..Snow::default()
    }
}

/// Steps between the track and the road, a car over the grass and onto the road, and a plough on the road.
pub fn marks_in_the_yard() -> Vec<Mark> {
    let place = |x: f64, z: f64| HERE + DVec3::new(x, 0.0, z);
    let mut marks: Vec<Mark> = (0..24)
        .map(|step| {
            let left = step % 2 == 0;
            let (x, z) = (if left { -3.3 } else { -3.5 }, f64::from(step) * 0.7 - 4.0);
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

pub fn lake(stage: &mut Stage) -> Instance {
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
    let green = stage.renderer.resources.texture("green", Role::Diffuse);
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
