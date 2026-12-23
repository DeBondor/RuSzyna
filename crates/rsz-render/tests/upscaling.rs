// SPDX-License-Identifier: MPL-2.0
//! From the size a scene is drawn at to the size it is shown at: src/upscaling.

mod common;

use common::*;
use glam::Vec2;
use rsz_render::*;

#[test]
fn a_smaller_scene_fills_the_same_picture() {
    let sizes = |anti_aliasing, scale| {
        let settings = Settings {
            anti_aliasing,
            render_scale: scale,
            ..plain_settings()
        };
        let mut stage = Stage::new((160, 90), settings)?;
        let red = stage.plate(Vec2::splat(1.5), [220, 20, 20, 255]);
        let green = stage.plate(Vec2::splat(1.5), [20, 200, 20, 255]);
        let instances = [
            thing(1, red, at(4.0, 0.0, 10.0)),
            thing(2, green, at(-4.0, 1.0, 10.0)),
        ];
        let frame = Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        };
        let drawn = stage.draw(&Frame { cut: true, ..frame }).drawn;
        for _ in 0..12 {
            stage.draw(&frame);
        }
        Some((drawn, stage.read()))
    };
    for anti_aliasing in [
        AntiAliasing::None,
        AntiAliasing::Samples(4),
        AntiAliasing::Temporal,
    ] {
        let Some((drawn, whole)) = sizes(anti_aliasing, 1.0) else {
            return;
        };
        assert_eq!(drawn, (160, 90));
        for scale in [0.5, 0.67] {
            let (drawn, small) = sizes(anti_aliasing, scale).expect("there is a card");
            assert_eq!(
                drawn,
                (
                    (160.0 * scale).round() as u32,
                    (90.0 * scale).round() as u32
                )
            );
            let count = |picture: &Picture, is: fn([i32; 3]) -> bool| {
                let pixels = (0..90).flat_map(|y| (0..160).map(move |x| (x, y)));
                pixels.filter(|&(x, y)| is(picture.pixel(x, y))).count() as f32
            };
            for is in [is_red, is_green] {
                let (a, b) = (count(&whole, is), count(&small, is));
                // the edges are softer, so some of the pixels on them don't count
                assert!(a > 500.0 && (b / a - 1.0).abs() < 0.2, "{anti_aliasing:?} {scale}: {a} {b}");
            }
        }
    }
}
