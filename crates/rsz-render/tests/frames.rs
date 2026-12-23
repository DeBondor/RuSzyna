// SPDX-License-Identifier: MPL-2.0
//! What happens from frame to frame and around the scene: movement, history, memory, screens, text, people.

mod common;

use std::sync::Arc;

use common::*;
use glam::{DMat4, DVec3, Vec2, Vec3, Vec4};
use rsz_render::avatar::{Avatar, Motion, Outfit};
use rsz_render::capture::read_texture;
use rsz_render::frame::{Instance, SubmodelState, Wire};
use rsz_render::material::{MaterialDesc, Role};
use rsz_render::overlay::{Align, Rect};
use rsz_render::*;

const WHITE: [u8; 4] = [230, 230, 230, 255];

#[test]
fn every_pixel_knows_where_it_was() {
    let Some(mut stage) = Stage::new((64, 64), plain_settings()) else {
        return;
    };
    let near = stage.plate(Vec2::splat(2.0), WHITE);
    let far = stage.plate(Vec2::splat(400.0), WHITE);
    // far from the origin, where the difference would be lost in f32
    let origin = DVec3::new(80_000.0, 0.0, 60_000.0);
    let place = |x: f64, z: f64| DMat4::from_translation(origin + DVec3::new(x, 0.0, z));
    let camera = |x: f64| Camera::looking_at(origin + DVec3::X * x, origin + DVec3::new(x, 0.0, 1.0));
    let draw = |stage: &mut Stage, eye: f64, near_at: f64, cut: bool| {
        let instances = [
            thing(1, near, place(near_at, 10.0)),
            thing(2, far, place(0.0, 500.0)),
        ];
        stage.draw(&Frame {
            camera: camera(eye),
            sky: noon(),
            instances: &instances,
            cut,
            ..Frame::default()
        });
    };
    // half of the picture is as wide as this at 1 m
    let half = (45_f32.to_radians() * 0.5).tan();
    draw(&mut stage, 0.0, 0.0, true);
    draw(&mut stage, 0.0, 0.0, false);
    assert_eq!(stage.motion(32, 32), Vec2::ZERO);

    // the plate goes 1 m to the west, which is to the left: it was more to the right
    draw(&mut stage, 0.0, 1.0, false);
    let expected = 1.0 / (10.0 * half) * 0.5;
    assert!(
        (stage.motion(32, 32) - Vec2::new(expected, 0.0)).length() < 1e-3,
        "{}",
        stage.motion(32, 32)
    );
    assert_eq!(stage.motion(62, 32), Vec2::ZERO, "the plate behind stands");

    // the camera follows it: the plate stands in the picture and what is behind moves
    draw(&mut stage, 1.0, 2.0, false);
    assert!(stage.motion(32, 32).length() < 1e-4, "{}", stage.motion(32, 32));
    let behind = -1.0 / (500.0 * half) * 0.5;
    assert!(
        (stage.motion(62, 32) - Vec2::new(behind, 0.0)).length() < 1e-4,
        "{}",
        stage.motion(62, 32)
    );

    // after a cut nothing has moved
    draw(&mut stage, 30.0, 31.0, true);
    assert_eq!(stage.motion(32, 32), Vec2::ZERO);
}

#[test]
fn the_movement_of_submodels_and_limbs_is_known() {
    let Some(mut stage) = Stage::new((64, 64), plain_settings()) else {
        return;
    };
    let plate = stage.plate(Vec2::splat(2.0), WHITE);
    let pose = |x: f32| Some(Arc::from([glam::Mat4::from_translation(Vec3::X * x)]));
    for x in [0.0, 0.0, 0.5] {
        let instance = Instance {
            pose: pose(x),
            ..thing(1, plate, at(0.0, 0.0, 10.0))
        };
        stage.draw(&Frame {
            camera: north(),
            sky: noon(),
            instances: &[instance],
            ..Frame::default()
        });
    }
    // a mesh made in code is fixed to its model, so the pose of its joint doesn't move it
    assert_eq!(stage.motion(32, 32), Vec2::ZERO);

    let person = |wave: f32, time: f32| Avatar {
        motion: Motion {
            wave,
            ..Motion::default()
        },
        time,
        ..Avatar::new(
            5,
            at(0.0, -1.0, 3.0) * DMat4::from_rotation_y(std::f64::consts::PI),
        )
    };
    for time in [0.0, 0.1, 0.2] {
        let avatars = [person(1.0, time)];
        stage.draw(&Frame {
            camera: north(),
            sky: noon(),
            avatars: &avatars,
            cut: time == 0.0,
            ..Frame::default()
        });
    }
    let moving = (0..64 * 64)
        .filter(|index| stage_motion_at(&stage, *index).length() > 0.002)
        .count();
    assert!((5..600).contains(&moving), "{moving} pixels of the hand move");
}

