// SPDX-License-Identifier: MPL-2.0
//! What the light of lamps does: src/lamps.

mod common;
#[allow(dead_code, reason = "the example `view-model` takes the rest")]
#[path = "../examples/support/installation.rs"]
mod installation;
#[path = "lamps/installed.rs"]
mod installed;

use common::*;
use std::sync::Arc;

use glam::{DMat4, DVec3, Mat4, Vec2, Vec3, Vec4};
use rsz_model::{Kind, Light, Model, Submodel};
use rsz_render::frame::{Instance, Lamp, LampShape, SubmodelState, Surrounding};
use rsz_render::lamps::{CabSpace, DarkPlaces, LampEffectInput, LampEffectSettings, LightMeter};
use rsz_render::material::{Features, MaterialDesc, ModelMaterials, Role};
use rsz_render::mesh::{MeshVertex, PrepareOptions};
use rsz_render::*;

/// Plain ones with all that this effect does.
fn lamp_settings() -> Settings {
    Settings {
        lamp_effects: LampEffectSettings::default(),
        ..plain_settings()
    }
}

/// A point of light which looks to the south, before a black board.
fn signal(stage: &mut Stage) -> ModelId {
    let black = stage.colour([10, 10, 10, 255]);
    let mut light = Submodel::new(
        "light",
        Kind::Light(Light {
            cos_falloff: 0.0,
            cos_hotspot: 0.5,
            ..Light::default()
        }),
    );
    light.diffuse = Vec3::new(1.0, 0.1, 0.1);
    light.transform = Mat4::IDENTITY;
    let mut model = Model::default();
    model.add(None, light);
    let mut prepared = PreparedModel::new(&model, &ModelMaterials::default(), &PrepareOptions::default());
    let (mut board, indices) = plate(Vec2::splat(1.0));
    for corner in &mut board {
        corner.position.z = 0.5;
    }
    prepared.add_mesh(&board, &indices, black);
    stage.supply("signal", prepared)
}

fn lit(id: u64, model: ModelId, place: DMat4) -> Instance {
    let states: Arc<[SubmodelState]> = Arc::from([SubmodelState {
        submodel: 0,
        emission: Some(1.0),
        ..SubmodelState::default()
    }]);
    Instance {
        states,
        ..thing(id, model, place)
    }
}

#[test]
fn a_lamp_is_seen_as_a_point_of_light_unless_something_hides_it() {
    for glare_fade in [false, true] {
        let settings = Settings {
            lamp_effects: LampEffectSettings {
                glare_fade,
                ..LampEffectSettings::default()
            },
            ..plain_settings()
        };
        let Some(mut stage) = Stage::new((96, 96), settings) else {
            return;
        };
        let signal = signal(&mut stage);
        let wall = stage.plate(Vec2::splat(1.0), [30, 30, 30, 255]);
        let lit = lit(1, signal, at(0.0, 0.0, 200.0));
        let mut brightness = |instances: &[Instance]| {
            let picture = stage.shoot(&Frame {
                camera: north(),
                sky: night(),
                instances,
                ..Frame::default()
            });
            (picture.average(44..52, 44..52), picture.pixel(48, 48))
        };
        let (dark, _) = brightness(&[]);
        let (seen, colour) = brightness(std::slice::from_ref(&lit));
        assert!(seen > dark + 60.0, "{seen} {dark}");
        assert!(colour[0] > colour[2], "it is red: {colour:?}");
        let (hidden, _) = brightness(&[lit, thing(2, wall, at(0.0, 0.0, 20.0))]);
        assert!(hidden < dark + 10.0, "{hidden} {dark}");
    }
}

