// SPDX-License-Identifier: MPL-2.0
//! What the light of lamps does: src/lamps.

mod common;
#[allow(dead_code, reason = "the example `view-model` takes the rest")]
#[path = "../examples/support/installation.rs"]
mod installation;

use common::*;
use std::sync::Arc;

use glam::{DMat4, DVec3, Mat4, Vec2, Vec3, Vec4};
use rsz_model::{Kind, Light, Model, Submodel};
use rsz_render::frame::{Instance, Lamp, LampShape, SubmodelState, Surrounding};
use rsz_render::lamps::{CabSpace, DarkPlaces, LampEffectInput, LampEffectSettings, LightMeter};
use rsz_render::material::{Features, MaterialDesc, ModelMaterials, Role};
use rsz_render::mesh::{MeshVertex, PrepareOptions};
use rsz_render::*;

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

#[test]
fn the_glare_goes_by_how_much_of_the_lamp_is_hidden_and_slowly() {
    let Some(mut stage) = Stage::new((160, 160), plain_settings()) else {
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
    assert!(steps[0] > hidden + 0.6 * (open - hidden), "{steps:?} {open} {hidden}");
    assert!(steps[7] < steps[1] && steps[7] > hidden + 0.05 * (open - hidden), "{steps:?}");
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
        assert!(dark < light * 0.7 - 3.0, "{name}: {dark} in the shadow, {light} without it");
        for (x, z) in [(-1.6, 10.0), (0.3, 8.5), (1.8, 12.2)] {
            let (a, b) = (bright(&with, x, z), bright(&without, x, z));
            assert!((a - b).abs() < 4.0, "{name}: beside it nothing changes at {x} {z}: {a} {b}");
        }
        let unshaded = yard.shoot(Lamp { shadows: false, ..lamp }, &[thing]);
        assert!((bright(&unshaded, 2.2, 10.0) - light).abs() < 4.0, "{name}");
    }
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
    let Some(mut stage) = Stage::new((160, 120), plain_settings()) else {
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
    for (cab_light, wall) in [
        (0, [200, 20, 20, 255]),
        (128, [200, 20, 20, 255]),
        (128, white),
    ] {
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
    assert!(red[0] > off[0] + 15.0, "the lamp shines away from it: {off:?} {red:?}");
    // the tone mapping takes the colour out of bright things, so the numbers of the picture are nearer to each other than the light
    assert!(red[0] > 1.5 * red[1], "by a red wall it gets red light: {red:?}");
    assert!((white[0] - white[1]).abs() < 0.25 * white[0], "by a white one white: {white:?}");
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
            },
            ..Frame::default()
        });
    }
}

// ---- on an installation

fn root() -> Option<std::path::PathBuf> {
    let root = std::env::var_os("RSZ_MASZYNA_DIR").map(std::path::PathBuf::from);
    if root.is_none() {
        println!("RSZ_MASZYNA_DIR isn't set, nothing is checked");
    }
    root
}

struct Disk(std::path::PathBuf);

impl rsz_text::Files for Disk {
    fn open(&self, path: &str) -> std::io::Result<rsz_text::FileBytes> {
        std::fs::read(self.0.join(path)).map(rsz_text::FileBytes::new)
    }
}

