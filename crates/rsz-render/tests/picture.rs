// SPDX-License-Identifier: MPL-2.0
//! What is worked out from the picture itself: src/picture.

mod common;

use common::*;
use glam::{DMat4, DQuat, DVec3, Vec2, Vec3};
use rsz_render::frame::Instance;
use rsz_render::material::{Features, MaterialDesc, Role};
use rsz_render::mesh::MeshVertex;
use rsz_render::picture::{Carried, PictureInput, PictureSettings, WhiteBalance};
use rsz_render::sky::Sky;
use rsz_render::*;

const SIZE: (u32, u32) = (320, 180);

fn nothing() -> PictureSettings {
    PictureSettings::nothing()
}

/// With the other effects as they are at the lowest level, so that what is seen is our own work.
fn with(picture: PictureSettings) -> Settings {
    let low = Settings::of(Quality::Low);
    Settings {
        picture,
        sky_volume: low.sky_volume,
        nature: low.nature,
        lamp_effects: low.lamp_effects,
        windscreen: low.windscreen,
        ..plain_settings()
    }
}

/// An evenly grey sky: hardly any shadows.
fn dull() -> Sky {
    Sky {
        overcast: 1.0,
        ..noon()
    }
}

/// Waits until the card has nothing to do, so that the depth of the last frame is there for the next.
fn wait(stage: &Stage) {
    stage
        .renderer
        .gpu
        .device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the card finishes");
}

fn cube(half: Vec3) -> (Vec<MeshVertex>, Vec<u32>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for (normal, right) in [
        (Vec3::X, Vec3::Z),
        (Vec3::NEG_X, Vec3::NEG_Z),
        (Vec3::Y, Vec3::X),
        (Vec3::NEG_Y, Vec3::NEG_X),
        (Vec3::Z, Vec3::NEG_X),
        (Vec3::NEG_Z, Vec3::X),
    ] {
        let up = normal.cross(right);
        let first = vertices.len() as u32;
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            vertices.push(MeshVertex {
                position: (normal + right * x + up * y) * half,
                normal,
                uv: Vec2::new(x, y),
            });
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
    }
    (vertices, indices)
}

/// A material which mirrors as polished stone does.
fn polished(stage: &mut Stage, rgba: [u8; 4]) -> MaterialId {
    let texture = stage
        .renderer
        .resources
        .texture(&format!("{rgba:?}"), Role::Diffuse);
    stage
        .renderer
        .resources
        .supply_texture(texture, PreparedTexture::plain(rgba));
    stage.renderer.resources.material(MaterialDesc {
        reflection: 1.0,
        glossiness: 1000.0,
        features: Features::NONE,
        opacity: (rgba[3] < 255).then_some(0.0),
        ..MaterialDesc::of_texture(texture)
    })
}

// ---- hidden things

/// Whatever is left out because something hides it, the picture must not show it.
#[test]
fn what_is_behind_a_wall_changes_nothing() {
    let settings = with(PictureSettings {
        hide_covered: true,
        ..nothing()
    });
    let Some(mut stage) = Stage::new((640, 360), settings) else {
        return;
    };
    let wall = stage.plate(Vec2::splat(4.0), [150, 150, 150, 255]);
    let thing_behind = stage.plate(Vec2::splat(0.5), [230, 20, 20, 255]);
    let mut instances = vec![thing(1, wall, at(0.0, 0.0, 10.0))];
    let frame = Frame {
        camera: north(),
        sky: noon(),
        // the clouds stay where they are
        elapsed: 0.0,
        ..Frame::default()
    };
    let alone = stage.shoot(&Frame {
        instances: &instances,
        ..frame
    });
    // ten rows in the shade of the wall, and one thing beside it
    for number in 0..100_u32 {
        let (x, y) = (f64::from(number % 10) - 4.5, f64::from(number / 10) - 4.5);
        instances.push(thing(10 + u64::from(number), thing_behind, at(x, y, 20.0)));
    }
    let mut seen = Vec::new();
    for _ in 0..70 {
        seen.push(
            stage
                .draw(&Frame {
                    instances: &instances,
                    ..frame
                })
                .counts
                .seen,
        );
        wait(&stage);
        let hidden = stage.read();
        // the steps of 8 bits are hidden under noise which changes
        assert!(alone.changed(&hidden, 2) == 0, "{}", alone.changed(&hidden, 2));
    }
    let least = seen.iter().min().copied().unwrap_or(0);
    assert!(least < 5, "they are not even drawn: {least}");
    // each is drawn all the same once in a while, so that its textures stay
    let sum: u32 = seen[5..66].iter().map(|seen| seen - 1).sum();
    assert_eq!(sum, 100, "{seen:?}");
    instances.push(thing(500, thing_behind, at(-10.0, 0.0, 20.0)));
    let beside = stage.shoot(&Frame {
        instances: &instances,
        ..frame
    });
    assert!(alone.changed(&beside, 20) > 10, "what is not behind it is seen");
}

