// SPDX-License-Identifier: MPL-2.0
//! Physical materials (`mat_pbr*`) and the screens of cabs, by the numbers of the picture.

mod common;

use common::*;
use glam::{DMat4, DVec3, Vec2, Vec3, Vec4};
use rsz_model::{Material, Slot, TextureBinding};
use rsz_render::frame::{Instance, SubmodelState, Surrounding};
use rsz_render::material::{Features, MaterialDesc, Role};
use rsz_render::picture::WhiteBalance;
use rsz_render::*;

/// A material as a file has it: named textures, each of one colour, and parameters.
fn made(stage: &mut Stage, shader: &str, textures: &[(&str, [u8; 4])], params: &[(&str, f32)]) -> MaterialId {
    let desc = described(stage, shader, textures, params);
    assert!(desc.features.has(Features::PBR));
    stage.renderer.resources.material(desc)
}

/// What the file of a material of any shader comes to.
fn described(
    stage: &mut Stage,
    shader: &str,
    textures: &[(&str, [u8; 4])],
    params: &[(&str, f32)],
) -> MaterialDesc {
    let named = |name: &str| Slot::Named(name.to_owned());
    let file = Material {
        shader: Some(shader.to_owned()),
        textures: textures
            .iter()
            .map(|(slot, colour)| TextureBinding {
                slot: named(slot),
                names: vec![format!("{colour:?}")],
            })
            .collect(),
        params: params
            .iter()
            .map(|(name, value)| (named(name), Vec4::splat(*value)))
            .collect(),
        ..Material::default()
    };
    let resources = &mut stage.renderer.resources;
    let desc = MaterialDesc::from_file(&file, 0, |name, role| {
        let colour = textures
            .iter()
            .find(|(_, colour)| format!("{colour:?}") == name)
            .map(|(_, colour)| *colour)?;
        let texture = resources.texture(name, role);
        resources.supply_texture(texture, PreparedTexture::plain(colour));
        Some(texture)
    });
    desc.expect("a known shader")
}

/// The middle of a plate of a material which faces the south and the sun.
fn seen(stage: &mut Stage, material: MaterialId, sky: sky::Sky) -> [i32; 3] {
    let name = format!("plate {material:?}");
    let model = stage.model(&name, plate(Vec2::splat(3.0)), material);
    let instances = [thing(1, model, at(0.0, 0.0, 5.0))];
    let picture = stage.shoot(&Frame {
        camera: north(),
        sky,
        instances: &instances,
        ..Frame::default()
    });
    picture.middle()
}

const GREY: [u8; 4] = [128, 128, 128, 255];
const FLAT: [u8; 4] = [128, 128, 255, 255];

#[test]
fn a_physical_material_without_its_other_textures_is_rough_and_no_metal() {
    let Some(mut stage) = Stage::new((32, 32), plain_settings()) else {
        return;
    };
    let bare = made(&mut stage, "pbr", &[("diffuse", GREY)], &[]);
    let told = made(
        &mut stage,
        "pbr",
        &[
            ("diffuse", GREY),
            ("normalmap", FLAT),
            ("orm", [255, 255, 0, 255]),
            ("emissive", [0, 0, 0, 255]),
        ],
        &[],
    );
    let metal = made(
        &mut stage,
        "pbr",
        &[("diffuse", GREY), ("orm", [255, 255, 255, 255])],
        &[],
    );
    let [bare, told, metal] = [bare, told, metal].map(|material| seen(&mut stage, material, noon()));
    for channel in 0..3 {
        assert!((bare[channel] - told[channel]).abs() <= 2, "{bare:?} {told:?}");
    }
    assert_ne!(bare, metal);
}