fn stage_motion_at(stage: &Stage, index: usize) -> Vec2 {
    thread_local! {
        static LAST: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    LAST.with_borrow_mut(|bytes| {
        if index == 0 {
            let pictures = stage.renderer.pictures().expect("a frame was drawn");
            *bytes = stage.layer(pictures.motion, 4);
        }
        let half = |offset: usize| {
            half_float(u16::from_le_bytes([
                bytes[index * 4 + offset],
                bytes[index * 4 + offset + 1],
            ]))
        };
        Vec2::new(half(0), half(2))
    })
}

/// A plate on its corner and a wire, drawn often.
fn stairs(settings: Settings) -> Option<Picture> {
    let mut stage = Stage::new((96, 96), settings)?;
    let white = stage.plate(Vec2::splat(2.0), WHITE);
    let black = stage.plate(Vec2::splat(60.0), [10, 10, 10, 255]);
    let turned = at(0.0, 0.0, 10.0) * DMat4::from_rotation_z(0.2);
    let instances = [thing(1, white, turned), thing(2, black, at(0.0, 0.0, 30.0))];
    let frame = Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    };
    stage.draw(&Frame { cut: true, ..frame });
    for _ in 0..40 {
        stage.draw(&frame);
    }
    Some(stage.read())
}

/// Pixels which are neither of the plate nor of what is behind it.
fn between(picture: &Picture) -> usize {
    let (white, black) = (picture.middle()[1], picture.pixel(4, 48)[1]);
    let count = |level: &i32| (black + 12..white - 12).contains(level);
    (0..picture.width * picture.height)
        .map(|index| picture.pixel(index % picture.width, index / picture.width)[1])
        .filter(count)
        .count()
}

#[test]
fn edges_are_smooth() {
    let Some(rough) = stairs(plain_settings()) else {
        return;
    };
    assert!(between(&rough) < 5, "{} pixels between", between(&rough));
    let samples = stairs(Settings {
        anti_aliasing: AntiAliasing::Samples(4),
        ..plain_settings()
    })
    .expect("a card");
    assert!(between(&samples) > 60, "{} pixels between", between(&samples));
    for (scale, name) in [(1.0, "temporal"), (0.6, "temporal-small")] {
        let settings = Settings {
            anti_aliasing: AntiAliasing::Temporal,
            render_scale: scale,
            ..plain_settings()
        };
        let temporal = stairs(settings).expect("a card");
        temporal.save(name);
        assert!(
            between(&temporal) > 60,
            "{name}: {} pixels between",
            between(&temporal)
        );
        // the plate stays where it is and doesn't grow, whatever the offset of each frame
        let light = |picture: &Picture| picture.average(0..96, 0..96);
        assert!(
            (light(&temporal) / light(&samples) - 1.0).abs() < 0.02,
            "{} {}",
            light(&temporal),
            light(&samples)
        );
    }
}

#[test]
fn a_smaller_scene_fills_the_whole_target() {
    let Some(small) = stairs(Settings {
        render_scale: 0.5,
        ..plain_settings()
    }) else {
        return;
    };
    let whole = stairs(plain_settings()).expect("a card");
    assert!(
        small.changed(&whole, 40) < 96 * 96 / 20,
        "{} pixels",
        small.changed(&whole, 40)
    );
}