/// The camera goes along a street and looks around, and each frame is the same as one in which nothing is left out.
fn walk(anti_aliasing: AntiAliasing, waits: bool) {
    let settings = |hide_covered| Settings {
        anti_aliasing,
        ..with(PictureSettings {
            hide_covered,
            ..nothing()
        })
    };
    let (Some(mut all), Some(mut some)) = (
        Stage::new(SIZE, settings(false)),
        Stage::new(SIZE, settings(true)),
    ) else {
        return;
    };
    let mut instances = Vec::new();
    for stage in [&mut all, &mut some] {
        let grey = stage.colour([130, 130, 130, 255]);
        let house = stage.model("house", cube(Vec3::new(4.0, 5.0, 4.0)), grey);
        let mast = stage.model("mast", cube(Vec3::new(0.1, 5.0, 0.1)), grey);
        let ground = stage.model("ground", floor(300.0), grey);
        let red = stage.colour([230, 20, 20, 255]);
        let small = stage.model("small", cube(Vec3::splat(0.6)), red);
        instances = vec![thing(1, ground, at(0.0, -1.7, 0.0))];
        for number in 0..24_u32 {
            let side = if number % 2 == 0 { 9.0 } else { -9.0 };
            let along = f64::from(number / 2) * 10.5;
            instances.push(thing(10 + u64::from(number), house, at(side, 3.0, along)));
            instances.push(thing(
                100 + u64::from(number),
                mast,
                at(side * 0.4, 3.0, along + 5.0),
            ));
        }
        // yards full of things behind the houses
        for number in 0..400_u32 {
            let side = if number % 2 == 0 { 1.0 } else { -1.0 };
            let place = at(
                side * (15.0 + f64::from(number / 2 % 5) * 3.0),
                -1.0,
                f64::from(number / 10) * 3.0,
            );
            instances.push(thing(1000 + u64::from(number), small, place));
        }
    }
    let (mut most, mut least) = (0, u32::MAX);
    for step in 0..90_u32 {
        // half a turn in a second and a half, while it goes 9 m/s
        let turn = f64::from(step) * 0.035;
        let position = DVec3::new((turn * 2.0).sin() * 2.0, 0.0, 10.0 + f64::from(step) * 0.15);
        let camera = Camera::looking_at(position, position + DVec3::new(turn.sin(), 0.0, turn.cos()));
        let frame = Frame {
            camera,
            sky: dull(),
            instances: &instances,
            cut: step == 0,
            ..Frame::default()
        };
        let whole = all.draw(&frame).counts.seen;
        let part = some.draw(&frame).counts.seen;
        if step > 3 {
            most = most.max(part * 100 / whole.max(1));
            least = least.min(part * 100 / whole.max(1));
        }
        if waits {
            wait(&some);
        }
        let (a, b) = (all.read(), some.read());
        let wrong = a.changed(&b, 4);
        if wrong > 0 {
            a.save("walk all");
            b.save("walk some");
        }
        assert!(
            wrong == 0,
            "{anti_aliasing:?}, step {step}: {wrong} pixels differ"
        );
    }
    println!("{anti_aliasing:?}: {least} to {most} % of the things in the view are drawn");
    assert!(least < 60, "it hides things: {least} %");
}

#[test]
fn a_walk_along_a_street_shows_everything() {
    walk(AntiAliasing::None, true);
}

#[test]
fn a_walk_along_a_street_shows_everything_with_many_samples() {
    walk(AntiAliasing::Samples(4), true);
}

#[test]
fn a_walk_along_a_street_shows_everything_with_old_depths() {
    walk(AntiAliasing::Temporal, false);
}

#[test]
fn a_train_which_goes_by_leaves_no_hole() {
    let settings = with(PictureSettings {
        hide_covered: true,
        ..nothing()
    });
    let Some(mut stage) = Stage::new(SIZE, settings) else {
        return;
    };
    let train = stage.plate(Vec2::new(20.0, 3.0), [120, 120, 120, 255]);
    let red = stage.plate(Vec2::splat(1.0), [230, 20, 20, 255]);
    for step in 0..30_u32 {
        // 60 m/s, and its end passes the thing
        let along = f64::from(step) - 5.0;
        let instances = [
            thing(1, train, at(along, 0.0, 10.0)),
            thing(2, red, at(-1.0, 0.0, 20.0)),
        ];
        stage.draw(&Frame {
            camera: north(),
            sky: dull(),
            instances: &instances,
            cut: step == 0,
            ..Frame::default()
        });
        wait(&stage);
        let picture = stage.read();
        // the thing is 0.5 m wide to each side of -0.5 m at the distance of the train
        let clear = along - 20.0 > 0.3;
        if clear {
            let there = (0..SIZE.0 as usize)
                .filter(|&x| is_red(picture.pixel(x, SIZE.1 as usize / 2)))
                .count();
            assert!(there > 15, "step {step}: {there}");
        }
    }
}

