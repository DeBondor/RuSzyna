// SPDX-License-Identifier: MPL-2.0
//! The pictures of the two eyes of a headset: what is never seen stays empty, each has a glow of its own, panels stand in the room, and the
//! window shows one of them.

mod common;

use common::*;
use glam::{DVec3, Vec2, Vec4};
use rsz_render::capture::Offscreen;
use rsz_render::frame::{Instance, Lamp};
use rsz_render::*;

const SIDE: usize = 128;

/// The lower left corner, from the middle of the left edge to the middle of the lower one, and a strip at the top.
const LENS: [[f32; 2]; 9] = [
    [-1.0, -1.0],
    [0.0, -1.0],
    [-1.0, 0.0],
    [-1.0, 1.0],
    [-1.0, 0.75],
    [1.0, 1.0],
    [1.0, 1.0],
    [-1.0, 0.75],
    [1.0, 0.75],
];

/// Whether the lens hides a pixel, `None` too near to the edge to tell.
fn is_hidden(x: usize, y: usize) -> Option<bool> {
    let at = |place: usize| (place as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0;
    let (x, y) = (at(x), -at(y));
    let edges = [-(x + y) - 1.0, y - 0.75];
    if edges.iter().any(|edge| edge.abs() < 0.05) {
        return None;
    }
    Some(edges.iter().any(|edge| *edge > 0.0))
}

fn eye(x: f64) -> Camera {
    Camera {
        position: DVec3::new(x, 0.0, 0.0),
        ..north().of_slopes(-0.8, 0.7, -0.75, 0.75)
    }
}

fn read(target: &Offscreen, gpu: &Gpu) -> Picture {
    let image = target.read(gpu).expect("the picture is read back");
    Picture {
        width: image.width as usize,
        height: image.height as usize,
        rgba: image.rgba,
    }
}

/// A plain with a shining sky, things in the corners, glass before all of it.
fn room(stage: &mut Stage) -> Vec<Instance> {
    let ground = stage.colour([200, 200, 200, 255]);
    let ground = stage.model("ground", floor(300.0), ground);
    let red = stage.plate(Vec2::new(4.0, 4.0), [230, 60, 60, 255]);
    let glass = stage.plate(Vec2::new(9.0, 9.0), [90, 120, 255, 90]);
    vec![
        thing(1, ground, at(0.0, -2.0, 0.0)),
        thing(2, red, at(5.0, -2.0, 9.0)),
        thing(3, glass, at(0.0, 0.0, 6.0)),
    ]
}

#[test]
fn what_the_lens_never_shows_stays_empty_whatever_is_drawn() {
    let rich = Settings {
        bloom: true,
        ..Settings::of(Quality::High)
    };
    let all = [
        plain_settings(),
        Settings {
            anti_aliasing: AntiAliasing::Samples(4),
            ..rich.clone()
        },
        Settings {
            anti_aliasing: AntiAliasing::Temporal,
            ..rich
        },
    ];
    for (number, settings) in all.into_iter().enumerate() {
        let settings = Settings {
            upload_bytes: 1 << 30,
            upload_time: f32::INFINITY,
            auto_exposure: false,
            ..settings
        };
        let Some(mut stage) = Stage::new((SIDE as u32, SIDE as u32), settings) else {
            return;
        };
        let gpu = stage.renderer.gpu.clone();
        let right = Offscreen::new(&gpu, SIDE as u32, SIDE as u32);
        let instances = room(&mut stage);
        let mut both = |hidden: &[[f32; 2]]| {
            for frame in 0..5 {
                stage.time += 1.0 / 60.0;
                let input = EyeInput { hidden, panels: &[] };
                let mut view = ExtraView::new(1, eye(-0.032), ViewTarget::Picture(right.target()));
                (view.eye, view.cut) = (input, frame == 0);
                let first = Frame {
                    camera: eye(0.032),
                    sky: noon(),
                    time: stage.time,
                    instances: &instances,
                    cut: frame == 0,
                    eye: input,
                    ..Frame::default()
                };
                let target = stage.target.target();
                stage.renderer.render_views(&first, &target, &[view]);
            }
            [stage.read(), read(&right, &gpu)]
        };
        let (open, closed) = (both(&[]), both(&LENS));
        for (side, (open, closed)) in open.iter().zip(&closed).enumerate() {
            closed.save(&format!("hidden area {number} {side}"));
            let mut apart = 0;
            for (x, y) in (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (x, y))) {
                match is_hidden(x, y) {
                    Some(true) => {
                        assert_eq!(closed.pixel(x, y), [0, 0, 0], "{number}, {side}: {x}, {y}");
                        assert!(
                            open.brightness(x, y) > 30,
                            "{number}, {side}: {x}, {y} is seen without"
                        );
                    }
                    Some(false) => {
                        apart += usize::from((open.brightness(x, y) - closed.brightness(x, y)).abs() > 12);
                    }
                    None => {}
                }
            }
            // the glow and the light in corners may know of the edge
            assert!(
                apart < SIDE * SIDE / 50,
                "{number}, {side}: {apart} pixels differ"
            );
        }
    }
}