#[test]
fn loading_keeps_to_the_budget() {
    let settings = Settings {
        upload_bytes: 300_000,
        ..plain_settings()
    };
    let Some(mut stage) = Stage::new((64, 64), settings) else {
        return;
    };
    let side = 1024_u32;
    let texels: Vec<u8> = (0..side * side).flat_map(|_| [220, 20, 20, 255]).collect();
    let name = "large.dds";
    let texture = stage.renderer.resources.texture(name, Role::Diffuse);
    let material = stage
        .renderer
        .resources
        .material(MaterialDesc::of_texture(texture));
    let model = stage.model("large", plate(Vec2::splat(9.0)), material);
    let instances = [thing(1, model, at(0.0, 0.0, 10.0))];
    let frame = Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    };
    // the renderer asks for what it sees, once
    stage.draw(&frame);
    stage.draw(&frame);
    let requests = stage.renderer.resources.take_requests();
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(
        (&*requests[0].name, requests[0].wanted),
        (name, Wanted::Texture(texture, rsz_texture::ColorSpace::Srgb))
    );
    assert!((0.0..=10.0).contains(&requests[0].distance));
    assert!(stage.renderer.resources.take_requests().is_empty());

    let prepared = PreparedTexture::of_rgba(side, side, texels).expect("a texture");
    stage.renderer.resources.supply_texture(texture, prepared);
    let (mut frames, mut sent, mut first_red) = (0, 0, None);
    loop {
        let stats = stage.draw(&frame);
        assert!(stats.uploaded <= 310_000, "{} bytes in a frame", stats.uploaded);
        sent += stats.uploaded;
        frames += 1;
        if first_red.is_none() && is_red(stage.read().middle()) {
            first_red = Some(frames);
        }
        if !stage.renderer.resources.holdings().busy {
            break;
        }
        assert!(frames < 100, "it never ends");
    }
    let bytes = u64::from(side * side) * 4;
    assert!((bytes..bytes * 3 / 2).contains(&sent), "{sent} bytes");
    assert!(frames >= 10, "{frames} frames");
    assert!(
        first_red.is_some_and(|first| first < frames),
        "the small levels are seen before the large one"
    );
}

#[test]
fn what_nobody_sees_makes_room() {
    // room for three of the textures
    let settings = Settings {
        memory_budget: 4_200_000,
        ..plain_settings()
    };
    let Some(mut stage) = Stage::new((32, 32), settings) else {
        return;
    };
    let side = 512_u32;
    let supply = |stage: &mut Stage, id: TextureId| {
        let texels = (0..side * side).flat_map(|_| [30, 200, 30, 255]).collect();
        let texture = PreparedTexture::of_rgba(side, side, texels).expect("a texture");
        stage.renderer.resources.supply_texture(id, texture);
    };
    let make = |stage: &mut Stage, index: usize| {
        let texture = stage
            .renderer
            .resources
            .texture(&format!("texture {index}"), Role::Diffuse);
        let material = stage
            .renderer
            .resources
            .material(MaterialDesc::of_texture(texture));
        stage.model(&format!("model {index}"), plate(Vec2::splat(9.0)), material)
    };
    let models: Vec<ModelId> = (0..6).map(|index| make(&mut stage, index)).collect();
    let mut asked = 0;
    let mut see = |stage: &mut Stage, model: ModelId| {
        let instances = [thing(1, model, at(0.0, 0.0, 10.0))];
        for _ in 0..120 {
            stage.draw(&Frame {
                camera: north(),
                sky: noon(),
                instances: &instances,
                ..Frame::default()
            });
            for request in stage.renderer.resources.take_requests() {
                match request.wanted {
                    Wanted::Texture(id, _) => {
                        asked += 1;
                        supply(stage, id);
                    }
                    // models are sent away too
                    Wanted::Model(id) => {
                        assert_eq!(make(stage, id.index()), id);
                    }
                }
            }
        }
        assert!(is_green(stage.read().middle()), "{:?}", stage.read().middle());
        let holdings = stage.renderer.resources.holdings();
        assert!(
            holdings.texture_bytes + holdings.model_bytes <= 4_200_000,
            "{holdings:?}"
        );
    };
    for &model in &models {
        see(&mut stage, model);
    }
    assert!(
        stage.renderer.resources.holdings().evicted >= 3,
        "{:?}",
        stage.renderer.resources.holdings()
    );
    // the first one went long ago: it is asked for and seen again
    see(&mut stage, models[0]);
    assert_eq!(asked, 7);
}