/// A coach with a red lens on its end wall goes straight away from the camera, or comes nearer, or stands. By the pixels it hardly moves,
/// so its wall counts as something which stands still: the lens isn't to be hidden behind where the wall was some frames ago.
#[test]
fn a_lamp_at_the_end_of_a_train_is_seen_in_every_picture() {
    // the farther, the narrower the view, so that it stays some pixels wide
    let settings = with(PictureSettings {
        hide_covered: true,
        ..nothing()
    });
    let Some(mut stage) = Stage::new((640, 360), settings) else {
        return;
    };
    let (white, red) = (
        stage.colour([225, 225, 230, 255]),
        stage.colour([230, 20, 20, 255]),
    );
    let mut coach = PreparedModel::default();
    let mut wall = cube(Vec3::new(1.4, 1.6, 12.0));
    for corner in &mut wall.0 {
        corner.position.z += 12.0;
    }
    coach.add_mesh(&wall.0, &wall.1, white);
    let mut lens = plate(Vec2::splat(0.09));
    for corner in &mut lens.0 {
        corner.position += Vec3::new(0.95, -0.3, -0.002);
    }
    coach.add_mesh(&lens.0, &lens.1, red);
    let coach = stage.supply("coach", coach);
    let mut all = 0;
    for (distance, view) in [(5.0, 60.0), (20.0, 25.0), (40.0, 12.0), (80.0, 6.0), (150.0, 3.0)] {
        for speed in [-20.0, 0.0, 8.0, 17.0, 35.0] {
            for waits in [true, false] {
                let mut without = 0;
                for step in 0..36_u32 {
                    let along = distance + speed * f64::from(step) / 60.0;
                    if along < 2.0 {
                        break;
                    }
                    let instances = [thing(1, coach, at(0.0, 0.0, along))];
                    stage.draw(&Frame {
                        camera: Camera {
                            fov: f32::to_radians(view),
                            ..north()
                        },
                        sky: dull(),
                        instances: &instances,
                        cut: step == 0,
                        ..Frame::default()
                    });
                    if waits {
                        wait(&stage);
                    }
                    let picture = stage.read();
                    let is_there = picture
                        .rgba
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|&[r, g, b, _]| is_red([r, g, b].map(i32::from)));
                    if step >= 4 {
                        without += u32::from(!is_there);
                    }
                    if !is_there {
                        picture.save(&format!("lens {distance} {speed} {step}"));
                    }
                }
                println!("{distance} m, {speed} m/s, {waits}: {without} of 32 pictures without the lens");
                all += without;
            }
        }
    }
    assert_eq!(all, 0, "pictures without the lens");
}

// ---- occlusion

/// A block on the ground, seen from above at an angle.
fn corner(settings: Settings, block: bool, moved: DVec3) -> Option<Picture> {
    let mut stage = Stage::new(SIZE, settings)?;
    let grey = stage.colour([130, 130, 130, 255]);
    let ground = stage.model("ground", floor(60.0), grey);
    let cube = stage.model("block", cube(Vec3::new(2.0, 1.0, 1.0)), grey);
    let place = |x: f64, y: f64, z: f64| DMat4::from_translation(DVec3::new(x, y, z) + moved);
    let mut instances = vec![thing(1, ground, place(0.0, 0.0, 0.0))];
    if block {
        instances.push(thing(2, cube, place(0.0, 1.0, 8.0)));
    }
    let camera = Camera::looking_at(
        DVec3::new(0.0, 3.0, 0.0) + moved,
        DVec3::new(0.0, 0.5, 8.0) + moved,
    );
    let mut picture = stage.shoot(&Frame {
        camera,
        sky: dull(),
        instances: &instances,
        ..Frame::default()
    });
    if stage.renderer.settings().anti_aliasing == AntiAliasing::Temporal {
        for _ in 0..10 {
            stage.draw(&Frame {
                camera,
                sky: dull(),
                instances: &instances,
                ..Frame::default()
            });
        }
        picture = stage.read();
    }
    Some(picture)
}

#[test]
fn the_ground_is_darker_where_a_block_meets_it_and_nowhere_else() {
    for anti_aliasing in [
        AntiAliasing::None,
        AntiAliasing::Samples(4),
        AntiAliasing::Temporal,
    ] {
        let shoot = |occlusion_directions, block, moved| {
            let settings = Settings {
                anti_aliasing,
                ..with(PictureSettings {
                    occlusion_directions,
                    ..nothing()
                })
            };
            corner(settings, block, moved)
        };
        let (Some(off), Some(on)) = (shoot(0, true, DVec3::ZERO), shoot(3, true, DVec3::ZERO)) else {
            return;
        };
        on.save(&format!("corner {anti_aliasing:?}"));
        // the lowest row of the block in the middle column
        let x = SIZE.0 as usize / 2;
        let share =
            |row: usize| on.average(x - 20..x + 20, row..row + 1) / off.average(x - 20..x + 20, row..row + 1);
        let darkest = (60..179).map(share).fold(1.0, f32::min);
        assert!(darkest < 0.9, "{anti_aliasing:?}: {darkest}");
        assert!(
            share(175) > 0.985,
            "{anti_aliasing:?}, far from it: {}",
            share(175)
        );
        // level ground alone keeps all of its light
        let (Some(off), Some(on)) = (shoot(0, false, DVec3::ZERO), shoot(3, false, DVec3::ZERO)) else {
            return;
        };
        assert!(
            on.difference(&off) <= 6,
            "{anti_aliasing:?}: {}",
            on.difference(&off)
        );
    }
}