#[test]
fn what_glows_is_seen_at_night_in_its_colours() {
    let Some(mut stage) = Stage::new((32, 32), plain_settings()) else {
        return;
    };
    let dark = made(&mut stage, "pbr", &[("diffuse", GREY)], &[]);
    let glow = [("diffuse", GREY), ("emissive", [188, 40, 10, 255])];
    let glowing = made(&mut stage, "pbr", &glow, &[]);
    let twice = made(&mut stage, "pbr", &glow, &[("emissive", 0.25)]);
    let [dark, glowing, weaker] = [dark, glowing, twice].map(|material| seen(&mut stage, material, night()));
    assert!(dark.iter().sum::<i32>() < 60, "{dark:?}");
    assert!(is_red(glowing), "{glowing:?}");
    // a picture of light has the numbers of a picture: 188 is a half, 40 is a fiftieth
    assert!(glowing[0] > 3 * glowing[1], "{glowing:?}");
    assert!(
        weaker[0] < glowing[0] - 30 && weaker[0] > dark[0] + 20,
        "{weaker:?} {glowing:?}"
    );
}

#[test]
fn the_kinds_with_more_do_what_their_numbers_say() {
    let Some(mut stage) = Stage::new((32, 32), plain_settings()) else {
        return;
    };
    let base = [("diffuse", [40, 40, 40, 255]), ("orm", [255, 255, 0, 255])];
    let plain = made(&mut stage, "pbr", &base, &[]);
    let varnished = made(&mut stage, "pbr_coat", &base, &[]);
    let bare = made(&mut stage, "pbr_coat", &base, &[("coat", 0.0)]);
    let none = made(
        &mut stage,
        "pbr_coat",
        &[base[0], base[1], ("coatmap", [0, 0, 0, 255])],
        &[],
    );
    let [plain, varnished, bare, none] =
        [plain, varnished, bare, none].map(|material| seen(&mut stage, material, noon()));
    let same = |a: [i32; 3], b: [i32; 3]| (0..3).all(|channel| (a[channel] - b[channel]).abs() <= 1);
    assert!(same(plain, bare), "varnish of nothing: {plain:?} {bare:?}");
    assert!(
        same(plain, none),
        "nor where the picture has none: {plain:?} {none:?}"
    );
    let sum = |colour: [i32; 3]| colour.iter().sum::<i32>();
    assert!(
        sum(varnished) > sum(plain) + 6,
        "varnish mirrors the sky on dark paint: {varnished:?} {plain:?}"
    );

    // a surface wholly sunk shifts its picture sideways when it is looked at from the side
    let resources = &mut stage.renderer.resources;
    let halves = resources.texture("halves", Role::Diffuse);
    let texels = (0..64 * 64)
        .flat_map(|index| {
            if index % 64 < 32 {
                [230, 30, 30, 255]
            } else {
                [30, 30, 230, 255]
            }
        })
        .collect();
    resources.supply_texture(halves, PreparedTexture::of_rgba(64, 64, texels).expect("it fits"));
    let edge = |stage: &mut Stage, height: [u8; 4], scale: f32| {
        let resources = &mut stage.renderer.resources;
        let map = resources.texture(&format!("height {height:?}"), Role::Detail);
        resources.supply_texture(map, PreparedTexture::plain(height));
        let normal = resources.texture("flat", Role::Normal);
        resources.supply_texture(normal, PreparedTexture::plain(FLAT));
        let material = resources.material(
            MaterialDesc {
                features: Features::PBR | Features::NORMAL | Features::PARALLAX,
                relief: Vec4::new(1.0, 1.0, scale, 0.0),
                ..MaterialDesc::default()
            }
            .with(Role::Diffuse, halves)
            .with(Role::Normal, normal)
            .with(Role::Detail, map),
        );
        let model = stage.model(&format!("board {height:?}"), plate(Vec2::splat(3.0)), material);
        let instances = [thing(1, model, at(0.0, 0.0, 5.0))];
        let camera = Camera::looking_at(DVec3::new(4.0, 0.0, 0.0), DVec3::new(0.0, 0.0, 5.0));
        let picture = stage.shoot(&Frame {
            camera,
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        });
        (0..32)
            .map(|x| is_red(picture.pixel(x, 16)))
            .collect::<Vec<bool>>()
    };
    let (high, low) = (
        edge(&mut stage, [255, 255, 255, 255], 0.35),
        edge(&mut stage, [0, 0, 0, 255], 0.35),
    );
    let moved = high.iter().zip(&low).filter(|(a, b)| a != b).count();
    assert!(moved >= 4, "{high:?} {low:?}");
}

