// SPDX-License-Identifier: MPL-2.0
//! What flies through the air: src/particles.

mod common;

use common::*;
use glam::Vec2;
use rsz_render::frame::Weather;
use rsz_render::*;

/// Drops have no movement an upscaler could know, so they mark the mask, the more of them the harder it rains.
#[test]
fn drops_mark_the_reactive_mask() {
    let Some(mut stage) = Stage::new((128, 128), plain_settings()) else {
        return;
    };
    let wall = stage.plate(Vec2::splat(30.0), [30, 30, 30, 255]);
    let instances = [thing(1, wall, at(0.0, 0.0, 15.0))];
    let mut marked = |rain, snow| {
        stage.shoot(&Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            weather: Weather {
                rain,
                snow,
                ..Weather::default()
            },
            ..Frame::default()
        });
        let pictures = stage.renderer.pictures().expect("frames were drawn");
        let mask = stage.layer(pictures.reactive, 1);
        mask.iter().filter(|share| **share > 2).count()
    };
    let (dry, drizzle, downpour, snow) = (
        marked(0.0, 0.0),
        marked(0.2, 0.0),
        marked(1.0, 0.0),
        marked(0.0, 1.0),
    );
    assert_eq!(dry, 0);
    assert!(drizzle > 20 && downpour > 2 * drizzle, "{drizzle} {downpour}");
    assert!(snow > 100, "{snow}");
}