#[test]
fn occlusion_does_not_change_far_from_the_origin() {
    let settings = || {
        with(PictureSettings {
            occlusion_directions: 3,
            ..nothing()
        })
    };
    let far = DVec3::new(100_000.0, 30.0, -80_000.0);
    if let (Some(near), Some(far)) = (
        corner(settings(), true, DVec3::ZERO),
        corner(settings(), true, far),
    ) {
        // the clouds are others there, but the ground is the same
        let most = (40..SIZE.1 as usize)
            .flat_map(|y| (0..SIZE.0 as usize).map(move |x| (x, y)))
            .map(|(x, y)| (near.brightness(x, y) - far.brightness(x, y)).abs())
            .max();
        assert!(most <= Some(12), "{most:?}");
    }
}

/// What is far behind a thing gets no dark edge from it.
#[test]
fn a_thing_casts_no_dark_edge_on_what_is_far_behind_it() {
    let shoot = |occlusion_directions| {
        let settings = with(PictureSettings {
            occlusion_directions,
            ..nothing()
        });
        let mut stage = Stage::new(SIZE, settings)?;
        let wall = stage.plate(Vec2::splat(60.0), [150, 150, 150, 255]);
        let post = stage.plate(Vec2::new(0.5, 4.0), [150, 150, 150, 255]);
        let instances = [
            thing(1, wall, at(0.0, 0.0, 40.0)),
            thing(2, post, at(0.0, 0.0, 8.0)),
        ];
        Some(stage.shoot(&Frame {
            camera: north(),
            sky: dull(),
            instances: &instances,
            ..Frame::default()
        }))
    };
    if let (Some(off), Some(on)) = (shoot(0), shoot(4)) {
        assert!(on.difference(&off) <= 4, "{}", on.difference(&off));
    }
}

// ---- reflections

const MIRROR: u8 = 255;

/// A red plate standing on a polished floor.
struct Pool {
    stage: Stage,
    instances: Vec<Instance>,
}

impl Pool {
    fn new(settings: Settings, alpha: u8) -> Option<Self> {
        let mut stage = Stage::new(SIZE, settings)?;
        let stone = polished(&mut stage, [40, 40, 40, alpha]);
        let floor = stage.model("floor", floor(60.0), stone);
        let red = stage.plate(Vec2::new(1.0, 1.0), [230, 20, 20, 255]);
        let mut instances = vec![
            thing(1, floor, at(0.0, 0.0, 0.0)),
            thing(2, red, at(0.0, 1.0, 12.0)),
        ];
        if alpha < 255 {
            // a bottom, for what is seen through
            let grey = stage.colour([60, 60, 60, 255]);
            let bottom = stage.model("bottom", floor_at(60.0), grey);
            instances.push(thing(3, bottom, at(0.0, -1.0, 0.0)));
        }
        Some(Self { stage, instances })
    }

    fn frame<'a>(&self, instances: &'a [Instance], along: f64) -> Frame<'a> {
        let eye = DVec3::new(along, 2.0, 0.0);
        Frame {
            camera: Camera::looking_at(eye, eye + DVec3::new(0.0, -0.12, 1.0)),
            sky: dull(),
            instances,
            ..Frame::default()
        }
    }
}

fn floor_at(half: f32) -> (Vec<MeshVertex>, Vec<u32>) {
    floor(half)
}

fn redness([r, g, b]: [i32; 3]) -> i32 {
    r - g.max(b)
}

/// The rows in which the middle of the picture mirrors the plate: worked out from the places alone.
fn mirrored_rows() -> std::ops::Range<usize> {
    let camera = Camera::looking_at(DVec3::Y * 2.0, DVec3::new(0.0, 1.88, 1.0));
    let row = |height: f64| {
        // of a point as high under the floor
        let place = camera.rotation.inverse() * (DVec3::new(0.0, -height, 12.0) - camera.position);
        let slope = place.y / -place.z / f64::from(camera.fov * 0.5).tan();
        ((0.5 - slope * 0.5) * f64::from(SIZE.1)) as usize
    };
    row(0.2)..row(1.8)
}

#[test]
fn a_polished_floor_mirrors_what_stands_on_it() {
    let x = SIZE.0 as usize / 2;
    let rows = mirrored_rows();
    for anti_aliasing in [
        AntiAliasing::None,
        AntiAliasing::Samples(4),
        AntiAliasing::Temporal,
    ] {
        for alpha in [MIRROR, 128] {
            let shoot = |reflection_steps| {
                let settings = Settings {
                    anti_aliasing,
                    ..with(PictureSettings {
                        reflection_steps,
                        ..nothing()
                    })
                };
                let mut pool = Pool::new(settings, alpha)?;
                let instances = pool.instances.clone();
                let frame = pool.frame(&instances, 0.0);
                Some(pool.stage.shoot(&frame))
            };
            let (Some(off), Some(on)) = (shoot(0), shoot(96)) else {
                return;
            };
            let what = format!("{anti_aliasing:?}, opacity {alpha}");
            on.save(&format!("pool {what}"));
            for row in rows.clone() {
                let (without, now) = (redness(off.pixel(x, row)), redness(on.pixel(x, row)));
                assert!(without < 8 && now > 12, "{what}, row {row}: {without} {now}");
            }
            // beside it the floor mirrors the sky as before
            for x in [40, SIZE.0 as usize - 40] {
                for row in rows.clone().step_by(5) {
                    let (a, b) = (off.pixel(x, row), on.pixel(x, row));
                    let most = (0..3).map(|i| (a[i] - b[i]).abs()).max();
                    assert!(most <= Some(4), "{what}, {x} {row}: {a:?} {b:?}");
                }
            }
        }
    }
}