#[test]
fn a_screen_keeps_its_colours_in_any_light_exposure_and_white() {
    let colours = [
        [200_u8, 60, 40, 255],
        [40, 170, 60, 255],
        [20, 20, 24, 255],
        [250, 250, 250, 255],
    ];
    for white in [WhiteBalance::NEUTRAL, WhiteBalance::WARM] {
        let mut settings = Settings {
            auto_exposure: true,
            bloom: true,
            ..plain_settings()
        };
        settings.picture.white = white;
        let Some(mut stage) = Stage::new((64, 64), settings) else {
            return;
        };
        for colour in colours {
            let canvas = stage.renderer.resources.canvas(16, 16);
            assert!(stage.renderer.resources.paint(canvas, &colour.repeat(256)));
            let black = stage.colour([5, 5, 5, 255]);
            let screen = stage.model("screen", plate(Vec2::splat(6.0)), black);
            let states = [SubmodelState {
                screen: Some(canvas),
                ..SubmodelState::default()
            }];
            let instances = [Instance {
                states: states.into(),
                ..thing(1, screen, at(0.0, 0.0, 5.0))
            }];
            for sky in [noon(), night()] {
                let frame = Frame {
                    camera: north(),
                    sky,
                    elapsed: 0.5,
                    instances: &instances,
                    ..Frame::default()
                };
                stage.shoot(&frame);
                for _ in 0..30 {
                    stage.draw(&frame);
                }
                let seen = stage.read().middle();
                for channel in 0..3 {
                    let wanted = i32::from(colour[channel]);
                    assert!(
                        (seen[channel] - wanted).abs() <= 6,
                        "{white:?}: {seen:?} for {colour:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn another_thread_paints_a_canvas() {
    let Some(mut stage) = Stage::new((64, 64), plain_settings()) else {
        return;
    };
    let canvas = stage.renderer.resources.canvas(64, 32);
    let brush = stage.renderer.resources.brush(canvas).expect("it is a canvas");
    assert_eq!(brush.size(), (64, 32));
    let black = stage.colour([5, 5, 5, 255]);
    // small in the picture, so that a smaller level of the canvas is seen
    let screen = stage.model("screen", plate(Vec2::splat(0.4)), black);
    let states = [SubmodelState {
        screen: Some(canvas),
        ..SubmodelState::default()
    }];
    let instances = [Instance {
        states: states.into(),
        ..thing(1, screen, at(0.0, 0.0, 5.0))
    }];
    let frame = Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    };
    stage.shoot(&frame);
    for colour in [[210_u8, 40, 40, 255], [40, 40, 210, 255]] {
        let own = brush.clone();
        let painted = std::thread::spawn(move || own.paint(&colour.repeat(64 * 32)));
        assert!(painted.join().expect("the thread ends"));
        stage.draw(&frame);
        stage.draw(&frame);
        let seen = stage.read().middle();
        let near = |channel: usize| (seen[channel] - i32::from(colour[channel])).abs() <= 8;
        assert!((0..3).all(near), "{seen:?} for {colour:?}");
    }
    assert!(!brush.paint(&[0; 16]), "too few texels");
    let texture = stage.renderer.resources.texture("no canvas", Role::Diffuse);
    assert!(stage.renderer.resources.brush(texture).is_none());
}

#[test]
fn letters_on_a_screen_far_away_keep_their_edges() {
    let Some(mut stage) = Stage::new((96, 96), plain_settings()) else {
        return;
    };
    // stripes two texels wide, where a pixel takes a bit more than one of them
    let canvas = stage.renderer.resources.canvas(128, 128);
    let texels: Vec<u8> = (0..128 * 128)
        .flat_map(|index| {
            let light = if index % 128 / 2 % 2 == 0 { 230 } else { 20 };
            [light, light, light, 255]
        })
        .collect();
    assert!(stage.renderer.resources.paint(canvas, &texels));
    let black = stage.colour([5, 5, 5, 255]);
    let half = 5.0 * 22.5_f32.to_radians().tan();
    let screen = stage.model("screen", plate(Vec2::splat(half)), black);
    let states = [SubmodelState {
        screen: Some(canvas),
        ..SubmodelState::default()
    }];
    let instances = [Instance {
        states: states.into(),
        ..thing(1, screen, at(0.0, 0.0, 5.0))
    }];
    let picture = stage.shoot(&Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    });
    let contrast: i32 = (8..88)
        .map(|x| (picture.brightness(x, 48) - picture.brightness(x - 1, 48)).abs())
        .sum::<i32>()
        / 80;
    println!("{contrast} from a pixel to the next");
    assert!(contrast > 150, "{contrast}");
}

#[test]
fn a_picture_off_its_middle_is_a_part_of_a_wider_one() {
    let Some(mut stage) = Stage::new((160, 160), plain_settings()) else {
        return;
    };
    let ground = stage.colour([120, 130, 110, 255]);
    let ground = stage.model("ground", floor(200.0), ground);
    let red = stage.plate(Vec2::new(0.7, 2.0), [220, 40, 40, 255]);
    let instances = [
        thing(1, ground, at(0.0, -2.0, 0.0)),
        thing(2, red, at(2.0, 0.0, 12.0)),
        thing(3, red, at(-3.0, 0.0, 9.0)),
    ];
    let mut shoot = |camera: Camera| {
        stage.shoot(&Frame {
            camera,
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        })
    };
    let wide = shoot(Camera {
        fov: 2.0 * 0.5_f32.atan(),
        ..north()
    });
    // the left upper quarter of it, twice as large
    let part = shoot(north().of_slopes(-0.5, 0.0, 0.0, 0.5));
    let mut off = 0;
    for y in 2..78 {
        for x in 2..78 {
            let (a, b) = (wide.pixel(x, y), part.pixel(2 * x + 1, 2 * y + 1));
            if (0..3).any(|channel| (a[channel] - b[channel]).abs() > 12) {
                off += 1;
            }
        }
    }
    assert!(off < 200, "{off} pixels differ");
}

/// Trees and fences of old sceneries are pieces of the ground, many in one, so the middle of a piece says nothing of what is before what.
#[test]
fn nothing_behind_a_thing_cut_out_of_its_texture_comes_over_it() {
    let Some(mut stage) = Stage::new((64, 64), plain_settings()) else {
        return;
    };
    let mut picture = |features: Features| {
        // one can see through the left half of the texture
        let mut cut = |name: &str, [r, g, b]: [u8; 3]| {
            let resources = &mut stage.renderer.resources;
            let texture = resources.texture(name, Role::Diffuse);
            let texels = (0..16 * 16).map(|texel| [r, g, b, if texel % 16 < 8 { 0 } else { 255 }]);
            let texels: Vec<u8> = texels.flatten().collect();
            resources.supply_texture(
                texture,
                PreparedTexture::of_rgba(16, 16, texels).expect("it fits"),
            );
            resources.material(MaterialDesc {
                features,
                ..MaterialDesc::of_texture(texture)
            })
        };
        let (red, blue) = (cut("red", [230, 20, 20]), cut("blue", [20, 20, 230]));
        // a tree 3 m away and another of the same piece 40 m away, high over the picture; the fence is 6 m away
        let mut trees = (Vec::new(), Vec::new());
        for (up, away) in [(0.0, 3.0), (60.0, 40.0)] {
            let (mut corners, indices) = plate(Vec2::splat(1.5));
            let moved = Vec3::new(0.0, up, away);
            corners.iter_mut().for_each(|corner| corner.position += moved);
            let first = trees.0.len() as u32;
            trees.0.extend(corners);
            trees.1.extend(indices.iter().map(|corner| first + corner));
        }
        let trees = stage.model(&format!("trees {features:?}"), trees, red);
        let fence = stage.model(&format!("fence {features:?}"), plate(Vec2::splat(4.0)), blue);
        let instances = [
            thing(1, trees, at(0.0, 0.0, 0.0)),
            thing(2, fence, at(0.0, 0.0, 6.0)),
        ];
        let shot = stage.shoot(&Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        });
        shot.pixel(44, 32)
    };
    let blended = picture(Features::default());
    assert!(is_blue(blended), "else this proves nothing: {blended:?}");
    let cut_out = picture(Features::CUT_OUT);
    assert!(is_red(cut_out), "{cut_out:?}");
}

/// The middle of the picture of a screen of a colour on a plate of a material, whose submodel shines so strongly.
fn screen_seen(stage: &mut Stage, colour: [u8; 4], emission: f32, sky: sky::Sky) -> [i32; 3] {
    let canvas = stage.renderer.resources.canvas(16, 16);
    assert!(stage.renderer.resources.paint(canvas, &colour.repeat(256)));
    let black = stage.colour([5, 5, 5, 255]);
    let screen = stage.model("screen", plate(Vec2::splat(6.0)), black);
    let states = [SubmodelState {
        screen: Some(canvas),
        emission: Some(emission),
        ..SubmodelState::default()
    }];
    let instances = [Instance {
        states: states.into(),
        ..thing(1, screen, at(0.0, 0.0, 5.0))
    }];
    let frame = Frame {
        camera: north(),
        sky,
        instances: &instances,
        ..Frame::default()
    };
    stage.shoot(&frame).middle()
}

#[test]
fn a_dimmed_screen_shows_its_picture_darker() {
    let Some(mut stage) = Stage::new((32, 32), plain_settings()) else {
        return;
    };
    for sky in [noon(), night()] {
        let seen = screen_seen(&mut stage, [200, 120, 60, 255], 0.5, sky);
        // half of the light of the picture, as a picture has it
        for (channel, wanted) in [146, 86, 41].into_iter().enumerate() {
            assert!((seen[channel] - wanted).abs() <= 6, "{seen:?}");
        }
    }
}

#[test]
fn a_screen_without_light_is_lit_as_all_else() {
    let Some(mut stage) = Stage::new((32, 32), plain_settings()) else {
        return;
    };
    let painted = [200, 120, 60, 255];
    let model = stage.plate(Vec2::splat(6.0), painted);
    for sky in [noon(), night()] {
        let instances = [thing(1, model, at(0.0, 0.0, 5.0))];
        let plain = stage.shoot(&Frame {
            camera: north(),
            sky,
            instances: &instances,
            ..Frame::default()
        });
        let (plain, seen) = (plain.middle(), screen_seen(&mut stage, painted, 0.0, sky));
        for channel in 0..3 {
            assert!((plain[channel] - seen[channel]).abs() <= 2, "{plain:?} {seen:?}");
        }
    }
}

#[test]
fn a_material_of_a_high_rank_casts_no_shadow() {
    let mut seen = Vec::new();
    for (rank, most) in [(None, 3), (Some(0), 3), (Some(3), 3), (Some(4), 3), (Some(3), 2)] {
        let settings = Settings {
            shadow_rank: most,
            ..plain_settings()
        };
        let Some(mut stage) = Stage::new((32, 32), settings) else {
            return;
        };
        let ground = stage.colour([128, 128, 128, 255]);
        let ground = stage.model("ground", floor(30.0), ground);
        let mut instances = vec![thing(1, ground, at(0.0, -2.0, 0.0))];
        if let Some(rank) = rank {
            let desc = described(&mut stage, "default_1", &[("diffuse", GREY)], &[]);
            let cover = stage.renderer.resources.material(MaterialDesc {
                shadow_rank: rank,
                ..desc
            });
            let cover = stage.model("cover", floor(12.0), cover);
            instances.push(thing(2, cover, at(0.0, 3.0, 0.0)));
        }
        let picture = stage.shoot(&Frame {
            camera: Camera::looking_at(DVec3::ZERO, DVec3::new(0.0, -2.0, 4.0)),
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        });
        seen.push(picture.middle().iter().sum::<i32>());
    }
    let [open, under, at_most, over, over_less] = seen[..] else {
        unreachable!("five pictures");
    };
    assert!(under < open - 60, "a cover shades the ground: {seen:?}");
    assert!((at_most - under).abs() <= 3, "{seen:?}");
    assert!((over - open).abs() <= 3, "{seen:?}");
    assert!((over_less - open).abs() <= 3, "{seen:?}");
}

#[test]
fn the_picture_of_the_gloss_of_water_counts() {
    for lakes in [false, true] {
        let mut settings = plain_settings();
        if lakes {
            settings.ground = rsz_render::ground::GroundSettings::of(Quality::High);
        }
        let Some(mut stage) = Stage::new((32, 32), settings) else {
            return;
        };
        let mut water = |gloss: [u8; 4]| {
            let textures = [
                ("normalmap", FLAT),
                ("dudvmap", GREY),
                ("diffuse", [60, 90, 110, 255]),
                ("specgloss", gloss),
            ];
            let desc = described(&mut stage, "water_specgloss", &textures, &[("glossiness", 200.0)]);
            let material = stage.renderer.resources.material(desc);
            let (water, bed) = (
                stage.model("lake", floor(30.0), material),
                stage.colour([20, 20, 20, 255]),
            );
            let bed = stage.model("bed", floor(30.0), bed);
            let instances = [
                thing(1, water, at(0.0, -2.0, 0.0)),
                thing(2, bed, at(0.0, -4.0, 0.0)),
            ];
            let frame = Frame {
                camera: Camera::looking_at(DVec3::ZERO, DVec3::new(0.0, -2.0, 4.0)),
                sky: noon(),
                instances: &instances,
                ..Frame::default()
            };
            stage.shoot(&frame).middle()
        };
        let (dull, bright) = (water([0, 0, 0, 255]), water([255, 255, 0, 255]));
        let apart: i32 = (0..3)
            .map(|channel| (dull[channel] - bright[channel]).abs())
            .sum();
        // without it the two are the same; looked down on at such an angle, water reflects little
        assert!(apart > 10, "lakes {lakes}: {dull:?} {bright:?}");
    }
}

/// The middle of a plate with the sun before or behind it.
fn in_the_sun(stage: &mut Stage, material: MaterialId, sunny: bool, place: Surrounding) -> i32 {
    let model = stage.model(&format!("side {material:?}"), plate(Vec2::splat(3.0)), material);
    let (camera, transform) = if sunny {
        (north(), at(0.0, 0.0, 5.0))
    } else {
        let back = DMat4::from_rotation_y(std::f64::consts::PI);
        (
            Camera::looking_at(DVec3::ZERO, DVec3::NEG_Z),
            at(0.0, 0.0, -5.0) * back,
        )
    };
    let instances = [Instance {
        place,
        ..thing(1, model, transform)
    }];
    let picture = stage.shoot(&Frame {
        camera,
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    });
    picture.middle().iter().sum()
}

#[test]
fn the_sun_raises_the_light_on_a_sunless_surface_as_much_as_its_shadow_would_take() {
    let Some(mut stage) = Stage::new((32, 32), plain_settings()) else {
        return;
    };
    let mut of = |grey: u8| {
        let textures = [("diffuse", [grey, grey, grey, 255]), ("normalmap", FLAT)];
        let desc = described(&mut stage, "sunlessnormalmap", &textures, &[]);
        stage.renderer.resources.material(desc)
    };
    // a tenth, and a little over twice as much
    let (dark, light) = (of(89), of(127));
    let lit = in_the_sun(&mut stage, dark, true, Surrounding::Open);
    let twice = in_the_sun(&mut stage, light, false, Surrounding::Open);
    assert!(lit > twice, "{lit} {twice}");
}

#[test]
fn the_sun_comes_in_through_windows_only_inside() {
    let Some(mut stage) = Stage::new((32, 32), plain_settings()) else {
        return;
    };
    let textures = [("diffuse", GREY), ("normalmap", FLAT)];
    let desc = described(&mut stage, "sunlessnormalmap", &textures, &[]);
    let material = stage.renderer.resources.material(desc);
    let inside = in_the_sun(&mut stage, material, false, Surrounding::Inside);
    let open = in_the_sun(&mut stage, material, false, Surrounding::Open);
    assert!(inside > open + 20, "{inside} {open}");
}

#[test]
fn a_hollow_keeps_the_sky_off_its_varnish() {
    let Some(mut stage) = Stage::new((32, 32), plain_settings()) else {
        return;
    };
    let mut of = |hollow: u8, coat: f32| {
        let textures = [("diffuse", [10, 10, 10, 255]), ("orm", [hollow, 255, 0, 255])];
        let material = made(&mut stage, "pbr_coat", &textures, &[("coat", coat)]);
        seen(&mut stage, material, noon()).iter().sum::<i32>()
    };
    let (open, hollow, bare) = (of(255, 1.0), of(0, 1.0), of(0, 0.0));
    assert!(open > hollow + 10, "{open} {hollow}");
    assert!((hollow - bare).abs() <= 6, "{hollow} {bare}");
}

#[test]
fn plants_are_not_all_of_one_green() {
    for (shader, on, varies) in [
        ("sunlessnormalmap", true, true),
        ("shadowlessnormalmap", true, true),
        ("sunlessnormalmap", false, false),
        ("normalmap", true, false),
    ] {
        let mut settings = plain_settings();
        settings.nature.plant_shade = on;
        let Some(mut stage) = Stage::new((64, 64), settings) else {
            return;
        };
        let textures = [("diffuse", [70, 110, 40, 255]), ("normalmap", FLAT)];
        let desc = described(&mut stage, shader, &textures, &[("reflection", 0.0)]);
        let material = stage.renderer.resources.material(desc);
        let model = stage.model("plants", plate(Vec2::splat(20.0)), material);
        let instances = [thing(1, model, at(0.0, 0.0, 20.0))];
        let picture = stage.shoot(&Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        });
        let row: Vec<i32> = (4..60).map(|x| picture.brightness(x, 32)).collect();
        let apart = row.iter().max().unwrap_or(&0) - row.iter().min().unwrap_or(&0);
        assert_eq!(apart > 15, varies, "{shader} {on}: {apart}");
    }
}

#[test]
fn things_of_one_material_have_looks_of_their_own() {
    let Some(mut stage) = Stage::new((32, 32), plain_settings()) else {
        return;
    };
    let looks = [[200, 30, 30, 255], [30, 160, 30, 255], [30, 30, 220, 255]].map(|own| stage.colour(own));
    stage.renderer.resources.vary(looks[0], looks.to_vec());
    let model = stage.model("box", plate(Vec2::splat(3.0)), looks[0]);
    for (variant, is) in [
        (0, is_red as fn([i32; 3]) -> bool),
        (1, is_green),
        (2, is_blue),
        (4, is_green),
        (u32::MAX, is_red),
    ] {
        let instances = [Instance {
            variant,
            ..thing(1, model, at(0.0, 0.0, 5.0))
        }];
        let picture = stage.shoot(&Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        });
        assert!(is(picture.middle()), "{variant}: {:?}", picture.middle());
    }
}
