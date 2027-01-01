// SPDX-License-Identifier: MPL-2.0
//! What grows and what it grows on: src/nature.

mod common;
#[allow(dead_code, reason = "the example `view-model` takes the rest")]
#[path = "../examples/support/installation.rs"]
mod installation;
#[path = "nature/installed.rs"]
mod installed;
#[path = "nature/looks.rs"]
mod looks;
#[path = "nature/scenes.rs"]
mod scenes;

use std::sync::Arc;

use common::*;
use glam::{DMat4, DQuat, DVec2, DVec3, Vec2, Vec3};
use rsz_render::frame::{Instance, Weather};
use rsz_render::material::{Features, MaterialDesc, Role};
use rsz_render::nature::*;
use rsz_render::*;
use scenes::Making;

/// Settings with grass and ground, but nothing else which makes the brightness of a pixel depend on its neighbours.
fn natural() -> Settings {
    plain_settings()
}

/// Level ground of one or more colours around the origin, 64 m wide.
fn level(stage: &mut Stage, colours: &[[u8; 4]]) -> (Vec<GroundLayer>, Ground) {
    let layers: Vec<GroundLayer> = colours
        .iter()
        .map(|colour| GroundLayer {
            material: stage.colour(*colour),
            size: 4.0,
            rotation: 0.0,
        })
        .collect();
    let ground = Ground::new(64.0, 32, &[0.0; 33 * 33], &|_, _| None).expect("sound ground");
    (layers, ground)
}

fn tile(ground: Ground) -> GroundTile {
    GroundTile {
        id: 1,
        version: 1,
        corner: DVec2::splat(-32.0),
        size: 64.0,
        ground: Arc::new(ground),
    }
}

/// From 2 m over the ground 12 m south of the origin.
fn over_the_ground() -> Camera {
    Camera::looking_at(DVec3::new(0.0, 2.0, -12.0), DVec3::ZERO)
}

fn green_ones(picture: &Picture) -> usize {
    let size = picture.width * picture.height;
    let is_green = |[r, g, b]: [i32; 3]| g > r + 8 && g > b + 25;
    (0..size)
        .filter(|index| is_green(picture.pixel(index % picture.width, index / picture.width)))
        .count()
}

/// What is painted is seen where it is painted, turned and mixed as the weights say.
#[test]
fn the_ground_shows_what_is_painted_on_it() {
    let Some(mut stage) = Stage::new((160, 90), natural()) else {
        return;
    };
    let (layers, ground) = level(&mut stage, &[[200, 40, 40, 255], [40, 60, 200, 255]]);
    // red to the west, blue to the east, a metre of both between them
    const SIDE: usize = 65;
    let share = |index: usize| ((index % SIDE) as f32 - 31.5).clamp(0.0, 1.0);
    let red = (0..SIDE * SIDE).map(|index| (share(index) * 255.0) as u8);
    let blue = (0..SIDE * SIDE).map(|index| 255 - (share(index) * 255.0) as u8);
    let weights: Vec<u8> = red.chain(blue).collect();
    let tiles = [tile(ground.painted(layers, SIDE, &weights).expect("sound paint"))];
    let frame = Frame {
        camera: over_the_ground(),
        sky: noon(),
        nature: NatureInput {
            tiles: &tiles,
            ..NatureInput::default()
        },
        ..Frame::default()
    };
    let picture = stage.shoot(&frame);
    picture.save("nature painted");
    // the west is on the left of who looks north
    assert!(is_red(picture.pixel(40, 60)), "{:?}", picture.pixel(40, 60));
    assert!(is_blue(picture.pixel(120, 60)), "{:?}", picture.pixel(120, 60));
    let [r, _, b] = picture.pixel(80, 60);
    assert!(r > 50 && b > 50, "both in the middle: {r} {b}");
    // nothing of it moves
    let motion = stage.motion(80, 60);
    assert!(motion.length() < 1e-5, "{motion}");
    // without the square there is nothing
    let bare = stage.shoot(&Frame {
        nature: NatureInput::default(),
        ..frame
    });
    assert!(!is_red(bare.pixel(40, 60)));
}