/// Dense air takes less from a point of light than from what stands beside it: a signal is seen from twice as far as one sees.
#[test]
fn a_lamp_is_seen_through_fog_farther_than_things() {
    let Some(mut stage) = Stage::new((96, 96), plain_settings()) else {
        return;
    };
    let signal = signal(&mut stage);
    let lit = lit(1, signal, at(0.0, 0.0, 200.0));
    let mut brightness = |instances: &[Instance]| {
        let picture = stage.shoot(&Frame {
            camera: north(),
            sky: night(),
            instances,
            fog: frame::Fog {
                visibility: 100.0,
                ..frame::Fog::default()
            },
            ..Frame::default()
        });
        picture.average(44..52, 44..52)
    };
    let dark = brightness(&[]);
    let seen = brightness(std::slice::from_ref(&lit));
    assert!(seen > dark + 15.0, "{seen} {dark}");
}

#[test]
fn the_glare_goes_by_how_much_of_the_lamp_is_hidden_and_slowly() {
    let Some(mut stage) = Stage::new((160, 160), lamp_settings()) else {
        return;
    };
    let signal = signal(&mut stage);
    let wall = stage.plate(Vec2::splat(1.0), [0, 0, 0, 255]);
    // 6 m away the lens of 0.1 m is 6 pixels wide
    let lamp = lit(1, signal, at(0.0, 0.0, 6.0));
    fn frame(instances: &[Instance]) -> Frame<'_> {
        Frame {
            camera: north(),
            sky: night(),
            instances,
            elapsed: 0.05,
            ..Frame::default()
        }
    }
    let glow = |picture: &Picture| {
        // above the lamp, where the wall beside it never is
        picture.average(70..90, 40..70)
    };
    let mut shoot = |at_x: f64| {
        let instances = [lamp.clone(), thing(2, wall, at(at_x, 0.0, 3.0))];
        glow(&stage.shoot(&frame(&instances)))
    };
    let (open, half, hidden) = (shoot(4.0), shoot(1.0), shoot(0.0));
    assert!(open > hidden + 3.0, "{open} {hidden}");
    let share = (half - hidden) / (open - hidden);
    assert!((0.15..0.85).contains(&share), "{share}: {open} {half} {hidden}");

    // from open to hidden: weaker from frame to frame, gone after more than half a second
    let hiding = [lamp.clone(), thing(2, wall, at(0.0, 0.0, 3.0))];
    let showing = [lamp, thing(2, wall, at(4.0, 0.0, 3.0))];
    stage.shoot(&frame(&showing));
    let mut steps = Vec::new();
    for _ in 0..16 {
        stage.draw(&frame(&hiding));
        steps.push(glow(&stage.read()));
    }
    assert!(
        steps[0] > hidden + 0.6 * (open - hidden),
        "{steps:?} {open} {hidden}"
    );
    assert!(
        steps[7] < steps[1] && steps[7] > hidden + 0.05 * (open - hidden),
        "{steps:?}"
    );
    assert!((steps[15] - hidden).abs() < 0.5, "{steps:?} {hidden}");
    // and back much faster
    for _ in 0..3 {
        stage.draw(&frame(&showing));
    }
    assert!(glow(&stage.read()) > hidden + 0.9 * (open - hidden));
}

/// Looks down on a floor at night with a lamp 4 m over it.
struct Yard {
    stage: Stage,
    camera: Camera,
    floor: Instance,
}

const LAMP: DVec3 = DVec3::new(0.0, 4.0, 10.0);

impl Yard {
    fn new(lamp_effects: LampEffectSettings) -> Option<Self> {
        let settings = Settings {
            lamp_effects,
            ..plain_settings()
        };
        let mut stage = Stage::new((160, 160), settings)?;
        let grey = stage.colour([150, 150, 150, 255]);
        let ground = stage.model("ground", floor(30.0), grey);
        Some(Self {
            stage,
            camera: Camera::looking_at(DVec3::new(0.0, 14.0, 9.9), DVec3::new(0.0, 0.0, 10.0)),
            floor: thing(1, ground, DMat4::IDENTITY),
        })
    }

    /// A level board of 1 m by 1 m, facing up.
    fn board(&mut self) -> ModelId {
        let dark = self.stage.colour([20, 20, 20, 255]);
        self.stage.model("board", floor(0.5), dark)
    }