/// The picture which is mirrored is that of the last frame: what moves with the camera has moved since.
#[test]
fn a_reflection_goes_along_with_a_vehicle() {
    let settings = || {
        with(PictureSettings {
            reflection_steps: 96,
            ..nothing()
        })
    };
    let Some(mut pool) = Pool::new(settings(), MIRROR) else {
        return;
    };
    let resting = pool.instances.clone();
    let rest = {
        let frame = pool.frame(&resting, 0.0);
        pool.stage.shoot(&frame)
    };
    let mut ride = |told: bool| {
        let mut last = None;
        for step in 0..6_u32 {
            // 30 m/s
            let along = f64::from(step) * 0.5;
            let mut instances = pool.instances.clone();
            instances[1].transform.w_axis.x = along;
            let carried = [Carried {
                id: 5,
                transform: at(along, 0.0, 12.0),
                centre: Vec3::Y,
                half: Vec3::new(1.0, 1.0, 0.5),
            }];
            let frame = Frame {
                picture: PictureInput {
                    carried: if told { &carried } else { &[] },
                },
                cut: step == 0,
                ..pool.frame(&instances, along)
            };
            pool.stage.draw(&frame);
            last = Some(pool.stage.read());
        }
        last.expect("it rode")
    };
    let (told, not_told) = (ride(true), ride(false));
    let row = mirrored_rows().start + 6;
    let edges = |picture: &Picture| {
        let red: Vec<usize> = (0..SIZE.0 as usize)
            .filter(|&x| redness(picture.pixel(x, row)) > 12)
            .collect();
        (
            red.first().copied().unwrap_or(0),
            red.last().copied().unwrap_or(0),
        )
    };
    let (at_rest, told, not_told) = (edges(&rest), edges(&told), edges(&not_told));
    assert!(at_rest.1 > at_rest.0 + 10, "{at_rest:?}");
    let off = |found: (usize, usize)| found.0.abs_diff(at_rest.0) + found.1.abs_diff(at_rest.1);
    assert!(off(told) <= 2, "{at_rest:?} {told:?}");
    assert!(off(not_told) > 3, "{at_rest:?} {not_told:?}");
}

#[test]
fn a_puddle_mirrors_more_than_dry_ground() {
    let shoot = |wetness: f32| {
        let settings = with(PictureSettings {
            reflection_steps: PictureSettings::of(Quality::High).reflection_steps,
            ..nothing()
        });
        let mut stage = Stage::new(SIZE, settings)?;
        let grey = stage.colour([70, 70, 70, 255]);
        let ground = stage.model("ground", floor(60.0), grey);
        let red = stage.plate(Vec2::new(8.0, 4.0), [230, 20, 20, 255]);
        let instances = [
            thing(1, ground, at(0.0, 0.0, 0.0)),
            thing(2, red, at(0.0, 4.0, 14.0)),
        ];
        let picture = stage.shoot(&Frame {
            camera: Camera::looking_at(DVec3::Y * 1.7, DVec3::new(0.0, 1.2, 10.0)),
            sky: dull(),
            weather: rsz_render::frame::Weather {
                wetness,
                ..Default::default()
            },
            instances: &instances,
            ..Frame::default()
        });
        picture.save(&format!("puddle {wetness}"));
        let red: i32 = (110..170)
            .flat_map(|y| (60..260).map(move |x| (x, y)))
            .map(|(x, y)| redness(picture.pixel(x, y)))
            .sum();
        Some(red as f32 / (60.0 * 200.0))
    };
    if let (Some(dry), Some(wet)) = (shoot(0.0), shoot(1.0)) {
        assert!(wet > dry + 5.0, "{dry} {wet}");
    }
}

// ---- movement, lens