/// A hole lets one look through, up to its edge.
#[test]
fn holes_are_cut_out() {
    let Some(mut stage) = Stage::new((160, 90), natural()) else {
        return;
    };
    let (layers, ground) = level(&mut stage, &[[200, 40, 40, 255]]);
    let under = stage.colour([40, 60, 200, 255]);
    let under = stage.model("under", floor(30.0), under);
    let instances = [thing(1, under, at(0.0, -1.5, 0.0))];
    // 8 m around the origin
    let mask: Vec<u8> = (0..65 * 65)
        .map(|index| {
            let (x, z) = (index % 65, index / 65);
            if (28..=36).contains(&x) && (28..=36).contains(&z) {
                255
            } else {
                0
            }
        })
        .collect();
    let whole = tile(ground.clone().covered(layers[0]));
    let cut = tile(ground.covered(layers[0]).cut(65, &mask).expect("sound holes"));
    let frame = Frame {
        camera: over_the_ground(),
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    };
    let mut shoot = |version: u32, tile: &GroundTile| {
        let tiles = [GroundTile {
            version,
            ..tile.clone()
        }];
        let nature = NatureInput {
            tiles: &tiles,
            ..NatureInput::default()
        };
        stage.shoot(&Frame { nature, ..frame })
    };
    let (closed, open) = (shoot(1, &whole), shoot(2, &cut));
    open.save("nature hole");
    assert!(
        is_red(closed.pixel(80, 45)) && is_blue(open.pixel(80, 45)),
        "{:?}",
        open.pixel(80, 45)
    );
    assert!(is_red(open.pixel(80, 85)) && is_red(open.pixel(10, 45)));
}

/// The same land with coarser squares beside finer ones, near and far: no gap shows the sky, and where a mesh changes nothing jumps.
#[test]
fn hills_have_no_gaps_and_do_not_jump() {
    let Some(mut stage) = Stage::new((320, 180), natural()) else {
        return;
    };
    let layers = scenes::materials(&mut stage);
    let making = |cells: usize| Making {
        cells,
        grass: false,
        layers,
    };
    let tiles: Vec<GroundTile> = (-3..3)
        .flat_map(|z| (-3..3).map(move |x| (x, z)))
        .map(|(x, z)| scenes::square(x, z, &making(if (x + z) % 2 == 0 { 125 } else { 50 })))
        .collect();
    // red far under the land shows through every gap
    let red = stage.colour([230, 10, 10, 255]);
    let under = stage.model("under", floor(3000.0), red);
    let instances = [thing(1, under, at(0.0, -40.0, 0.0))];
    let look = |x: f64| Frame {
        camera: Camera::looking_at(DVec3::new(x, 90.0, -300.0), DVec3::new(x, 0.0, -80.0)),
        sky: noon(),
        instances: &instances,
        nature: NatureInput {
            tiles: &tiles,
            ..NatureInput::default()
        },
        ..Frame::default()
    };
    let picture = stage.shoot(&look(10.0));
    picture.save("nature hills");
    let gaps = (0..320 * 130)
        .filter(|index| {
            // the horizon is in the first rows
            let [r, g, _] = picture.pixel(index % 320, 50 + index / 320);
            r > g + 70
        })
        .count();
    assert_eq!(gaps, 0, "one sees through the land");
    // coarser meshes from nearer on change little: the light stays that of all the points
    let mut settings = natural();
    settings.nature.terrain_detail = 40.0;
    stage.renderer.set_settings(settings);
    let coarse = stage.shoot(&look(10.0));
    let changed = coarse.changed(&picture, 24);
    assert!(changed < 320 * 180 / 25, "{changed} pixels changed");
}

