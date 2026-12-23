// SPDX-License-Identifier: MPL-2.0
//! What grows and what it grows on: src/nature.

mod common;

use common::*;
use glam::Vec2;
use rsz_render::material::{Features, MaterialDesc, Role};
use rsz_render::*;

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