#[test]
fn movement_is_smeared_only_while_something_moves() {
    let shoot = |motion_blur: f32, speed: f64| {
        let settings = with(PictureSettings {
            motion_blur,
            ..nothing()
        });
        let mut stage = Stage::new(SIZE, settings)?;
        let white = stage.plate(Vec2::new(2.0, 2.0), [230, 230, 230, 255]);
        let black = stage.plate(Vec2::splat(40.0), [10, 10, 10, 255]);
        for step in 0..4_u32 {
            let instances = [
                thing(
                    1,
                    white,
                    at(f64::from(step) * speed / 60.0 - 3.0 * speed / 60.0, 0.0, 10.0),
                ),
                thing(2, black, at(0.0, 0.0, 30.0)),
            ];
            stage.draw(&Frame {
                camera: north(),
                sky: dull(),
                instances: &instances,
                elapsed: 1.0 / 60.0,
                cut: step == 0,
                ..Frame::default()
            });
        }
        Some(stage.read())
    };
    // pixels of the middle row between dark and bright
    let soft = |picture: &Picture| {
        let row: Vec<i32> = (0..SIZE.0 as usize)
            .map(|x| picture.brightness(x, SIZE.1 as usize / 2))
            .collect();
        let (least, most) = (row.iter().min().copied(), row.iter().max().copied());
        let (least, most) = (least.unwrap_or(0), most.unwrap_or(0));
        let margin = (most - least) / 10;
        row.iter()
            .filter(|&&light| light > least + margin && light < most - margin)
            .count()
    };
    let (Some(still), Some(sharp), Some(smeared), Some(rest)) = (
        shoot(0.0, 0.0),
        shoot(0.0, 20.0),
        shoot(1.0 / 60.0, 20.0),
        shoot(1.0 / 60.0, 0.0),
    ) else {
        return;
    };
    smeared.save("smeared");
    assert!(
        still.difference(&rest) <= 1,
        "what rests is sharp: {}",
        still.difference(&rest)
    );
    // a third of a metre at 10 m is 7 pixels
    let (sharp, smeared) = (soft(&sharp), soft(&smeared));
    assert!(sharp <= 2 && (4..=16).contains(&smeared), "{sharp} {smeared}");
}

#[test]
fn a_lens_parts_the_colours_in_the_corners_alone() {
    let shoot = |fringes: f32| {
        let settings = with(PictureSettings { fringes, ..nothing() });
        let mut stage = Stage::new(SIZE, settings)?;
        let white = stage.plate(Vec2::new(0.4, 0.4), [230, 230, 230, 255]);
        let black = stage.plate(Vec2::splat(40.0), [10, 10, 10, 255]);
        let instances = [
            thing(1, white, at(0.0, 0.0, 10.0)),
            thing(3, white, at(5.8, 3.0, 10.0)),
            thing(2, black, at(0.0, 0.0, 30.0)),
        ];
        Some(stage.shoot(&Frame {
            camera: north(),
            sky: dull(),
            instances: &instances,
            ..Frame::default()
        }))
    };
    let (Some(plain), Some(parted)) = (shoot(0.0), shoot(0.03)) else {
        return;
    };
    parted.save("fringes");
    let colour = |picture: &Picture, x: std::ops::Range<usize>, y: std::ops::Range<usize>| {
        y.flat_map(|y| x.clone().map(move |x| (x, y)))
            .map(|(x, y)| {
                let [r, _, b] = picture.pixel(x, y);
                (r - b).abs()
            })
            .max()
            .unwrap_or(0)
    };
    assert!(colour(&parted, 0..60, 0..60) > colour(&plain, 0..60, 0..60) + 25);
    let middle = |picture| colour(picture, 140..180, 70..110);
    assert!(
        middle(&parted) <= middle(&plain) + 6,
        "{} {}",
        middle(&parted),
        middle(&plain)
    );
}

#[test]
fn a_white_balance_warms_the_picture() {
    let shoot = |white| {
        let mut stage = Stage::new(SIZE, with(PictureSettings { white, ..nothing() }))?;
        let grey = stage.plate(Vec2::splat(40.0), [128, 128, 128, 255]);
        Some(
            stage
                .shoot(&Frame {
                    camera: north(),
                    sky: dull(),
                    instances: &[thing(1, grey, at(0.0, 0.0, 10.0))],
                    ..Frame::default()
                })
                .middle(),
        )
    };
    if let (Some(plain), Some(warm)) = (shoot(WhiteBalance::NEUTRAL), shoot(WhiteBalance::WARM)) {
        assert!(
            warm[0] > plain[0] + 2 && warm[2] < plain[2] - 4,
            "{plain:?} {warm:?}"
        );
        assert!((warm[1] - plain[1]).abs() <= 3, "{plain:?} {warm:?}");
    }
}

// ---- all together

#[test]
fn everything_together_on_every_kind_of_card() {
    for modest in [false, true] {
        let options = GpuOptions {
            modest,
            ..GpuOptions::default()
        };
        let Ok(gpu) = Gpu::headless(&options) else { return };
        let mut stage = Stage {
            renderer: Renderer::new(&gpu, with(nothing())),
            target: rsz_render::capture::Offscreen::new(&gpu, SIZE.0, SIZE.1),
            time: 0.0,
        };
        let stone = polished(&mut stage, [90, 90, 90, 255]);
        let floor = stage.model("floor", floor(60.0), stone);
        let red = stage.model("cube", cube(Vec3::ONE), stone);
        let turned =
            DMat4::from_rotation_translation(DQuat::from_rotation_y(0.4), DVec3::new(0.0, 1.0, 12.0));
        let instances = [thing(1, floor, at(0.0, 0.0, 0.0)), thing(2, red, turned)];
        let frame = Frame {
            camera: Camera::looking_at(DVec3::Y * 2.0, DVec3::new(0.0, 1.0, 12.0)),
            sky: noon(),
            instances: &instances,
            elapsed: 1.0 / 60.0,
            ..Frame::default()
        };
        let plain = stage.shoot(&frame);
        for (number, anti_aliasing) in [
            AntiAliasing::None,
            AntiAliasing::Samples(4),
            AntiAliasing::Temporal,
        ]
        .into_iter()
        .enumerate()
        {
            for render_scale in [1.0, 0.7] {
                stage.renderer.set_settings(Settings {
                    anti_aliasing,
                    render_scale,
                    ..with(PictureSettings {
                        motion_blur: 0.01,
                        fringes: 0.01,
                        white: WhiteBalance::WARM,
                        ..PictureSettings::of(Quality::Ultra)
                    })
                });
                let all = stage.shoot(&frame);
                all.save(&format!("everything {modest} {number} {render_scale}"));
                let light = |picture: &Picture| picture.average(0..SIZE.0 as usize, 0..SIZE.1 as usize);
                let share = light(&all) / light(&plain);
                assert!(
                    (0.75..1.2).contains(&share),
                    "{modest} {anti_aliasing:?} {render_scale}: {share}"
                );
            }
        }
        // and off again, nothing of it stays
        stage.renderer.set_settings(with(nothing()));
        let again = stage.shoot(&frame);
        assert!(plain.difference(&again) <= 1, "{}", plain.difference(&again));
    }
}