fn meadow(stage: &mut Stage, version: u32) -> [GroundTile; 1] {
    let (layers, ground) = level(stage, &[[110, 80, 55, 255]]);
    let ground = ground
        .covered(layers[0])
        .grown(vec![0], 9, &[255; 81])
        .expect("sound grass");
    [GroundTile {
        version,
        ..tile(ground)
    }]
}

/// Grass where it is sown, up to its reach, and none when it is switched off.
#[test]
fn grass_grows_where_it_is_sown() {
    let Some(mut stage) = Stage::new((320, 180), natural()) else {
        return;
    };
    let tiles = meadow(&mut stage, 1);
    let kinds = [GrassKind::default()];
    let frame = |kinds| Frame {
        camera: over_the_ground(),
        sky: noon(),
        nature: NatureInput {
            tiles: &tiles,
            kinds,
            ..NatureInput::default()
        },
        ..Frame::default()
    };
    let grown = stage.shoot(&frame(&kinds));
    grown.save("nature meadow");
    let bare = stage.shoot(&frame(&[]));
    let (green, brown) = (green_ones(&grown), green_ones(&bare));
    assert!(
        green > 320 * 180 / 3 && brown < 100,
        "{green} and {brown} green pixels"
    );
    // the same blades stand at the same places in every picture
    let again = stage.shoot(&frame(&kinds));
    assert!(again.changed(&grown, 3) < 60, "{}", again.changed(&grown, 3));
    assert!(stage.motion(160, 120).length() < 1e-4);
    // without blades the ground takes the colour of the grass, about as bright
    let mut settings = natural();
    settings.nature.grass = false;
    stage.renderer.set_settings(settings);
    let painted = stage.shoot(&frame(&kinds));
    painted.save("nature meadow from afar");
    let rows = 90..150;
    let (blades, paint) = (grown.average(0..320, rows.clone()), painted.average(0..320, rows));
    assert!((blades / paint - 1.0).abs() < 0.35, "{blades} and {paint}");
}

/// Settings may change while the game runs: what was kept of the old ones must not show.
#[test]
fn settings_change_between_frames() {
    let Some(mut stage) = Stage::new((320, 180), natural()) else {
        return;
    };
    let tiles = meadow(&mut stage, 1);
    let kinds = [GrassKind::default()];
    let frame = |z: f64| Frame {
        camera: Camera::looking_at(DVec3::new(0.0, 2.0, z), DVec3::new(0.0, 0.0, z + 12.0)),
        sky: noon(),
        nature: NatureInput {
            tiles: &tiles,
            kinds: &kinds,
            ..NatureInput::default()
        },
        ..Frame::default()
    };
    let wanted = stage.shoot(&frame(5.0));
    let mut other = natural();
    other.nature.grass = false;
    other.nature.layer_side = 128;
    other.anti_aliasing = AntiAliasing::Temporal;
    stage.shoot(&frame(-25.0));
    stage.renderer.set_settings(other);
    stage.shoot(&frame(-25.0));
    stage.renderer.set_settings(natural());
    let again = stage.shoot(&frame(5.0));
    assert!(again.changed(&wanted, 3) < 60, "{}", again.changed(&wanted, 3));
}

/// The wind moves the blades, and how far is known to who blends pictures.
#[test]
fn wind_goes_through_the_grass() {
    let Some(mut stage) = Stage::new((320, 180), natural()) else {
        return;
    };
    let tiles = meadow(&mut stage, 1);
    let kinds = [GrassKind {
        height: 0.8,
        ..GrassKind::default()
    }];
    let frame = |wind: f32| Frame {
        camera: over_the_ground(),
        sky: noon(),
        elapsed: 0.05,
        weather: Weather {
            wind: Vec2::new(wind, 0.0),
            ..Weather::default()
        },
        nature: NatureInput {
            tiles: &tiles,
            kinds: &kinds,
            ..NatureInput::default()
        },
        ..Frame::default()
    };
    let calm = stage.shoot(&frame(0.0));
    stage.draw(&frame(0.0));
    assert!(stage.read().changed(&calm, 3) < 60);
    let windy = stage.shoot(&frame(12.0));
    windy.save("nature wind");
    stage.draw(&frame(12.0));
    let later = stage.read();
    assert!(later.changed(&windy, 12) > 2000, "{}", later.changed(&windy, 12));
    let pictures = stage.renderer.pictures().expect("frames were drawn");
    let motion = stage.layer(pictures.motion, 4);
    let moving = motion
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|texel| {
            let of = |at: usize| half_float(u16::from_le_bytes([texel[at], texel[at + 1]]));
            Vec2::new(of(0) * 320.0, of(2) * 180.0).length() > 0.05
        })
        .count();
    assert!(moving > 3000, "{moving} pixels know that they move");
}

