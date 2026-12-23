// SPDX-License-Identifier: MPL-2.0
//! What is on the glass of a cab: src/windscreen.

mod common;

use common::*;
use glam::{Vec2, Vec4};
use rsz_render::frame::Weather;
use rsz_render::material::{Features, MaterialDesc, Role};
use rsz_render::*;

#[test]
fn drops_stand_on_the_glass_only_when_it_rains() {
    // the rain in the air is left out, to see that on the glass
    let Some(mut stage) = Stage::new(
        (128, 128),
        Settings {
            precipitation: 0,
            ..plain_settings()
        },
    ) else {
        return;
    };
    let red = stage.plate(Vec2::splat(20.0), [200, 30, 30, 255]);
    let resources = &mut stage.renderer.resources;
    let clear = resources.texture("clear glass", Role::Diffuse);
    resources.supply_texture(clear, PreparedTexture::plain([255, 255, 255, 0]));
    let material = resources.material(MaterialDesc {
        features: Features::WIPED,
        opacity: Some(0.0),
        special: Vec4::new(14.0, 1.0, 0.0, 0.0),
        ..MaterialDesc::of_texture(clear)
    });
    let glass = stage.model("glass", plate(Vec2::splat(0.6)), material);
    let behind = thing(1, red, at(0.0, 0.0, 20.0));
    let mut shoot = |instances: &[frame::Instance], rain| {
        stage.shoot(&Frame {
            camera: north(),
            sky: noon(),
            instances,
            weather: Weather {
                rain,
                ..Weather::default()
            },
            ..Frame::default()
        })
    };
    let pane = thing(2, glass, at(0.0, 0.0, 1.2));
    let (without, without_in_rain) = (
        shoot(std::slice::from_ref(&behind), 0.0),
        shoot(std::slice::from_ref(&behind), 1.0),
    );
    let instances = [behind, pane];
    let (dry, wet) = (shoot(&instances, 0.0), shoot(&instances, 1.0));
    wet.save("glass in the rain");
    let clean = dry.changed(&without, 25);
    assert!(clean < 100, "clean glass hides nothing: {clean} pixels");
    // what is behind is of one colour, so all edges are those of drops
    let edges = |picture: &Picture| {
        (0..128 * 127)
            .map(|index| (index % 127, index / 127))
            .filter(|&(x, y)| (picture.brightness(x, y) - picture.brightness(x + 1, y)).abs() > 25)
            .count()
    };
    assert!(edges(&dry) < 10 && edges(&without_in_rain) < 10);
    assert!(edges(&wet) > 1000, "{} edges of drops", edges(&wet));
    let reds = (0..128 * 128).filter(|index| {
        let [r, g, b] = wet.pixel(index % 128, index / 128);
        r > g + 30 && r > b + 30
    });
    assert!(
        reds.count() > 128 * 128 / 2,
        "most of what is behind is still seen"
    );
}