/// The models under a folder, by their paths from the installation without the ending.
fn models(root: &std::path::Path, folder: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![root.join(folder)];
    while let Some(folder) = folders.pop() {
        for path in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()) {
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("e3d"))
                && let Ok(short) = path.with_extension("").strip_prefix(root)
            {
                found.push(short.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    found.sort();
    found
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_rules_make_lamps_of_the_models_of_an_installation() {
    use rsz_render::lamps::LampRules;
    use std::collections::BTreeMap;
    let Some(root) = root() else { return };
    let (disk, diagnostics) = (Disk(root.clone()), rsz_text::Diagnostics::default());
    let paths = models(&root, "models");
    let (mut read, mut changed) = (0, 0);
    let mut stars = BTreeMap::<String, (u32, String)>::new();
    let mut flat = BTreeMap::<String, (u32, String)>::new();
    let mut sum = rsz_render::lamps::rules::LampChanges::default();
    for path in &paths {
        let options = rsz_model::LoadOptions::scenery();
        let Ok(mut model) = Model::load(&disk, path, &options, &diagnostics) else {
            continue;
        };
        read += 1;
        let shines = model
            .iter()
            .any(|(_, submodel)| matches!(submodel.kind, Kind::Stars(_) | Kind::Light(_)));
        for (_, submodel) in model.iter() {
            if let Kind::Stars(points) = &submodel.kind {
                let name = submodel.name.to_ascii_lowercase();
                let entry = stars.entry(name).or_insert_with(|| (0, path.clone()));
                entry.0 += points.len() as u32;
            }
        }
        if shines {
            // a level sheet close to the ground in a model with lamps is most likely a painted pool of light
            for part in model.parts(|_| true) {
                let (Some(bounds), rsz_model::Surface::Material(name)) = (part.bounds(), part.surface()) else {
                    continue;
                };
                let size = bounds.size();
                if size.y < 0.05 && size.x > 2.0 && size.z > 2.0 && bounds.min.y.abs() < 0.6 {
                    let entry = flat
                        .entry(name.to_ascii_lowercase().replace('\\', "/"))
                        .or_insert_with(|| (0, path.clone()));
                    entry.0 += 1;
                }
            }
        }
        let before = model.len();
        let changes = LampRules::default().apply(&mut model);
        assert_eq!(model.len(), before + (changes.lamps + changes.widened) as usize, "{path}");
        assert_eq!(LampRules::none().apply(&mut model), Default::default(), "{path}");
        if changes != Default::default() {
            changed += 1;
            sum.lamps += changes.lamps;
            sum.widened += changes.widened;
            sum.painted += changes.painted;
        }
    }
    println!("{read} of {} models read, {changed} changed: {sum:?}", paths.len());
    let print = |what: &str, found: &BTreeMap<String, (u32, String)>| {
        let mut list: Vec<_> = found.iter().collect();
        list.sort_by_key(|(_, (count, _))| std::cmp::Reverse(*count));
        println!("{what}: {}", list.len());
        for (name, (count, first)) in list.iter().take(45) {
            println!("    {count:6} {name:?} in {first}");
        }
    };
    print("glowing points by the names of their submodels", &stars);
    print("level sheets in models with lamps", &flat);
    assert!(read > 0);
}

/// Milliseconds of the parts of the lamps by their names, averaged over some frames.
fn times(stage: &mut Stage, frame: &Frame<'_>, names: &[&'static str]) -> Vec<f32> {
    let mut sums = vec![0.0; names.len()];
    let mut count = 0;
    let mut last = 0;
    for _ in 0..90 {
        stage.draw(frame);
        let _ = stage.renderer.gpu.device.poll(wgpu::PollType::Poll);
        if let Some(times) = stage.renderer.times().filter(|times| times.frame > last) {
            last = times.frame;
            count += 1;
            for (sum, name) in sums.iter_mut().zip(names) {
                *sum += if *name == "all" { times.whole } else { times.of(name) };
            }
        }
    }
    sums.iter().map(|sum| sum / count.max(1) as f32).collect()
}

#[test]
#[ignore = "measures for some seconds; run it alone, with --release"]
fn what_the_lamps_cost() {
    for quality in [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra] {
        for effects in [false, true] {
            let mut settings = Settings {
                upload_bytes: 1 << 30,
                ..Settings::of(quality)
            };
            if !effects {
                settings.lamp_effects = LampEffectSettings::of(Quality::Low);
            }
            let Some(mut stage) = Stage::new((1920, 1080), settings) else {
                return;
            };
            if !stage.renderer.measure(true) {
                println!("SKIPPED, the card has no clock");
                return;
            }
            // a station at night: a hall, 24 street lamps, 12 signals, 40 posts and 10 people who walk by, and a cab around the camera
            let grey = stage.colour([150, 150, 150, 255]);
            let ground = stage.model("ground", floor(200.0), grey);
            let hall = stage.model("hall", hall(), grey);
            let post = stage.plate(Vec2::new(0.15, 1.5), [90, 90, 90, 255]);
            let signal = signal(&mut stage);
            let mut still = vec![
                Instance::new(1, ground, DMat4::IDENTITY),
                Instance::new(2, hall, at(0.0, 0.0, 50.0)),
            ];
            still.extend((0..40).map(|n| {
                Instance::new(10 + n, post, at((n % 8) as f64 * 5.0 - 17.0, 1.5, (n / 8) as f64 * 9.0 + 6.0))
            }));
            let gpu = stage.renderer.gpu.clone();
            stage.renderer.scenery.add(&gpu, still, &[]);
            let mut lamps: Vec<Lamp> = (0..24)
                .map(|n| Lamp {
                    position: DVec3::new((n % 6) as f64 * 7.0 - 17.0, 6.0, (n / 6) as f64 * 14.0 + 4.0),
                    colour: Vec3::new(30.0, 24.0, 16.0),
                    range: 30.0,
                    shape: LampShape::Cone {
                        direction: Vec3::NEG_Y,
                        inner: 0.9,
                        outer: 1.3,
                    },
                    shadows: true,
                    ..Lamp::default()
                })
                .collect();
            lamps.push(Lamp {
                position: DVec3::new(0.0, 2.8, 0.0),
                colour: Vec3::splat(2.0),
                range: 4.0,
                shadows: true,
                ..Lamp::default()
            });
            let mut moving = cab_walls(&mut stage, [[200, 200, 190, 255]; 5]);
            moving.pop();
            for wall in &mut moving {
                wall.transform = at(0.0, 2.0, 0.0);
            }
            moving.extend((0..12).map(|n| lit(100 + n, signal, at(n as f64 * 3.0 - 16.0, 5.0, 120.0))));
            moving.extend((0..10).map(|n| thing(200 + n, post, at(n as f64 * 3.0 - 14.0, 1.0, 12.0))));
            let frame = Frame {
                camera: Camera::looking_at(DVec3::new(0.0, 2.2, -0.4), DVec3::new(0.0, 1.6, 30.0)),
                sky: night(),
                lamps: &lamps,
                instances: &moving,
                lamp_effects: LampEffectInput {
                    cab: Some(CabSpace {
                        transform: at(0.0, 2.0, 0.0),
                        low: Vec3::new(-1.4, -1.1, -1.2),
                        high: Vec3::new(1.4, 1.1, 1.2),
                    }),
                    ..LampEffectInput::default()
                },
                ..Frame::default()
            };
            stage.draw(&Frame { cut: true, ..frame });
            for _ in 0..120 {
                stage.draw(&frame);
            }
            let names = ["all", "shadows of lamps", "dark places", "cab light", "lamps", "opaque", "scene"];
            let found = times(&mut stage, &frame, &names);
            let line: Vec<_> = names.iter().zip(&found).map(|(name, time)| format!("{name} {time:.3}")).collect();
            println!("{quality:?} {}: {}", if effects { "with" } else { "without" }, line.join(", "));
            if quality == Quality::High && effects {
                stage.read().save("station at night");
            }
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_real_cab_at_night_is_lit_from_wall_to_wall() {
    let Some(root) = root() else { return };
    let mut pictures = Vec::new();
    for quality in [Quality::Low, Quality::High] {
        let settings = Settings {
            upload_bytes: 1 << 30,
            lamp_effects: LampEffectSettings::of(quality),
            auto_exposure: false,
            ..Settings::of(Quality::High)
        };
        let Some(mut stage) = Stage::new((1280, 720), settings) else {
            return;
        };
        let mut loader = installation::Loader::new(&root);
        let path = "dynamic/pkp/ep09_v1/104ec/104ec_kab_a";
        let (cab, model) = match loader.model(&mut stage.renderer.resources, path, "dynamic/pkp/ep09_v1/") {
            Ok(found) => found,
            Err(error) => {
                println!("{path}: {error}");
                return;
            }
        };
        let bounds = model.bounds().expect("it has triangles");
        println!("the cab is {:.2} to {:.2}", bounds.min, bounds.max);
        let middle = bounds.centre();
        let instances = [Instance {
            place: Surrounding::Inside,
            ..thing(1, cab, DMat4::IDENTITY)
        }];
        // the lamp of a cab without light points: under the ceiling, in the middle
        let lamps = [Lamp {
            position: Vec3::new(middle.x, bounds.max.y - 0.25, middle.z).as_dvec3(),
            colour: Vec3::new(1.5, 1.35, 1.05),
            range: 5.0,
            shadows: true,
            ..Lamp::default()
        }];
        let ahead = middle.z.signum();
        let frame = Frame {
            camera: Camera {
                fov: 1.2,
                near: 0.05,
                ..Camera::looking_at(
                    Vec3::new(middle.x + 0.3, middle.y + 0.35, middle.z - ahead * 0.6).as_dvec3(),
                    Vec3::new(middle.x - 0.2, middle.y, middle.z + ahead * 2.0).as_dvec3(),
                )
            },
            sky: night(),
            instances: &instances,
            lamps: &lamps,
            lamp_effects: LampEffectInput {
                cab: Some(CabSpace {
                    transform: DMat4::IDENTITY,
                    low: bounds.min,
                    high: bounds.max,
                }),
                ..LampEffectInput::default()
            },
            ..Frame::default()
        };
        let mut calm = 0;
        for number in 0..300 {
            let stats = stage.draw(&Frame {
                cut: number < 2,
                ..frame
            });
            let asked = loader.serve(&mut stage.renderer.resources);
            calm = if asked == 0 && stats.uploaded == 0 { calm + 1 } else { 0 };
            if calm > 40 {
                break;
            }
        }
        let picture = stage.read();
        picture.save(&format!("real cab at night {quality:?}"));
        pictures.push(picture);
    }
    let [off, on] = &pictures[..] else { return };
    let (a, b) = (off.average(0..1280, 0..720), on.average(0..1280, 0..720));
    println!("average brightness without {a:.1}, with {b:.1}, {} pixels changed", on.changed(off, 10));
    assert!(on.changed(off, 10) > 50_000);
}