/// Who walks through the grass presses it down, and a fast train bends what stands beside it.
#[test]
fn grass_is_pressed_down() {
    let Some(mut stage) = Stage::new((320, 180), natural()) else {
        return;
    };
    let tiles = meadow(&mut stage, 1);
    let kinds = [GrassKind {
        height: 0.6,
        ..GrassKind::default()
    }];
    let shoot = |stage: &mut Stage, pushers: &[Pusher]| {
        let frame = Frame {
            camera: over_the_ground(),
            sky: noon(),
            nature: NatureInput {
                tiles: &tiles,
                kinds: &kinds,
                pushers,
                ..NatureInput::default()
            },
            ..Frame::default()
        };
        stage.shoot(&frame)
    };
    let upright = shoot(&mut stage, &[]);
    let heavy = Pusher {
        centre: DVec3::new(0.0, 0.9, -5.0),
        rotation: DQuat::IDENTITY,
        half: Vec3::new(1.2, 0.9, 1.2),
        velocity: Vec3::ZERO,
        weight: 1.0,
    };
    let pressed = shoot(&mut stage, &[heavy]);
    pressed.save("nature pressed");
    // the brown ground comes out in the middle, and nothing changes far from there
    let middle = |picture: &Picture| {
        (125..190)
            .flat_map(|x| (102..117).map(move |y| (x, y)))
            .filter(|&(x, y)| {
                let [r, g, _] = picture.pixel(x, y);
                g > r
            })
            .count()
    };
    assert!(
        middle(&pressed) * 3 < middle(&upright) * 2,
        "{} of {}",
        middle(&pressed),
        middle(&upright)
    );
    let left = |picture: &Picture| picture.average(0..60, 90..180);
    assert!(
        (left(&pressed) / left(&upright) - 1.0).abs() < 0.01,
        "far from there nothing changes"
    );
    // high over the ground, on a bridge, it does nothing
    let over = Pusher {
        centre: DVec3::new(0.0, 9.0, -5.0),
        ..heavy
    };
    let mut other = Stage::new((320, 180), natural()).expect("there was a card before");
    let tiles_there = meadow(&mut other, 1);
    drop(tiles_there);
    let bridge = shoot(&mut other, &[over]);
    assert!(
        bridge.changed(&upright, 12) < 100,
        "{}",
        bridge.changed(&upright, 12)
    );
    let train = Pusher {
        centre: DVec3::new(3.0, 2.2, -5.0),
        half: Vec3::new(1.5, 2.0, 10.0),
        velocity: Vec3::new(0.0, 0.0, 40.0),
        weight: 0.0,
        ..heavy
    };
    let dragged = shoot(&mut other, &[train]);
    dragged.save("nature train");
    assert!(
        dragged.changed(&upright, 12) > 3000,
        "{}",
        dragged.changed(&upright, 12)
    );
}