// ---- times

/// Prints what each part costs the card at each level, in a wet street of polished houses at 1920x1080. The frames of the kinds are
/// drawn in turn, for a card changes its clock all the time.
#[test]
#[ignore = "it measures for some seconds: cargo test --release -p rsz-render --test picture -- --ignored --nocapture"]
fn what_it_costs() {
    let Some(gpu) = gpu() else { return };
    let size = (1920, 1080);
    let off = |quality| Settings {
        upload_bytes: 1 << 30,
        picture: nothing(),
        ..Settings::of(quality)
    };
    for quality in [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra] {
        let level = PictureSettings::of(quality);
        let kinds: Vec<(&str, PictureSettings)> = vec![
            ("nothing", nothing()),
            (
                "hidden things",
                PictureSettings {
                    hide_covered: true,
                    ..nothing()
                },
            ),
            (
                "occlusion",
                PictureSettings {
                    occlusion_directions: level.occlusion_directions.max(2),
                    occlusion_steps: level.occlusion_steps,
                    ..nothing()
                },
            ),
            (
                "reflections",
                PictureSettings {
                    reflection_steps: level.reflection_steps.max(48),
                    ..nothing()
                },
            ),
            (
                "occlusion and reflections",
                PictureSettings {
                    occlusion_directions: level.occlusion_directions.max(2),
                    occlusion_steps: level.occlusion_steps,
                    reflection_steps: level.reflection_steps.max(48),
                    ..nothing()
                },
            ),
            (
                "motion blur",
                PictureSettings {
                    motion_blur: 0.01,
                    motion_blur_samples: level.motion_blur_samples,
                    ..nothing()
                },
            ),
            (
                "fringes, white",
                PictureSettings {
                    fringes: 0.01,
                    white: WhiteBalance::WARM,
                    ..nothing()
                },
            ),
            ("the level", level),
        ];
        let mut stages = Vec::new();
        for (_, picture) in &kinds {
            let mut stage = Stage {
                renderer: Renderer::new(
                    &gpu,
                    Settings {
                        picture: picture.clone(),
                        ..off(quality)
                    },
                ),
                target: rsz_render::capture::Offscreen::new(&gpu, size.0, size.1),
                time: 0.0,
            };
            assert!(stage.renderer.measure(true), "the card has a clock");
            let instances = street(&mut stage);
            stages.push((stage, instances, Vec::<f32>::new(), Vec::<f64>::new()));
        }
        for step in 0..160_u32 {
            for (stage, instances, times, processor) in &mut stages {
                let along = 10.0 + f64::from(step) * 0.2;
                let eye = DVec3::new(0.5, 0.0, along);
                let start = std::time::Instant::now();
                stage.draw(&Frame {
                    camera: Camera::looking_at(eye, eye + DVec3::new(0.1, -0.05, 1.0)),
                    sky: noon(),
                    weather: rsz_render::frame::Weather {
                        wetness: 1.0,
                        ..Default::default()
                    },
                    instances,
                    elapsed: 1.0 / 60.0,
                    cut: step == 0,
                    ..Frame::default()
                });
                if step > 30 {
                    processor.push(start.elapsed().as_secs_f64() * 1000.0);
                    times.extend(stage.renderer.times().map(|times| times.whole));
                }
                wait(stage);
            }
        }
        println!("{quality:?}");
        for ((name, _), (stage, _, times, processor)) in kinds.iter().zip(&mut stages) {
            times.sort_by(f32::total_cmp);
            processor.sort_by(f64::total_cmp);
            let passes: Vec<String> = stage
                .renderer
                .times()
                .iter()
                .flat_map(|times| &times.passes)
                .filter(|pass| pass.milliseconds > 0.005 && !pass.within)
                .map(|pass| format!("{} {:.2}", pass.name, pass.milliseconds))
                .collect();
            println!(
                "  {name}: card {:.2} ms, processor {:.2} ms; {}",
                times[times.len() / 2],
                processor[processor.len() / 2],
                passes.join(", ")
            );
            stage.read().save(&format!("cost {quality:?} {name}"));
        }
    }
}