    fn shoot(&mut self, lamp: Lamp, things: &[Instance]) -> Picture {
        let mut instances = vec![self.floor.clone()];
        instances.extend_from_slice(things);
        let camera = self.camera;
        let frame = Frame {
            camera,
            sky: night(),
            lamps: &[lamp],
            instances: &instances,
            ..Frame::default()
        };
        self.stage.draw(&Frame { cut: true, ..frame });
        // the shadows come within half a second
        for _ in 0..30 {
            self.stage.draw(&frame);
        }
        self.stage.read()
    }
}

/// Where a place on the floor is in the picture of the yard.
fn pixel(camera: &Camera, x: f64, z: f64) -> (usize, usize) {
    let view = camera.rotation.inverse() * (DVec3::new(x, 0.0, z) - camera.position);
    let scale = 80.0 / f64::from(camera.fov * 0.5).tan() / -view.z;
    ((80.0 + view.x * scale) as usize, (80.0 - view.y * scale) as usize)
}

fn bulb() -> Lamp {
    Lamp {
        position: LAMP,
        colour: Vec3::splat(12.0),
        radius: 0.05,
        range: 25.0,
        shadows: true,
        ..Lamp::default()
    }
}

#[test]
fn things_cast_shadows_in_the_light_of_any_lamp() {
    let street = LampShape::Cone {
        direction: Vec3::NEG_Y,
        inner: 1.0,
        outer: 1.3,
    };
    let narrow = LampShape::Cone {
        direction: Vec3::NEG_Y,
        inner: 0.5,
        outer: 0.7,
    };
    for (name, shape, samples) in [
        ("all around", LampShape::Point, 0),
        ("all around, soft", LampShape::Point, 8),
        ("street lamp", street, 4),
        ("narrow", narrow, 4),
    ] {
        let Some(mut yard) = Yard::new(LampEffectSettings {
            shadow_samples: samples,
            ..LampEffectSettings::default()
        }) else {
            return;
        };
        let board = yard.board();
        let lamp = Lamp { shape, ..bulb() };
        // 2 m over the floor and 0.8 m beside the lamp: its shadow lies 1.6 m aside and is twice as wide
        let thing = thing(2, board, at(0.8, 2.0, 10.0));
        let without = yard.shoot(lamp, &[]);
        let with = yard.shoot(lamp, std::slice::from_ref(&thing));
        with.save(&format!("shadow of a lamp {name}"));
        let camera = yard.camera;
        let bright = |picture: &Picture, x, z| {
            let (x, y) = pixel(&camera, x, z);
            picture.average(x - 1..x + 2, y - 1..y + 2)
        };
        let (dark, light) = (bright(&with, 2.2, 10.0), bright(&without, 2.2, 10.0));
        assert!(
            dark < light * 0.7 - 3.0,
            "{name}: {dark} in the shadow, {light} without it"
        );
        for (x, z) in [(-1.6, 10.0), (0.3, 8.5), (1.8, 12.2)] {
            let (a, b) = (bright(&with, x, z), bright(&without, x, z));
            assert!(
                (a - b).abs() < 4.0,
                "{name}: beside it nothing changes at {x} {z}: {a} {b}"
            );
        }
        let unshaded = yard.shoot(
            Lamp {
                shadows: false,
                ..lamp
            },
            &[thing],
        );
        assert!((bright(&unshaded, 2.2, 10.0) - light).abs() < 4.0, "{name}");
    }
}

/// A lamp which leans lights sides of the cube of its maps which don't lie beside each other: the maps of a frame are then in more
/// states than the graphics library can bear in a single copy.
#[test]
fn a_lamp_may_shine_any_way() {
    let Some(mut yard) = Yard::new(LampEffectSettings::default()) else {
        return;
    };
    let board = yard.board();
    let thing = thing(2, board, at(0.8, 2.0, 10.0));
    for outer in [0.9, 1.2] {
        for way in 0..27 {
            let of = |axis: i32| (way / axis % 3 - 1) as f32;
            let Some(direction) = Vec3::new(of(1), of(3), of(9)).try_normalize() else {
                continue;
            };
            let shape = LampShape::Cone {
                direction,
                inner: outer * 0.8,
                outer,
            };
            let lamp = Lamp { shape, ..bulb() };
            let instances = [yard.floor.clone(), thing.clone()];
            let frame = Frame {
                camera: yard.camera,
                sky: night(),
                lamps: &[lamp],
                instances: &instances,
                ..Frame::default()
            };
            yard.stage.draw(&Frame { cut: true, ..frame });
            yard.stage.draw(&frame);
        }
    }
    yard.stage.read();
}