/// Feet press the grass down, and it gets up again, however many pictures a second there are.
#[test]
fn pressed_grass_gets_up_as_soon_with_many_pictures_a_second_as_with_few() {
    let feet = Pusher {
        centre: DVec3::new(0.0, 0.9, -5.0),
        rotation: DQuat::IDENTITY,
        half: Vec3::new(1.2, 0.9, 1.2),
        velocity: Vec3::ZERO,
        weight: 1.0,
    };
    let mut found = Vec::new();
    for rate in [30.0_f32, 240.0] {
        let Some(mut stage) = Stage::new((160, 90), natural()) else {
            return;
        };
        let tiles = meadow(&mut stage, 1);
        let kinds = [GrassKind {
            height: 0.6,
            ..GrassKind::default()
        }];
        let mut pass = |seconds: f32, pushers: &[Pusher]| {
            for _ in 0..(seconds * rate) as u32 {
                stage.draw(&Frame {
                    camera: over_the_ground(),
                    sky: noon(),
                    elapsed: 1.0 / rate,
                    nature: NatureInput {
                        tiles: &tiles,
                        kinds: &kinds,
                        pushers,
                        ..NatureInput::default()
                    },
                    ..Frame::default()
                });
            }
            stage.read()
        };
        let upright = pass(1.0, &[]);
        let pressed = pass(0.5, &[feet]);
        let later = pass(20.0, &[]);
        later.save(&format!("nature got up {rate}"));
        let [down, left] = [&pressed, &later].map(|picture| picture.changed(&upright, 12));
        println!("{rate} a second: {down} pixels pressed, {left} still after 20 s");
        assert!(down > 200, "{down}");
        found.push(left as f32 / down as f32);
    }
    assert!(
        found[1] < 0.75 && (found[0] - found[1]).abs() < 0.12,
        "the share which still differs after 20 s: {found:?}"
    );
}

/// Everything is worked out from the camera: 100 km away the picture is the same.
#[test]
fn far_from_the_origin_the_land_looks_the_same() {
    let Some(mut stage) = Stage::new((320, 180), natural()) else {
        return;
    };
    // a whole number of times all that repeats: the noise by the place, the gusts, the textures
    let away = DVec3::new(128_000.0, 0.0, -256_000.0);
    let kinds = [GrassKind::default()];
    let mut shoot = |origin: DVec3| {
        let tiles = meadow(&mut stage, 1).map(|tile| GroundTile {
            id: origin.x as u64 + 1,
            corner: tile.corner + DVec2::new(origin.x, origin.z),
            ..tile
        });
        let camera = over_the_ground();
        stage.shoot(&Frame {
            camera: Camera {
                position: camera.position + origin,
                ..camera
            },
            sky: noon(),
            nature: NatureInput {
                tiles: &tiles,
                kinds: &kinds,
                ..NatureInput::default()
            },
            ..Frame::default()
        })
    };
    let (here, there) = (shoot(DVec3::ZERO), shoot(away));
    // each patch has other blades, so they are compared as a field
    for rows in [80..110, 110..140, 140..180] {
        let (a, b) = (here.average(0..320, rows.clone()), there.average(0..320, rows));
        assert!((a / b - 1.0).abs() < 0.03, "{a} and {b}");
    }
}