#[test]
fn the_glow_of_one_eye_is_not_seen_by_the_other() {
    let settings = Settings {
        bloom: true,
        ..plain_settings()
    };
    let Some(mut stage) = Stage::new((SIDE as u32, SIDE as u32), settings) else {
        return;
    };
    let gpu = stage.renderer.gpu.clone();
    let right = Offscreen::new(&gpu, SIDE as u32, SIDE as u32);
    let wall = stage.plate(Vec2::new(20.0, 20.0), [255, 255, 255, 255]);
    let instances = [thing(1, wall, at(0.0, 0.0, 6.0))];
    // a wall in full light for the one, and the night for the other
    let lamp = Lamp {
        position: DVec3::new(0.0, 0.0, 4.0),
        colour: glam::Vec3::splat(4000.0),
        ..Lamp::default()
    };
    let away = Camera::looking_at(DVec3::ZERO, DVec3::NEG_Z);
    // so many frames a second that the glow isn't made for each of them
    let mut frames = |second: bool| {
        // the stars twinkle alike in each of them
        stage.time = 10.0;
        for number in 0..24 {
            stage.time += 1.0 / 240.0;
            let frame = Frame {
                camera: away,
                sky: night(),
                time: stage.time,
                elapsed: 1.0 / 240.0,
                instances: &instances,
                lamps: &[lamp],
                cut: number == 0,
                ..Frame::default()
            };
            let view = ExtraView::new(1, north(), ViewTarget::Picture(right.target()));
            let others = if second { &[view][..] } else { &[] };
            let target = stage.target.target();
            stage.renderer.render_views(&frame, &target, others);
        }
        stage.read()
    };
    // once before, for what is only made in the first frames
    let (_, alone, beside) = (frames(false), frames(false), frames(true));
    let bright = read(&right, &gpu);
    assert!(bright.brightness(64, 64) > 200, "{}", bright.brightness(64, 64));
    assert!(alone.brightness(64, 64) < 60, "{}", alone.brightness(64, 64));
    let off = alone.difference(&beside);
    assert!(off < 4, "the dark side shines by {off}");
}

#[test]
fn a_panel_stands_in_the_room_before_both_eyes() {
    let Some(mut stage) = Stage::new((SIDE as u32, SIDE as u32), plain_settings()) else {
        return;
    };
    let gpu = stage.renderer.gpu.clone();
    let right = Offscreen::new(&gpu, SIDE as u32, SIDE as u32);
    // a wall nearer than the panel doesn't hide it
    let wall = stage.plate(Vec2::new(5.0, 5.0), [90, 90, 90, 255]);
    let instances = [thing(1, wall, at(0.0, 0.0, 1.0))];
    let corner = |x: f64, y: f64| DVec3::new(-x, y, 2.0);
    let panels = [
        Panel {
            corners: [
                corner(-0.4, 0.4),
                corner(0.4, 0.4),
                corner(-0.4, -0.4),
                corner(0.4, -0.4),
            ],
            picture: None,
            colour: Vec4::new(0.0, 1.0, 0.0, 1.0),
        },
        Panel {
            corners: [
                corner(0.0, 0.4),
                corner(0.4, 0.4),
                corner(0.0, 0.0),
                corner(0.4, 0.0),
            ],
            picture: None,
            colour: Vec4::new(0.0, 0.0, 0.5, 0.5),
        },
    ];
    let input = EyeInput {
        hidden: &[],
        panels: &panels,
    };
    // to the north the right is at the smaller x
    let straight = |x: f64| Camera {
        position: DVec3::new(x, 0.0, 0.0),
        ..north().of_slopes(-0.5, 0.5, -0.5, 0.5)
    };
    let mut view = ExtraView::new(1, straight(-0.1), ViewTarget::Picture(right.target()));
    view.eye = input;
    let frame = Frame {
        camera: straight(0.1),
        sky: noon(),
        instances: &instances,
        eye: input,
        cut: true,
        ..Frame::default()
    };
    let target = stage.target.target();
    stage.renderer.render_views(&frame, &target, &[view]);
    let pictures = [stage.read(), read(&right, &gpu)];
    // from 0.8 m to both sides of the axis at 2 m: 40 % of the half of the picture, and the eyes are 0.1 m aside of it
    for (picture, shift) in pictures.iter().zip([6.4, -6.4]) {
        let column = |x: f32| (64.0 + 64.0 * x + shift) as usize;
        assert_eq!(picture.pixel(column(-0.35), 64), [0, 255, 0]);
        assert_eq!(picture.pixel(column(0.35), 80), [0, 255, 0]);
        let [red, green, blue] = picture.pixel(column(0.2), 50);
        assert!(red == 0 && green > 150 && blue > 150, "{red} {green} {blue}");
        for outside in [-0.46, 0.46] {
            let [red, green, _] = picture.pixel(column(outside), 64);
            assert!((red - green).abs() < 40, "{outside}: {red} {green}");
        }
    }
}

#[test]
fn the_window_shows_the_middle_of_a_picture() {
    let Some(mut stage) = Stage::new((SIDE as u32, SIDE as u32), plain_settings()) else {
        return;
    };
    let gpu = stage.renderer.gpu.clone();
    let source = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: 8,
            height: 8,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    // the upper and the lower quarter are blue, the middle is red at the left and grey at the right
    let texels: Vec<u8> = (0..64)
        .flat_map(|place| match (place / 8, place % 8) {
            (0..2 | 6.., _) => [0, 0, 255, 255],
            (_, 0..4) => [255, 0, 0, 255],
            _ => [100, 100, 100, 255],
        })
        .collect();
    gpu.queue.write_texture(
        source.as_image_copy(),
        &texels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(32),
            rows_per_image: None,
        },
        source.size(),
    );
    let view = source.create_view(&wgpu::TextureViewDescriptor::default());
    let window = Offscreen::new(&gpu, 64, 32);
    for overlap in [false, true] {
        stage.renderer.set_overlap(overlap);
        stage.renderer.show_in(&view, (8, 8), &window.target());
        stage.renderer.settle();
        let shown = read(&window, &gpu);
        assert_eq!(shown.pixel(4, 16), [255, 0, 0]);
        // as it was, neither lighter nor darker
        assert_eq!(shown.pixel(60, 16), [100, 100, 100]);
        assert_eq!(shown.pixel(4, 4), [255, 0, 0], "the blue above is left away");
    }
}
