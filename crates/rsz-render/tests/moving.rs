// SPDX-License-Identifier: MPL-2.0
//! Things whose corners move along a path kept in textures.

mod common;

use common::*;
use glam::{DMat4, DVec3, Vec2, Vec3, Vec4};
use rsz_model::{Geometry, Kind, Model, Submodel, Surface, Vertex};
use rsz_render::material::{Features, MaterialDesc, ModelMaterials, Role};
use rsz_render::mesh::PrepareOptions;
use rsz_render::*;
use rsz_texture::{ColorSpace, Texture};

const CORNERS: [[f32; 2]; 6] = [
    [1.0, -1.0],
    [-1.0, -1.0],
    [-1.0, 1.0],
    [1.0, -1.0],
    [-1.0, 1.0],
    [1.0, 1.0],
];
const WIDTH: usize = 8;

/// The three textures of a square which is at each of `places` in turn, metres along x.
fn path(places: &[f32], rate: f32, clips: u8, upside_down: bool) -> [Vec<u8>; 3] {
    let rows = places.len() + 2;
    let mut textures = [(); 3].map(|()| vec![0_u8; WIDTH * rows * 4]);
    let bytes = |value: f32| (value.round() as u16).to_be_bytes();
    let (lower, extent) = (Vec3::new(-10.0, -1.0, 0.0), Vec3::new(20.0, 2.0, 0.0));
    let mut header = Vec::from(*b"VAT\x01");
    for value in lower.to_array().map(|value| value * 1000.0 + 32768.0) {
        header.extend(bytes(value));
    }
    for value in extent.to_array().map(|value| value * 1000.0) {
        header.extend(bytes(value));
    }
    for value in [CORNERS.len() as f32, places.len() as f32, 1.0, rate * 100.0] {
        header.extend(bytes(value));
    }
    header.extend([0, clips, 0, 0]);
    let last = (rows - 1) * WIDTH * 4;
    textures[0][..header.len()].copy_from_slice(&header);
    header[3] = 2;
    textures[0][last..last + header.len()].copy_from_slice(&header);
    for (picture, place) in places.iter().enumerate() {
        for (corner, [x, y]) in CORNERS.iter().enumerate() {
            let texel = ((picture + 1) * WIDTH + corner) * 4;
            let share = (Vec3::new(x + place, *y, 0.0) - lower) / extent.max(Vec3::splat(1e-3));
            for axis in 0..3 {
                let [high, low] = bytes(share[axis] * 65535.0);
                textures[0][texel + axis] = high;
                textures[1][texel + axis] = low;
            }
            textures[2][texel..texel + 3].copy_from_slice(&[128, 128, 0]);
        }
    }
    if upside_down {
        textures = textures.map(|texels| {
            texels
                .as_chunks::<{ WIDTH * 4 }>()
                .0
                .iter()
                .rev()
                .flatten()
                .copied()
                .collect()
        });
    }
    textures
}

/// A red square which moves so.
fn square(stage: &mut Stage, name: &str, textures: [Vec<u8>; 3], random: f32) -> ModelId {
    let resources = &mut stage.renderer.resources;
    let diffuse = resources.texture("moving red", Role::Diffuse);
    resources.supply_texture(diffuse, PreparedTexture::plain([200, 20, 20, 255]));
    let mut desc = MaterialDesc::of_texture(diffuse);
    desc.features = Features::VERTEX_ANIMATION;
    desc.special = Vec4::new(1.0, random, 0.0, 0.0);
    for (role, texels) in [Role::Normal, Role::Gloss, Role::Detail]
        .into_iter()
        .zip(textures)
    {
        let texture = resources.texture(&format!("{name}{role:?}:r"), role);
        let rows = (texels.len() / WIDTH / 4) as u32;
        let source = Texture::from_rgba8(WIDTH as u32, rows, texels, ColorSpace::Linear).expect("a texture");
        let compressed = resources.compressed();
        resources.supply_texture(
            texture,
            PreparedTexture::new(source, compressed, ColorSpace::Linear).expect("flat"),
        );
        desc = desc.with(role, texture);
    }
    let material = resources.material(desc);
    let corners = CORNERS.map(|[x, y]| Vertex {
        position: Vec3::new(x, y, 0.0),
        normal: Vec3::NEG_Z,
        uv: Vec2::ZERO,
        tangent: Vec4::new(1.0, 0.0, 0.0, 1.0),
    });
    let numbers = (0..CORNERS.len())
        .map(|number| Vec4::new(number as f32, 0.0, 0.0, 0.0))
        .collect();
    let geometry = Geometry::new(corners.to_vec(), None).and_then(|square| square.with_user_data(numbers));
    let mut submodel = Submodel::new("square", Kind::Mesh(geometry.expect("a square")));
    submodel.surface = Surface::Material("moving".into());
    let mut model = Model::default();
    model.add(None, submodel);
    let materials = ModelMaterials {
        named: [("moving".to_owned(), material)].into(),
        ..ModelMaterials::default()
    };
    stage.supply(
        name,
        PreparedModel::new(&model, &materials, &PrepareOptions::default()),
    )
}

/// Whether the square is west of the middle, in it, or east of it, when it is 10 m away and 3 m aside.
fn seen(picture: &Picture) -> [bool; 3] {
    [64 - 46, 64, 64 + 46].map(|x| is_red(picture.pixel(x, 64)))
}