/// A tree goes with the wind, the more the higher, its shadow with it, and its root stays.
#[test]
fn a_tree_sways() {
    let Some(mut stage) = Stage::new((180, 180), natural()) else {
        return;
    };
    let sway = Sway {
        height: 9.0,
        stiffness: 0.3,
        flutter: 0.03,
    };
    let tree = scenes::tree(&mut stage, Some(sway));
    let instances = [Instance::new(1, tree, DMat4::from_rotation_y(0.7))];
    let frame = |wind: Vec2| Frame {
        camera: Camera::looking_at(DVec3::new(0.0, 4.5, -14.0), DVec3::new(0.0, 4.5, 0.0)),
        sky: noon(),
        elapsed: 0.1,
        instances: &instances,
        weather: Weather {
            wind,
            ..Weather::default()
        },
        ..Frame::default()
    };
    let is_tree = |[_, g, b]: [i32; 3]| g > b;
    // the middle of what is there in some rows, pixels from the left
    let middle = |picture: &Picture, rows: std::ops::Range<usize>| {
        let there: Vec<usize> = rows
            .flat_map(|y| (0..180).map(move |x| (x, y)))
            .filter(|&(x, y)| is_tree(picture.pixel(x, y)))
            .map(|(x, _)| x)
            .collect();
        there.iter().sum::<usize>() as f32 / there.len().max(1) as f32
    };
    let calm = stage.shoot(&frame(Vec2::ZERO));
    // from the west, which is on the left, so the crown goes to the right
    let windy = stage.shoot(&frame(Vec2::new(-14.0, 0.0)));
    windy.save("nature tree");
    let went = |rows: std::ops::Range<usize>| middle(&windy, rows.clone()) - middle(&calm, rows);
    let (top, root) = (went(5..40), went(160..170));
    assert!(
        top > 1.0 && root.abs() < 0.5,
        "the top went {top} and the root {root} pixels"
    );
    stage.draw(&frame(Vec2::new(-14.0, 0.0)));
    let motions: Vec<f32> = (5..175)
        .step_by(5)
        .map(|y| stage.motion(90, y).length() * 180.0)
        .collect();
    assert!(motions.iter().any(|motion| *motion > 0.05), "{motions:?}");
    // with swaying switched off it stands
    let mut settings = natural();
    settings.nature.sway = false;
    stage.renderer.set_settings(settings);
    let still = stage.shoot(&frame(Vec2::new(-14.0, 0.0)));
    assert!(still.changed(&calm, 3) < 20, "{}", still.changed(&calm, 3));
}

/// The ballast of a track is that of its neighbour at the joint, half of each when both pass, and its own farther on.
#[test]
fn a_track_passes_into_its_neighbour() {
    let Some(mut stage) = Stage::new((160, 90), natural()) else {
        return;
    };
    let blue = stage.colour([40, 60, 200, 255]);
    let texture = stage.renderer.resources.texture("ballast", Role::Diffuse);
    stage
        .renderer
        .resources
        .supply_texture(texture, PreparedTexture::plain([200, 40, 40, 255]));
    let own = MaterialDesc::of_texture(texture).passing(77);
    let own = stage.renderer.resources.material(own);
    let bed = stage.model("bed", floor(20.0), own);
    let instances = [thing(1, bed, at(0.0, 0.0, 0.0))];
    let shoot = |stage: &mut Stage, mutual: bool, number: u16| {
        // from the edge in the west to the east, 20 m long
        let end = PassingEnd {
            point: DVec3::new(20.0, 0.0, 0.0),
            inward: DVec3::NEG_X,
            length: 20.0,
            mutual,
            neighbour: blue,
        };
        let passings = [TrackPassing {
            number,
            ends: [None, Some(end), None],
        }];
        stage.shoot(&Frame {
            camera: Camera::looking_at(DVec3::new(0.0, 30.0, -0.1), DVec3::ZERO),
            sky: noon(),
            instances: &instances,
            nature: NatureInput {
                passings: &passings,
                ..NatureInput::default()
            },
            ..Frame::default()
        })
    };
    // the west is on the left
    let whole = shoot(&mut stage, false, 77);
    whole.save("nature passing");
    let (joint, inside) = ((12, 45), (130, 45));
    assert!(
        is_blue(whole.pixel(joint.0, joint.1)),
        "{:?}",
        whole.pixel(joint.0, joint.1)
    );
    assert!(
        is_red(whole.pixel(inside.0, inside.1)),
        "{:?}",
        whole.pixel(inside.0, inside.1)
    );
    let both = shoot(&mut stage, true, 77);
    let [r, _, b] = both.pixel(joint.0, joint.1);
    assert!(r > 70 && b > 70, "{r} {b}");
    // the material of a track nobody describes is as it is
    let other = shoot(&mut stage, true, 78);
    assert!(is_red(other.pixel(joint.0, joint.1)));
}