#[test]
fn after_a_cut_the_shadows_are_there_at_once() {
    let Some(mut yard) = Yard::new(LampEffectSettings::default()) else {
        return;
    };
    let board = yard.board();
    let instances = [yard.floor.clone(), thing(2, board, at(0.8, 2.0, 10.0))];
    let lamps = [bulb()];
    let frame = Frame {
        camera: yard.camera,
        sky: night(),
        lamps: &lamps,
        instances: &instances,
        ..Frame::default()
    };
    let (x, y) = pixel(&yard.camera, 2.2, 10.0);
    let shadow = |picture: &Picture| picture.average(x - 1..x + 2, y - 1..y + 2);
    yard.stage.draw(&Frame { cut: true, ..frame });
    yard.stage.draw(&frame);
    let second = shadow(&yard.stage.read());
    for _ in 0..40 {
        yard.stage.draw(&frame);
    }
    let settled = shadow(&yard.stage.read());
    assert!(
        (second - settled).abs() < 3.0,
        "{second} in the second frame, {settled} later"
    );
    assert!(settled < 40.0, "it is a shadow: {settled}");
}

#[test]
fn a_floor_does_not_shade_itself() {
    let Some(mut yard) = Yard::new(LampEffectSettings::default()) else {
        return;
    };
    let with = yard.shoot(bulb(), &[]);
    let without = yard.shoot(
        Lamp {
            shadows: false,
            ..bulb()
        },
        &[],
    );
    let changed = with.changed(&without, 6);
    assert!(changed < 60, "{changed} pixels, by {}", with.difference(&without));
}

#[test]
fn a_torch_goes_where_its_owner_looks_with_its_shadows() {
    let Some(mut stage) = Stage::new((160, 120), lamp_settings()) else {
        return;
    };
    let wall = stage.plate(Vec2::splat(20.0), [160, 160, 160, 255]);
    let post = stage.plate(Vec2::new(0.1, 1.5), [160, 160, 160, 255]);
    let instances = [
        thing(1, wall, at(0.0, 0.0, 8.0)),
        thing(2, post, at(0.0, 0.0, 4.0)),
    ];
    let mut turn = 0.0;
    let mut shoot = |shadows: bool| {
        // it is never still
        turn += 0.002;
        let camera = Camera {
            rotation: north().rotation * glam::DQuat::from_rotation_y(turn),
            ..north()
        };
        let torch = Lamp {
            shadows,
            ..Lamp::torch(camera.position, camera.rotation)
        };
        let frame = Frame {
            camera,
            sky: night(),
            instances: &instances,
            lamps: &[torch],
            ..Frame::default()
        };
        stage.draw(&Frame { cut: true, ..frame });
        for _ in 0..4 {
            stage.draw(&frame);
        }
        stage.read()
    };
    let (with, without) = (shoot(true), shoot(false));
    with.save("torch");
    assert!(with.average(70..90, 50..70) > with.average(0..10, 0..10) + 60.0);
    // The torch is held 0.25 m to the right of the eye. So the shadow of the post, twice as wide on the wall as the post, is seen from 8 to 4 pixels
    // to the left of the middle, where the post itself begins
    let share = |x: std::ops::Range<usize>| with.average(x.clone(), 55..65) / without.average(x, 55..65);
    let (left, right) = (share(73..76), share(84..94));
    assert!(left < 0.25 && (0.95..1.05).contains(&right), "{left} {right}");
}

