// SPDX-License-Identifier: MPL-2.0
//! What lies on the ground and on things: src/ground.

mod common;

use common::*;
use glam::{DVec3, Vec2};
use rsz_render::frame::Weather;
use rsz_render::*;

#[test]
fn more_snow_covers_more_of_the_ground() {
    let Some(mut stage) = Stage::new((160, 90), plain_settings()) else {
        return;
    };
    let soil = stage.colour([90, 70, 50, 255]);
    let ground = stage.model("ground", floor(60.0), soil);
    let wall = stage.plate(Vec2::new(3.0, 1.0), [90, 70, 50, 255]);
    let instances = [
        thing(1, ground, at(0.0, 0.0, 0.0)),
        thing(2, wall, at(0.0, 1.0, 14.0)),
    ];
    let camera = Camera::looking_at(DVec3::new(0.0, 6.0, 0.0), DVec3::new(0.0, 0.0, 14.0));
    let mut white = |snow_cover| {
        let picture = stage.shoot(&Frame {
            camera,
            sky: noon(),
            instances: &instances,
            weather: Weather {
                snow_cover,
                ..Weather::default()
            },
            ..Frame::default()
        });
        picture.save(&format!("snow cover {snow_cover}"));
        // snow is a little blue, the soil is brown
        let is_white = |[r, g, b]: [i32; 3]| r > 90 && b + 12 > g && b + 25 > r;
        let below = (40..90).flat_map(|y| (0..160).map(move |x| (x, y)));
        below.filter(|&(x, y)| is_white(picture.pixel(x, y))).count()
    };
    let covers = [0.0, 0.3, 0.6, 1.0].map(&mut white);
    assert_eq!(covers[0], 0, "{covers:?}");
    assert!(covers.is_sorted(), "{covers:?}");
    assert!(covers[1] < 6000 && covers[3] > 6000, "{covers:?}");
    assert!(covers[3] < 8000, "the wall stays bare: {covers:?}");
}