#[test]
fn missing_things_leave_the_rest_alone() {
    let Some(mut stage) = Stage::new((32, 32), plain_settings()) else {
        return;
    };
    let texture = stage.renderer.resources.texture("nowhere", Role::Diffuse);
    let material = stage
        .renderer
        .resources
        .material(MaterialDesc::of_texture(texture));
    let plate_id = stage.model("plate", plate(Vec2::splat(9.0)), material);
    let lost = stage.renderer.resources.model("lost");
    let mut instances = vec![
        thing(1, plate_id, at(0.0, 0.0, 10.0)),
        thing(2, lost, at(0.0, 0.0, 5.0)),
    ];
    // numbers nobody should give
    instances.push(thing(3, plate_id, DMat4::from_scale(DVec3::splat(f64::NAN))));
    instances.push(thing(4, plate_id, DMat4::ZERO));
    let wires = [Wire {
        to: DVec3::splat(f64::INFINITY),
        ..Wire::default()
    }];
    let lamps = [frame::Lamp {
        range: f32::NAN,
        ..frame::Lamp::default()
    }];
    let avatars = [Avatar {
        motion: Motion {
            phase: f32::NAN,
            ..Motion::default()
        },
        ..Avatar::new(1, at(0.0, 0.0, f64::NAN))
    }];
    let frame = Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        wires: &wires,
        lamps: &lamps,
        avatars: &avatars,
        ..Frame::default()
    };
    stage.draw(&frame);
    for request in stage.renderer.resources.take_requests() {
        match request.wanted {
            Wanted::Texture(id, _) => stage.renderer.resources.texture_missing(id),
            Wanted::Model(id) => stage.renderer.resources.model_missing(id),
        }
    }
    let picture = stage.shoot(&frame);
    let sky = stage.shoot(&Frame {
        instances: &[],
        wires: &[],
        lamps: &[],
        avatars: &[],
        ..frame
    });
    assert!(
        picture.changed(&sky, 8) > 500,
        "the plate is drawn, without its texture"
    );
    let wrong = Camera {
        position: DVec3::NAN,
        fov: f32::NAN,
        near: -1.0,
        rotation: glam::DQuat::NAN,
    };
    stage.draw(&Frame {
        camera: wrong,
        elapsed: f32::NAN,
        exposure: f32::NAN,
        ..frame
    });
    // and nothing of it stays
    let after = stage.shoot(&frame);
    assert!(
        after.changed(&picture, 6) < 10,
        "{} pixels",
        after.changed(&picture, 6)
    );
}

#[test]
fn a_screen_shows_what_was_drawn_on_it() {
    for (sky, exposure) in [(noon(), 0.0), (night(), 0.0), (noon(), -2.0)] {
        let settings = Settings {
            auto_exposure: true,
            bloom: true,
            ..plain_settings()
        };
        let Some(mut stage) = Stage::new((64, 64), settings) else {
            return;
        };
        let canvas = stage.renderer.resources.canvas(64, 64);
        let mut overlay = Overlay::new();
        overlay.background(Vec4::new(0.0, 0.0, 0.0, 1.0));
        overlay.rect(
            Rect::new(0.0, 0.0, 32.0, 32.0),
            0.0,
            Vec4::new(0.8, 0.1, 0.1, 1.0),
        );
        overlay.rect(
            Rect::new(32.0, 32.0, 32.0, 32.0),
            0.0,
            Vec4::new(0.1, 0.2, 0.7, 1.0),
        );
        stage.renderer.draw_canvas(canvas, &overlay);
        let screen = stage.plate(Vec2::splat(2.0), [90, 90, 90, 255]);
        let states = Arc::from([SubmodelState {
            screen: Some(canvas),
            ..SubmodelState::default()
        }]);
        let instances = [Instance {
            states,
            ..thing(1, screen, at(0.0, 0.0, 6.0))
        }];
        let picture = stage.shoot(&Frame {
            camera: north(),
            sky,
            exposure,
            instances: &instances,
            ..Frame::default()
        });
        picture.save("screen");
        // the plate is seen from pixel 7 to 57
        let expect = |x: usize, y: usize, colour: [i32; 3]| {
            let pixel = picture.pixel(x, y);
            let close = (0..3).all(|channel| (pixel[channel] - colour[channel]).abs() < 26);
            assert!(close, "{x} {y}: {pixel:?} for {colour:?}, exposure {exposure}");
        };
        expect(20, 20, [204, 26, 26]);
        expect(44, 44, [26, 51, 179]);
        expect(44, 20, [0, 0, 0]);
    }

    let Some(mut stage) = Stage::new((8, 8), plain_settings()) else {
        return;
    };
    let canvas = stage.renderer.resources.canvas(4, 4);
    assert!(stage.renderer.resources.paint(canvas, &[7; 64]));
    assert!(!stage.renderer.resources.paint(canvas, &[7; 60]), "too few bytes");
}