#[test]
fn textures_move_the_corners() {
    let Some(mut stage) = Stage::new((128, 128), plain_settings()) else {
        return;
    };
    for upside_down in [false, true] {
        let textures = path(&[3.0, 0.0, -3.0], 0.01, 1, upside_down);
        let model = square(&mut stage, &format!("path {upside_down}"), textures, 0.0);
        let instances = [thing(1, model, at(0.0, 0.0, 10.0))];
        let mut at_time = |time| {
            stage.time = time;
            seen(&stage.shoot(&Frame {
                camera: north(),
                sky: noon(),
                instances: &instances,
                ..Frame::default()
            }))
        };
        assert_eq!(at_time(0.0), [true, false, false]);
        assert_eq!(at_time(100.0), [false, true, false]);
        assert_eq!(at_time(200.0), [false, false, true]);
        assert_eq!(
            at_time(300.0),
            [true, false, false],
            "and again from the beginning"
        );
    }
}

#[test]
fn textures_which_do_not_fit_leave_the_corners_at_rest() {
    let Some(mut stage) = Stage::new((128, 128), plain_settings()) else {
        return;
    };
    let mut textures = path(&[3.0, 3.0], 1.0, 1, false);
    textures[0][0] = b'X';
    let mut short = path(&[3.0, 3.0], 1.0, 1, false);
    short[1].truncate(WIDTH * 4);
    for (name, textures) in [("no header", textures), ("sizes", short)] {
        let model = square(&mut stage, name, textures, 0.0);
        let instances = [thing(1, model, at(0.0, 0.0, 10.0))];
        let picture = stage.shoot(&Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        });
        assert_eq!(seen(&picture), [false, true, false], "{name}");
    }
}

#[test]
fn the_movement_is_known_to_the_upscaler() {
    let settings = Settings {
        anti_aliasing: AntiAliasing::Temporal,
        ..plain_settings()
    };
    let Some(mut stage) = Stage::new((128, 128), settings) else {
        return;
    };
    let model = square(&mut stage, "motion", path(&[3.0, -3.0], 1.0, 1, false), 0.0);
    let instances = [thing(1, model, at(0.0, 0.0, 10.0))];
    let frame = Frame {
        camera: north(),
        sky: noon(),
        elapsed: 1.0 / 60.0,
        instances: &instances,
        ..Frame::default()
    };
    stage.time = 0.5 - 3.0 / 60.0;
    let picture = stage.shoot(&frame);
    assert!(is_red(picture.middle()));
    // 6 m in a second, and 8.28 m of the plane it is in are seen
    let moved = stage.motion(64, 64);
    assert!(
        (moved.x.abs() - 0.1 / 8.284).abs() < 2e-4 && moved.y.abs() < 1e-4,
        "{moved}"
    );
}

#[test]
fn the_shadow_moves_too() {
    let Some(mut stage) = Stage::new((128, 128), plain_settings()) else {
        return;
    };
    let model = square(&mut stage, "shadow", path(&[3.0, 3.0], 1.0, 1, false), 0.0);
    let grey = stage.colour([150, 150, 150, 255]);
    let ground = stage.model("ground", floor(30.0), grey);
    // from behind, where the square itself is not seen; there west is on the right
    let camera = Camera::looking_at(DVec3::new(0.0, 14.0, 12.0), DVec3::new(0.0, 0.0, 2.0));
    let mut shoot = |shadows| {
        let instances = [
            thing(1, ground, DMat4::IDENTITY),
            rsz_render::frame::Instance {
                shadows,
                ..thing(2, model, at(0.0, 2.0, 0.0))
            },
        ];
        stage.shoot(&Frame {
            camera,
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        })
    };
    let (with, without) = (shoot(true), shoot(false));
    let darker = |x: usize, y: usize| with.brightness(x, y) + 60 < without.brightness(x, y);
    let count = |columns: std::ops::Range<usize>| {
        columns
            .flat_map(|x| (0..128).map(move |y| (x, y)))
            .filter(|&(x, y)| darker(x, y))
            .count()
    };
    assert!(
        count(64..128) > 60,
        "{} pixels in the shadow of where it is",
        count(64..128)
    );
    assert_eq!(count(0..64), 0, "and none where it is not");
}

#[test]
fn each_goes_by_its_own_place_or_by_its_turn() {
    let Some(mut stage) = Stage::new((128, 128), plain_settings()) else {
        return;
    };
    // two clips of one picture each: west and east
    let textures = path(&[3.0, -3.0], 1.0, 2, false);
    let random = square(&mut stage, "random", textures.clone(), 1.0);
    let mut sides = [0, 0];
    for step in 0..16_u32 {
        // the camera goes with it, so only its place in the world makes a difference
        let place = DVec3::new(f64::from(step) * 7.0, 0.0, 10.0);
        let camera = Camera::looking_at(place - DVec3::Z * 10.0, place);
        let instances = [thing(u64::from(step), random, DMat4::from_translation(place))];
        let [west, _, east] = seen(&stage.shoot(&Frame {
            camera,
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        }));
        assert_ne!(west, east);
        sides[usize::from(east)] += 1;
    }
    assert!(sides[0] >= 3 && sides[1] >= 3, "{sides:?}");

    let picked = square(&mut stage, "picked", textures, -1.0);
    for (clip, expected) in [(0_u32, [true, false, false]), (1, [false, false, true])] {
        // a tenth of a degree holds both clips
        let turn = (f64::from(clip) + 0.5) / 2.0 / 10.0;
        let place = at(0.0, 0.0, 10.0) * DMat4::from_rotation_y(turn.to_radians());
        let instances = [thing(100 + u64::from(clip), picked, place)];
        let picture = stage.shoot(&Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        });
        assert_eq!(seen(&picture), expected, "clip {clip}");
    }
}