/// A hall 40 m long with a roof and two long walls, open at its ends, along z.
fn hall() -> (Vec<MeshVertex>, Vec<u32>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut quad = |corners: [Vec3; 4], normal: Vec3| {
        let first = vertices.len() as u32;
        vertices.extend(corners.map(|position| MeshVertex {
            position,
            normal,
            uv: Vec2::ZERO,
        }));
        indices.extend([0, 1, 2, 0, 2, 3].map(|index| first + index));
    };
    let level = |height: f32| {
        [
            Vec3::new(-8.0, height, -20.0),
            Vec3::new(-8.0, height, 20.0),
            Vec3::new(8.0, height, 20.0),
            Vec3::new(8.0, height, -20.0),
        ]
    };
    quad(level(6.5), Vec3::Y);
    let mut under = level(6.0);
    under.reverse();
    quad(under, Vec3::NEG_Y);
    for side in [-1.0_f32, 1.0] {
        // walls have a thickness, or from above there is nothing of them
        for (x, normal) in [(8.0, -side), (10.0, side)] {
            let mut corners = [
                Vec3::new(side * x, 0.0, -20.0),
                Vec3::new(side * x, 0.0, 20.0),
                Vec3::new(side * x, 6.5, 20.0),
                Vec3::new(side * x, 6.5, -20.0),
            ];
            if normal > 0.0 {
                corners.reverse();
            }
            quad(corners, Vec3::X * normal);
        }
        let (a, b) = (side * 8.0, side * 10.0);
        let (low, high) = (a.min(b), a.max(b));
        quad(
            [
                Vec3::new(low, 6.5, -20.0),
                Vec3::new(low, 6.5, 20.0),
                Vec3::new(high, 6.5, 20.0),
                Vec3::new(high, 6.5, -20.0),
            ],
            Vec3::Y,
        );
    }
    (vertices, indices)
}

#[test]
fn it_is_dark_in_a_hall_and_light_before_it() {
    let shoot = |dark_places| {
        let settings = Settings {
            lamp_effects: LampEffectSettings {
                dark_places,
                ..LampEffectSettings::default()
            },
            ..plain_settings()
        };
        let mut stage = Stage::new((160, 90), settings)?;
        let grey = stage.colour([150, 150, 150, 255]);
        let ground = stage.model("ground", floor(150.0), grey);
        let hall = stage.model("hall", hall(), grey);
        let gpu = stage.renderer.gpu.clone();
        stage.renderer.scenery.add(
            &gpu,
            vec![
                Instance::new(1, ground, DMat4::IDENTITY),
                Instance::new(2, hall, DMat4::IDENTITY),
            ],
            &[],
        );
        let meter = LightMeter::default();
        meter.ask(&[DVec3::new(0.0, 1.5, 0.0), DVec3::new(0.0, 1.5, -45.0)]);
        // into the hall from outside; it is overcast, so there is no sun to tell the difference
        let frame = Frame {
            camera: Camera::looking_at(DVec3::new(0.0, 2.5, -34.0), DVec3::new(0.0, 1.5, 0.0)),
            sky: sky::Sky {
                overcast: 1.0,
                ..noon()
            },
            lamp_effects: LampEffectInput {
                meter: Some(&meter),
                ..LampEffectInput::default()
            },
            ..Frame::default()
        };
        for number in 0..60 {
            stage.draw(&Frame {
                cut: number == 0,
                ..frame
            });
        }
        // the meter answers when the card has done a frame, and this machine may be far ahead of the card
        for _ in 0..6 {
            stage
                .renderer
                .gpu
                .device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("the card goes on");
            stage.draw(&frame);
        }
        let picture = stage.read();
        picture.save(&format!("hall {dark_places:?}"));
        Some((picture, [meter.light(0), meter.light(1)]))
    };
    let Some((off, open)) = shoot(DarkPlaces::Off) else {
        return;
    };
    assert_eq!(open, [Default::default(); 2], "nobody knows, so it is light");
    for level in [DarkPlaces::Near, DarkPlaces::Far, DarkPlaces::Fine] {
        let (on, light) = shoot(level).expect("it was there before");
        // the floor in the middle of the hall, and that before it
        let (inside, before) = ((70..90, 48..50), (70..90, 80..88));
        let of = |picture: &Picture, (x, y): &(std::ops::Range<usize>, std::ops::Range<usize>)| {
            picture.average(x.clone(), y.clone())
        };
        assert!(
            of(&on, &inside) < 0.75 * of(&off, &inside),
            "{level:?}: {} {}",
            of(&on, &inside),
            of(&off, &inside)
        );
        // 9 m before a front 20 m wide and 6.5 m high about a seventh of the sky is hidden, if one looks far enough for it
        let change = of(&on, &before) / of(&off, &before);
        assert!((0.85..=1.01).contains(&change), "{level:?}: {change}");
        assert!(light[0].sky < 0.45 && light[1].sky > 0.85, "{level:?}: {light:?}");
        assert!(light[0].sun < 0.1 && light[1].sun > 0.99, "{level:?}: {light:?}");
        assert!(light[0].whole() < 0.3);
    }
}