#[test]
fn the_interface_is_drawn_pixel_for_pixel() {
    let Some(mut stage) = Stage::new((200, 80), plain_settings()) else {
        return;
    };
    let mut overlay = Overlay::new();
    overlay.rect(
        Rect::new(0.0, 0.0, 200.0, 80.0),
        0.0,
        Vec4::new(0.0, 0.0, 0.0, 1.0),
    );
    overlay.rect(
        Rect::new(10.0, 10.0, 20.0, 5.0),
        0.0,
        Vec4::new(1.0, 0.5, 0.0, 1.0),
    );
    overlay.text(Vec2::new(100.0, 40.0), 24.0, Vec4::ONE, "Łódź");
    overlay.aligned_text(Vec2::new(190.0, 70.0), 16.0, Vec4::ONE, Align::Right, "87 km/h");
    overlay.push_window(Rect::new(0.0, 60.0, 50.0, 20.0));
    overlay.rect(
        Rect::new(0.0, 0.0, 200.0, 80.0),
        0.0,
        Vec4::new(0.0, 1.0, 0.0, 1.0),
    );
    overlay.pop_window();
    let picture = stage.shoot(&Frame {
        overlay: Some(&overlay),
        sky: noon(),
        ..Frame::default()
    });
    picture.save("interface");
    let close = |a: [i32; 3], b: [i32; 3]| (0..3).all(|channel| (a[channel] - b[channel]).abs() <= 2);
    assert!(
        close(picture.pixel(11, 11), [255, 128, 0]),
        "{:?}",
        picture.pixel(11, 11)
    );
    assert!(
        close(picture.pixel(29, 14), [255, 128, 0]),
        "{:?}",
        picture.pixel(29, 14)
    );
    for (x, y) in [(8, 12), (31, 12), (15, 8), (15, 16)] {
        assert!(
            close(picture.pixel(x, y), [0, 0, 0]),
            "{x} {y}: {:?}",
            picture.pixel(x, y)
        );
    }
    assert!(
        close(picture.pixel(25, 70), [0, 255, 0]) && close(picture.pixel(60, 70), [0, 0, 0]),
        "the window cuts"
    );
    let ink = |x: std::ops::Range<usize>, y: std::ops::Range<usize>| {
        y.flat_map(|y| x.clone().map(move |x| (x, y)))
            .filter(|&(x, y)| picture.brightness(x, y) > 380)
            .count()
    };
    assert!(
        (60..900).contains(&ink(98..170, 15..48)),
        "{}",
        ink(98..170, 15..48)
    );
    assert!(
        (40..700).contains(&ink(110..192, 52..76)),
        "{}",
        ink(110..192, 52..76)
    );
    assert_eq!(ink(193..200, 0..80), 0, "it ends where it is aligned to");
}

#[test]
fn a_target_of_any_format_looks_the_same() {
    let Some(gpu) = gpu() else { return };
    let mut pictures = Vec::new();
    for format in [
        wgpu::TextureFormat::Rgba8UnormSrgb,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Bgra8UnormSrgb,
    ] {
        let mut stage = Stage::new((64, 64), plain_settings()).expect("a card");
        let red = stage.plate(Vec2::splat(2.0), [200, 40, 20, 255]);
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let instances = [thing(1, red, at(0.0, 0.0, 10.0))];
        let mut overlay = Overlay::new();
        overlay.rect(
            Rect::new(0.0, 0.0, 10.0, 10.0),
            0.0,
            Vec4::new(0.5, 0.25, 0.75, 1.0),
        );
        let frame = Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            overlay: Some(&overlay),
            ..Frame::default()
        };
        for _ in 0..3 {
            stage.renderer.render(
                &frame,
                &Target {
                    view: &view,
                    format,
                    size: (64, 64),
                },
            );
        }
        let mut rgba = read_texture(&gpu, &texture, 4).expect("the picture");
        if format == wgpu::TextureFormat::Bgra8UnormSrgb {
            rgba.chunks_exact_mut(4).for_each(|texel| texel.swap(0, 2));
        }
        pictures.push(Picture {
            width: 64,
            height: 64,
            rgba,
        });
    }
    for other in &pictures[1..] {
        assert!(
            pictures[0].difference(other) <= 2,
            "{}",
            pictures[0].difference(other)
        );
    }
    assert!(
        (pictures[0].pixel(5, 5)[0] - 128).abs() < 3,
        "{:?}",
        pictures[0].pixel(5, 5)
    );
}