/// At the joint of two tracks described by roughness and occlusion these pass too, not only the colour.
#[test]
fn the_whole_material_of_a_track_passes_into_its_neighbour() {
    let Some(mut stage) = Stage::new((160, 90), natural()) else {
        return;
    };
    let mut ballast = |name: &str, occlusion: u8| {
        let resources = &mut stage.renderer.resources;
        let colour = resources.texture("ballast", Role::Diffuse);
        resources.supply_texture(colour, PreparedTexture::plain([160, 160, 160, 255]));
        let surface = resources.texture(name, Role::Gloss);
        resources.supply_texture(surface, PreparedTexture::plain([occlusion, 255, 0, 255]));
        let mut desc = MaterialDesc::of_texture(colour);
        desc.features = desc.features | Features::PBR;
        desc.textures[Role::Gloss as usize] = Some(surface);
        desc
    };
    let (own, covered) = (ballast("open", 255), ballast("covered", 20));
    let covered = stage.renderer.resources.material(covered);
    let own = stage.renderer.resources.material(own.passing(5));
    let bed = stage.model("bed", floor(20.0), own);
    let instances = [thing(1, bed, at(0.0, 0.0, 0.0))];
    let passings = [TrackPassing {
        number: 5,
        ends: [
            Some(PassingEnd {
                point: DVec3::new(20.0, 0.0, 0.0),
                inward: DVec3::NEG_X,
                length: 20.0,
                mutual: false,
                neighbour: covered,
            }),
            None,
            None,
        ],
    }];
    let picture = stage.shoot(&Frame {
        camera: Camera::looking_at(DVec3::new(0.0, 30.0, -0.1), DVec3::ZERO),
        // without a sun all of the light is that which the occlusion holds back
        sky: sky::Sky {
            overcast: 1.0,
            ..noon()
        },
        instances: &instances,
        nature: NatureInput {
            passings: &passings,
            ..NatureInput::default()
        },
        ..Frame::default()
    });
    picture.save("nature passing surface");
    let (joint, inside) = (picture.average(10..16, 40..50), picture.average(126..134, 40..50));
    assert!(joint < 0.6 * inside, "{joint} {inside}");
}

/// Old ground: the blades take the colour of the texture they stand on, and there are none on a road.
#[test]
fn old_ground_grows_grass_of_its_own_colour() {
    let Some(mut stage) = Stage::new((320, 180), natural()) else {
        return;
    };
    let turf = scenes::materials(&mut stage)[0];
    let ground = stage.model("old ground", floor(64.0), turf);
    let instances = [thing(1, ground, at(0.0, 0.0, 0.0))];
    let corner = |x: f64, z: f64| DVec3::new(x, 0.0, z);
    let quad = |x0: f64, x1: f64, grass: Option<u16>, y: f64| {
        let [a, b, c, d] = [
            corner(x0, -64.0),
            corner(x0, 64.0),
            corner(x1, 64.0),
            corner(x1, -64.0),
        ]
        .map(|place| place + DVec3::Y * y);
        [[a, b, c], [a, c, d]].map(|points| ClassicTriangle { points, grass })
    };
    let triangles = [quad(-64.0, 64.0, Some(0), 0.0), quad(-10.0, -4.0, None, 0.05)].concat();
    let tiles: Vec<GroundTile> = ClassicSquare::near(DVec2::new(0.0, -12.0), 100.0)
        .into_iter()
        .filter_map(|square| {
            Some(GroundTile {
                id: square.id(),
                version: 1,
                corner: square.corner(),
                size: CLASSIC_SIDE,
                ground: Arc::new(square.ground(&triangles, &[])?),
            })
        })
        .collect();
    assert!(tiles.len() >= 4);
    let kinds = [GrassKind {
        ground: Some(turf),
        ..ClassicGrass::Green.kind()
    }];
    let frame = |tiles| Frame {
        camera: over_the_ground(),
        sky: noon(),
        instances: &instances,
        nature: NatureInput {
            tiles,
            kinds: &kinds,
            ..NatureInput::default()
        },
        ..Frame::default()
    };
    let grown = stage.shoot(&frame(&tiles));
    grown.save("nature old ground");
    let bare = stage.shoot(&frame(&[]));
    assert!(grown.changed(&bare, 12) > 10_000, "{}", grown.changed(&bare, 12));
    // near and far the field is about as bright as the texture
    for rows in [70..80, 90..120, 130..180] {
        let (a, b) = (grown.average(0..150, rows.clone()), bare.average(0..150, rows));
        assert!((a / b - 1.0).abs() < 0.3, "{a} and {b}");
    }
    // the road is in the east, on the right
    let road = |picture: &Picture| picture.average(262..282, 88..96);
    assert!(
        (road(&grown) - road(&bare)).abs() < 6.0,
        "{} {}",
        road(&grown),
        road(&bare)
    );
}