/// The fog in a hall gets as little of the light of the sky as its floor, and that before the hall all of it.
#[test]
fn the_fog_in_a_hall_is_dark_too() {
    let shoot = |fog_dark, z: f64| {
        let settings = Settings {
            sky_volume: sky_volume::SkyVolumeSettings {
                clouds: false,
                fog_dark,
                ..sky_volume::SkyVolumeSettings::default()
            },
            lamp_effects: LampEffectSettings::default(),
            ..plain_settings()
        };
        let mut stage = Stage::new((160, 90), settings)?;
        let black = stage.colour([0, 0, 0, 255]);
        let hall = stage.model("hall", hall(), black);
        let gpu = stage.renderer.gpu.clone();
        let there = vec![Instance::new(1, hall, DMat4::IDENTITY)];
        stage.renderer.scenery.add(&gpu, there, &[]);
        // across, at a wall 8 m away; before the hall at nothing
        let eye = DVec3::new(0.0, 2.5, z);
        let frame = Frame {
            camera: Camera::looking_at(eye, eye + DVec3::X),
            sky: sky::Sky {
                overcast: 1.0,
                ..noon()
            },
            fog: frame::Fog {
                ground: Some(frame::GroundFog {
                    visibility: 20.0,
                    thickness: 50.0,
                }),
                level: -5.0,
                ..frame::Fog::default()
            },
            ..Frame::default()
        };
        for number in 0..60 {
            stage.draw(&Frame {
                cut: number == 0,
                ..frame
            });
        }
        let picture = stage.read();
        picture.save(&format!("hall in fog {fog_dark} {z}"));
        Some(picture.average(40..120, 20..70))
    };
    let Some(before) = shoot(false, 0.0) else {
        return;
    };
    let other = |dark, z| shoot(dark, z).expect("it was there before");
    let dark = other(true, 0.0);
    assert!(before > 40.0 && dark < 0.7 * before, "{dark} {before}");
    let (open, plain) = (other(true, -70.0), other(false, -70.0));
    assert!((open - plain).abs() < 2.0, "{open} {plain}");
}

#[test]
fn it_is_not_dark_before_the_scenery_is_known() {
    let shoot = |dark_places| {
        let settings = Settings {
            lamp_effects: LampEffectSettings {
                dark_places,
                ..LampEffectSettings::default()
            },
            ..plain_settings()
        };
        let mut stage = Stage::new((96, 96), settings)?;
        let board = stage.plate(Vec2::splat(20.0), [200, 200, 200, 255]);
        let board = thing(1, board, at(0.0, 0.0, 20.0));
        // from the first frame on, while the tiles come one after the other
        let pictures: Vec<Picture> = (0..12)
            .map(|number| {
                stage.draw(&Frame {
                    camera: north(),
                    sky: noon(),
                    instances: std::slice::from_ref(&board),
                    cut: number == 0,
                    ..Frame::default()
                });
                stage.read()
            })
            .collect();
        Some(pictures)
    };
    let Some(off) = shoot(DarkPlaces::Off) else {
        return;
    };
    for level in [DarkPlaces::Near, DarkPlaces::Far, DarkPlaces::Fine] {
        let on = shoot(level).expect("it was there before");
        for (number, (on, off)) in on.iter().zip(&off).enumerate() {
            let by = on.difference(off);
            assert!(by <= 2, "{level:?}: frame {number} differs by {by}");
        }
    }
}