/// Houses along a street with yards behind them, things in the yards, and a few of them in the street.
fn street(stage: &mut Stage) -> Vec<Instance> {
    let wall = polished(stage, [150, 140, 120, 255]);
    let ground_colour = stage.colour([90, 90, 90, 255]);
    let ground = stage.model("ground", floor(400.0), ground_colour);
    let house = stage.model("house", cube(Vec3::new(4.0, 5.0, 4.0)), wall);
    let mut kinds = Vec::new();
    for (index, colour) in [[200, 60, 50, 255], [60, 120, 180, 255], [180, 170, 60, 255]]
        .into_iter()
        .enumerate()
    {
        let paint = polished(stage, colour);
        kinds.push(stage.model(&format!("small {index}"), cube(Vec3::splat(0.6)), paint));
    }
    let mut instances = vec![thing(1, ground, at(0.0, -1.7, 0.0))];
    for number in 0..60_u32 {
        let side = if number % 2 == 0 { 9.0 } else { -9.0 };
        instances.push(thing(
            10 + u64::from(number),
            house,
            at(side, 3.3, f64::from(number / 2) * 10.5),
        ));
    }
    for number in 0..3000_u32 {
        let side = if number % 2 == 0 { 1.0 } else { -1.0 };
        let near = if number % 40 < 2 {
            4.0
        } else {
            15.0 + f64::from(number / 2 % 10) * 3.0
        };
        instances.push(thing(
            1000 + u64::from(number),
            kinds[number as usize % 3],
            at(side * near, -1.1, f64::from(number / 20) * 2.0),
        ));
    }
    instances
}

/// A ball of so many rings, with 2 * rings * sides triangles.
fn ball(rings: u32, sides: u32) -> (Vec<MeshVertex>, Vec<u32>) {
    let mut vertices = Vec::new();
    for ring in 0..=rings {
        for side in 0..=sides {
            let (down, around) = (
                ring as f32 / rings as f32 * std::f32::consts::PI,
                side as f32 / sides as f32 * std::f32::consts::TAU,
            );
            let normal = Vec3::new(down.sin() * around.cos(), down.cos(), down.sin() * around.sin());
            vertices.push(MeshVertex {
                position: normal * 0.7,
                normal,
                uv: Vec2::new(around, down),
            });
        }
    }
    let quads = (0..rings).flat_map(|ring| (0..sides).map(move |side| ring * (sides + 1) + side));
    let indices = quads
        .flat_map(|a| [a, a + 1, a + sides + 2, a, a + sides + 2, a + sides + 1])
        .collect();
    (vertices, indices)
}

/// Prints what leaving hidden things out saves: the same street, but the yards are full of 200 kinds of things of 4000 triangles.
#[test]
#[ignore = "it measures for some seconds: cargo test --release -p rsz-render --test picture -- --ignored --nocapture"]
fn what_hiding_saves() {
    let Some(gpu) = gpu() else { return };
    let mut stages = Vec::new();
    for hide_covered in [false, true] {
        let mut stage = Stage {
            renderer: Renderer::new(
                &gpu,
                Settings {
                    upload_bytes: 1 << 30,
                    ..with(PictureSettings {
                        hide_covered,
                        ..nothing()
                    })
                },
            ),
            target: rsz_render::capture::Offscreen::new(&gpu, 1920, 1080),
            time: 0.0,
        };
        assert!(stage.renderer.measure(true), "the card has a clock");
        let mut instances = street(&mut stage);
        let kinds: Vec<ModelId> = (0..200_u32)
            .map(|kind| {
                let paint = stage.colour([(kind + 40) as u8, 120, (250 - kind) as u8, 255]);
                stage.model(&format!("ball {kind}"), ball(40, 50), paint)
            })
            .collect();
        for (number, instance) in instances.iter_mut().skip(61).enumerate() {
            instance.model = kinds[number % kinds.len()];
        }
        stages.push((stage, instances, Vec::new(), Vec::new(), Stats::default()));
    }
    for step in 0..160_u32 {
        for (stage, instances, card, processor, stats) in &mut stages {
            let eye = DVec3::new(0.5, 0.0, 10.0 + f64::from(step) * 0.2);
            let start = std::time::Instant::now();
            *stats = stage.draw(&Frame {
                camera: Camera::looking_at(eye, eye + DVec3::new(0.1, -0.05, 1.0)),
                sky: noon(),
                instances,
                cut: step == 0,
                ..Frame::default()
            });
            if step > 30 {
                processor.push(start.elapsed().as_secs_f64() * 1000.0);
                card.extend(stage.renderer.times().map(|times| f64::from(times.whole)));
            }
            wait(stage);
        }
    }
    for (name, (_, _, card, processor, stats)) in
        ["everything", "hidden things left out"].iter().zip(&mut stages)
    {
        card.sort_by(f64::total_cmp);
        processor.sort_by(f64::total_cmp);
        println!(
            "{name}: card {:.2} ms, processor {:.2} ms, {:?}",
            card[card.len() / 2],
            processor[processor.len() / 2],
            stats.counts
        );
    }
}