/// A card which takes no more textures than every card gets the same land.
#[test]
fn a_modest_card_draws_it_too() {
    let Ok(gpu) = Gpu::headless(&GpuOptions {
        modest: true,
        ..GpuOptions::default()
    }) else {
        return;
    };
    let Some(mut strong) = Stage::new((320, 180), natural()) else {
        return;
    };
    let mut modest = Stage {
        renderer: Renderer::new(&gpu, natural()),
        target: capture::Offscreen::new(&gpu, 320, 180),
        time: strong.time,
    };
    let kinds = [GrassKind::default()];
    let [a, b] = [&mut strong, &mut modest].map(|stage| {
        let tiles = meadow(stage, 1);
        stage.shoot(&Frame {
            camera: over_the_ground(),
            sky: noon(),
            nature: NatureInput {
                tiles: &tiles,
                kinds: &kinds,
                ..NatureInput::default()
            },
            ..Frame::default()
        })
    });
    assert!(green_ones(&b) > 320 * 180 / 3);
    assert!(a.changed(&b, 12) < 320 * 180 / 50, "{}", a.changed(&b, 12));
}

/// Without wind nothing sways, whatever the time.
#[test]
fn a_tree_stands_still_in_calm_air() {
    let Some(mut stage) = Stage::new((96, 96), plain_settings()) else {
        return;
    };
    let resources = &mut stage.renderer.resources;
    let texture = resources.texture("leaves", Role::Diffuse);
    // squares of leaves with holes between them
    let texels: Vec<u8> = (0..16 * 16)
        .flat_map(|index| {
            let there = (index % 16 / 2 + index / 16 / 2) % 2 == 0;
            [40, 150, 40, if there { 255 } else { 0 }]
        })
        .collect();
    resources.supply_texture(
        texture,
        PreparedTexture::of_rgba(16, 16, texels).expect("a texture"),
    );
    let material = resources.material(MaterialDesc {
        features: Features::LEAVES | Features::MATTE | Features::TWO_SIDED,
        opacity: Some(0.5),
        ..MaterialDesc::of_texture(texture)
    });
    let tree = stage.model("tree", plate(Vec2::splat(3.0)), material);
    let instances = [thing(1, tree, at(0.0, 0.0, 12.0))];
    let frame = Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    };
    let first = stage.shoot(&frame);
    let green = (0..96 * 96)
        .filter(|index| is_green(first.pixel(index % 96, index / 96)))
        .count();
    assert!((500..4000).contains(&green), "{green} pixels of leaves");
    for _ in 0..5 {
        stage.time += 3.7;
        let later = stage.shoot(&frame);
        // the grain of each picture is half a step to either side, and a card may be wrong by 0.6 of a step when it encodes a colour;
        // a leaf which moved would change its pixels from green to sky
        assert!(first.difference(&later) <= 2, "{}", first.difference(&later));
    }
    let pictures = stage.renderer.pictures().expect("frames were drawn");
    let motion = stage.layer(pictures.motion, 4);
    let moves = |bytes: &[u8; 2]| half_float(u16::from_le_bytes(*bytes)).abs() > 1e-5;
    assert!(!motion.as_chunks::<2>().0.iter().any(moves));
}