/// The inside of a box, each side a model of its own colour: `-x`, `+x`, floor, ceiling, `+z`.
fn cab_walls(stage: &mut Stage, colours: [[u8; 4]; 5]) -> Vec<Instance> {
    let half = Vec3::new(1.4, 1.1, 1.2);
    let sides = [
        (Vec3::X, -half.x, Vec3::Y, Vec3::Z),
        (Vec3::NEG_X, -half.x, Vec3::Z, Vec3::Y),
        (Vec3::Y, -half.y, Vec3::Z, Vec3::X),
        (Vec3::NEG_Y, -half.y, Vec3::X, Vec3::Z),
        (Vec3::NEG_Z, -half.z, Vec3::Y, Vec3::X),
    ];
    sides
        .into_iter()
        .zip(colours)
        .enumerate()
        .map(|(index, ((normal, offset, a, b), colour))| {
            let (a, b) = (a * a.dot(half).abs(), b * b.dot(half).abs());
            let middle = normal * offset;
            let corners = [middle - a - b, middle + a - b, middle + a + b, middle - a + b];
            let vertices = corners
                .map(|position| MeshVertex {
                    position,
                    normal,
                    uv: Vec2::ZERO,
                })
                .to_vec();
            // both windings, for only the light matters here
            let material = stage.colour(colour);
            let model = stage.model(
                &format!("side {index} {colour:?}"),
                (vertices, vec![0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2]),
                material,
            );
            Instance {
                place: Surrounding::Inside,
                ..thing(10 + index as u64, model, DMat4::IDENTITY)
            }
        })
        .collect()
}