#[test]
fn normals_and_albedo_are_written_when_asked_for() {
    let Some(mut stage) = Stage::new(
        (32, 32),
        Settings {
            surface_targets: true,
            ..plain_settings()
        },
    ) else {
        return;
    };
    let red = stage.plate(Vec2::splat(9.0), [255, 0, 0, 255]);
    let instances = [thing(1, red, at(0.0, 0.0, 10.0))];
    stage.shoot(&Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    });
    let pictures = stage.renderer.pictures().expect("a frame");
    let normal = stage.layer(pictures.normal.expect("normals"), 8);
    let albedo = stage.layer(pictures.albedo.expect("albedo"), 4);
    let middle = 16 * 32 + 16;
    let number = |channel: usize| {
        let index = middle * 8 + channel * 2;
        half_float(u16::from_le_bytes([normal[index], normal[index + 1]]))
    };
    let normal = Vec3::new(number(0), number(1), number(2)) * 2.0 - 1.0;
    assert!((normal - Vec3::NEG_Z).length() < 0.01, "{normal}");
    assert_eq!(&albedo[middle * 4..middle * 4 + 3], [255, 0, 0]);
    // depth: 1 at the near plane, going with 1 / distance
    let depth = stage.layer(stage.renderer.pictures().expect("a frame").depth, 4);
    let at =
        |index: usize| f32::from_le_bytes(depth[index * 4..index * 4 + 4].try_into().expect("four bytes"));
    assert!((at(middle) - 0.1 / 10.0).abs() < 1e-5, "{}", at(middle));

    stage.renderer.set_settings(plain_settings());
    stage.shoot(&Frame {
        camera: north(),
        sky: noon(),
        ..Frame::default()
    });
    assert!(
        stage
            .renderer
            .pictures()
            .is_some_and(|pictures| pictures.normal.is_none())
    );
}

#[test]
fn many_of_a_kind_are_drawn_at_once_and_the_unseen_not_at_all() {
    let settings = Settings {
        shadow_cascades: 0,
        smallest: 0.0,
        ..plain_settings()
    };
    let Some(mut stage) = Stage::new((64, 64), settings) else {
        return;
    };
    let plate_id = stage.plate(Vec2::splat(0.2), WHITE);
    let ahead: Vec<Instance> = (0..500)
        .map(|index| {
            thing(
                index,
                plate_id,
                at(index as f64 % 25.0 * 0.4 - 5.0, 0.0, 20.0 + index as f64 / 25.0),
            )
        })
        .collect();
    let behind = (0..500).map(|index| thing(1000 + index, plate_id, at(index as f64 % 25.0, 0.0, -20.0)));
    let all: Vec<Instance> = ahead.iter().cloned().chain(behind).collect();
    let frame = Frame {
        camera: north(),
        sky: noon(),
        ..Frame::default()
    };
    stage.shoot(&Frame {
        instances: &all,
        ..frame
    });
    let counts = stage
        .draw(&Frame {
            instances: &all,
            ..frame
        })
        .counts;
    assert_eq!(
        (counts.looked_at, counts.seen, counts.triangles, counts.draws),
        (1000, 500, 1000, 1)
    );

    // the same as a section of the scenery, and gone when it is taken away
    let drawn = stage.read();
    let gpu = stage.renderer.gpu.clone();
    let section = stage.renderer.scenery.add(&gpu, all.clone(), &[]);
    let counts = stage.draw(&frame).counts;
    assert_eq!((counts.seen, counts.draws), (500, 1));
    assert!(stage.read().changed(&drawn, 3) < 3);
    stage.renderer.scenery.remove(section);
    assert_eq!(stage.draw(&frame).counts.seen, 0);
}