#[test]
fn light_goes_from_wall_to_wall_in_a_cab_and_its_glass_mirrors_it() {
    let space = CabSpace {
        transform: DMat4::from_translation(DVec3::new(0.0, 0.0, 0.0)),
        low: Vec3::new(-1.4, -1.1, -1.2),
        high: Vec3::new(1.4, 1.1, 1.2),
    };
    let white = [220, 220, 220, 255];
    let mut pictures = Vec::new();
    for (cab_light, wall) in [(0, [200, 20, 20, 255]), (128, [200, 20, 20, 255]), (128, white)] {
        let settings = Settings {
            lamp_effects: LampEffectSettings {
                cab_light,
                ..LampEffectSettings::default()
            },
            ..plain_settings()
        };
        let Some(mut stage) = Stage::new((160, 120), settings) else {
            return;
        };
        // a red wall on the west side (+x), lit by a lamp which shines at it alone
        let mut instances = cab_walls(&mut stage, [white, wall, white, white, white]);
        // the windscreen: clear glass before nothing, on the north side
        let clear = stage.renderer.resources.texture("clear", Role::Diffuse);
        stage
            .renderer
            .resources
            .supply_texture(clear, PreparedTexture::plain([0, 0, 0, 20]));
        let glass = stage.renderer.resources.material(MaterialDesc {
            features: Features::WIPED,
            opacity: Some(0.0),
            special: Vec4::new(14.0, 1.0, 0.0, 0.0),
            ..MaterialDesc::of_texture(clear)
        });
        instances.remove(4);
        let pane = stage.model("pane", plate(Vec2::new(1.4, 1.1)), glass);
        instances.push(Instance {
            place: Surrounding::Inside,
            ..thing(20, pane, at(0.0, 0.0, 1.2))
        });
        let lamp = Lamp {
            position: DVec3::new(-0.2, 0.6, -0.4),
            colour: Vec3::splat(6.0),
            range: 6.0,
            shape: LampShape::Cone {
                direction: Vec3::X,
                inner: 0.6,
                outer: 0.8,
            },
            ..Lamp::default()
        };
        let mut shoot = |look: DVec3| {
            let frame = Frame {
                camera: Camera {
                    fov: 1.2,
                    ..Camera::looking_at(DVec3::new(0.0, 0.2, -0.9), look)
                },
                sky: night(),
                instances: &instances,
                lamps: &[lamp],
                lamp_effects: LampEffectInput {
                    cab: Some(space),
                    ..LampEffectInput::default()
                },
                ..Frame::default()
            };
            stage.draw(&Frame { cut: true, ..frame });
            for _ in 0..12 {
                stage.draw(&frame);
            }
            stage.read()
        };
        let east = shoot(DVec3::new(-1.4, -0.2, 0.0));
        let window = shoot(DVec3::new(0.1, 0.2, 1.2));
        east.save(&format!("cab {cab_light} {wall:?} east"));
        window.save(&format!("cab {cab_light} {wall:?} window"));
        pictures.push((east, window));
    }
    let mean = |picture: &Picture, x: std::ops::Range<usize>, y: std::ops::Range<usize>| -> [f32; 3] {
        let mut sum = [0.0; 3];
        for y in y.clone() {
            for x in x.clone() {
                for (sum, value) in sum.iter_mut().zip(picture.pixel(x, y)) {
                    *sum += value as f32;
                }
            }
        }
        sum.map(|sum| sum / (x.len() * y.len()) as f32)
    };
    let [(off, _), (red, window_red), (white, window_white)] = &pictures[..] else {
        panic!("three of them");
    };
    let east = |picture| mean(picture, 60..100, 50..70);
    let (off, red, white) = (east(off), east(red), east(white));
    assert!(
        red[0] > off[0] + 15.0,
        "the lamp shines away from it: {off:?} {red:?}"
    );
    // the tone mapping takes the colour out of bright things, so the numbers of the picture are nearer to each other than the light
    assert!(red[0] > 1.5 * red[1], "by a red wall it gets red light: {red:?}");
    assert!(
        (white[0] - white[1]).abs() < 0.25 * white[0],
        "by a white one white: {white:?}"
    );
    // the lit wall is on the left, so its picture in the glass too
    let left = mean(window_red, 5..45, 40..70);
    assert!(left[0] > 8.0 && left[0] > 1.7 * left[1], "{left:?}");
    let left = mean(window_white, 5..45, 40..70);
    assert!(left[1] > 8.0, "{left:?}");
}

#[test]
fn levels_do_more_from_one_to_the_next_and_nonsense_is_put_right() {
    let levels = [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra].map(LampEffectSettings::of);
    assert!(levels[0].shadow_maps == 0 && levels[0].cab_light == 0 && !levels[0].glare_fade);
    assert_eq!(levels[0].dark_places, DarkPlaces::Off);
    for pair in levels.windows(2) {
        assert!(pair[0].shadow_maps < pair[1].shadow_maps);
        assert!(pair[0].dark_places < pair[1].dark_places);
        assert!(pair[0].cab_light < pair[1].cab_light);
    }
    // broken numbers must not break a frame
    let settings = Settings {
        lamp_effects: LampEffectSettings {
            shadow_maps: 1000,
            shadow_size: 0,
            shadow_distance: f32::NAN,
            shadow_faces: 0,
            shadow_interval: 0,
            shadow_samples: 99,
            cab_light: 3,
            cab_light_interval: 0,
            ..LampEffectSettings::default()
        },
        ..plain_settings()
    };
    let Some(mut stage) = Stage::new((32, 32), settings) else {
        return;
    };
    let broken = CabSpace {
        transform: DMat4::from_cols_array(&[f64::NAN; 16]),
        low: Vec3::ZERO,
        high: Vec3::NAN,
    };
    let meter = LightMeter::default();
    meter.ask(&[DVec3::NAN; 50]);
    for _ in 0..4 {
        stage.draw(&Frame {
            lamps: &[bulb()],
            lamp_effects: LampEffectInput {
                cab: Some(broken),
                still_version: 3,
                meter: Some(&meter),
                daylight: None,
            },
            ..Frame::default()
        });
    }
}