#[test]
fn people_wear_their_colours_and_move() {
    let Some(mut stage) = Stage::new((96, 128), plain_settings()) else {
        return;
    };
    let camera = Camera {
        fov: 0.75,
        ..Camera::looking_at(DVec3::new(0.0, 1.0, -3.0), DVec3::new(0.0, 0.95, 0.0))
    };
    let facing = DMat4::from_rotation_y(std::f64::consts::PI);
    let outfit = Outfit {
        top: Vec3::new(0.8, 0.1, 0.1),
        trousers: Vec3::new(0.1, 0.15, 0.7),
        vest: None,
        ..Outfit::numbered(0)
    };
    let mut shoot = |motion: Motion, headless: bool, name: &str| {
        let avatars = [Avatar {
            motion,
            outfit,
            headless,
            ..Avatar::new(1, facing)
        }];
        let picture = stage.shoot(&Frame {
            camera,
            sky: noon(),
            avatars: &avatars,
            ..Frame::default()
        });
        picture.save(name);
        picture
    };
    let idle = shoot(Motion::default(), false, "idle");
    // 2.36 m from the bottom to the top at 3 m; the eye is at 1 m and looks a little down
    let row = |height: f32| (64.0 - (height - 0.95) * 54.2) as usize;
    assert!(
        is_red(idle.pixel(48, row(1.25))),
        "the shirt: {:?}",
        idle.pixel(48, row(1.25))
    );
    assert!((40..56).any(|x| is_blue(idle.pixel(x, row(0.6)))), "the trousers");
    let empty = {
        let far = Motion::default();
        shoot(far, true, "headless")
    };
    assert!(
        empty.changed(&idle, 20) > 60,
        "no head: {}",
        empty.changed(&idle, 20)
    );
    let same_below =
        (row(1.3)..128).all(|y| (0..96).all(|x| (empty.brightness(x, y) - idle.brightness(x, y)).abs() < 9));
    assert!(same_below, "but all the rest");
    let motions = [
        (
            "walk",
            Motion {
                walk: 1.0,
                phase: 0.1,
                ..Motion::default()
            },
        ),
        (
            "run",
            Motion {
                walk: 1.0,
                run: 1.0,
                phase: 0.1,
                ..Motion::default()
            },
        ),
        (
            "sit",
            Motion {
                sit: 1.0,
                seat: 0.45,
                ..Motion::default()
            },
        ),
        (
            "wave",
            Motion {
                wave: 1.0,
                ..Motion::default()
            },
        ),
    ];
    let pictures: Vec<_> = motions
        .iter()
        .map(|(name, motion)| shoot(*motion, false, name))
        .collect();
    for (index, picture) in pictures.iter().enumerate() {
        assert!(
            picture.changed(&idle, 20) > 80,
            "{}: {}",
            motions[index].0,
            picture.changed(&idle, 20)
        );
        assert!(
            pictures[..index]
                .iter()
                .all(|other| other.changed(picture, 20) > 80)
        );
    }
    // the hand which waves is over the shoulders, on the left of the picture: the right hand of somebody who faces us
    let above = |picture: &Picture| {
        (0..38)
            .flat_map(|x| (row(1.95)..row(1.5)).map(move |y| (x, y)))
            .filter(|&(x, y)| picture.pixel(x, y)[0] > picture.pixel(x, y)[2] + 25)
            .count()
    };
    assert!(
        above(&pictures[3]) > above(&idle) + 5,
        "{} {}",
        above(&pictures[3]),
        above(&idle)
    );
}

#[test]
fn all_levels_of_quality_draw() {
    for quality in [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra] {
        let Some(mut stage) = Stage::new(
            (160, 90),
            Settings {
                upload_bytes: 1 << 30,
                ..Settings::of(quality)
            },
        ) else {
            return;
        };
        let red = stage.plate(Vec2::splat(2.0), [200, 20, 20, 255]);
        let instances = [thing(1, red, at(0.0, 0.0, 10.0))];
        let picture = stage.shoot(&Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        });
        assert!(is_red(picture.middle()), "{quality:?}: {:?}", picture.middle());
        assert!(
            picture.pixel(80, 5)[2] > 80,
            "{quality:?}: {:?}",
            picture.pixel(80, 5)
        );
    }
}
