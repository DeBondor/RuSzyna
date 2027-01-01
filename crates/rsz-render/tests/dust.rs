// SPDX-License-Identifier: MPL-2.0
//! Dust and snow on models which are parts of an overhead line: src/dust.

mod common;

use common::*;
use glam::{DVec3, Vec2, Vec4};
use rsz_render::dust::{LineDust, LineDustSettings};
use rsz_render::frame::Instance;
use rsz_render::material::{Features, MaterialDesc, Role};
use rsz_render::*;

/// Much red dust up to 2 m over the rails and none above, without patches.
fn red() -> LineDust {
    LineDust {
        colour: Vec4::new(1.0, 0.0, 0.0, 1.0),
        params: Vec4::new(1.0, 1.0, 0.0, 9.0),
        profile: [
            Vec4::new(-3.0, 1.0, 2.0, 1.0),
            Vec4::new(2.1, 0.0, 10.0, 0.0),
            Vec4::new(11.0, 0.0, 12.0, 0.0),
            Vec4::new(13.0, 0.0, 14.0, 0.0),
        ],
        snow_params2: Vec4::new(0.0, 0.0, 0.0, 512.0),
        ..LineDust::default()
    }
}

/// How red the middle of a grey plate is whose middle is 1.5 m up. `share`: `param_dust`.
fn redness(on: bool, rail: Option<f64>, share: f32, dust: &LineDust) -> Option<i32> {
    let settings = Settings {
        line_dust: LineDustSettings { on, snow: false },
        ..plain_settings()
    };
    let mut stage = Stage::new((64, 64), settings)?;
    let asks = if share > 0.0 {
        Features::LINE_PART
    } else {
        Features::NONE
    };
    let material = MaterialDesc {
        features: Features::NORMAL | Features::GLOSS | asks,
        ..MaterialDesc::default()
    };
    let mut with = |material: MaterialDesc, role, rgba: [u8; 4]| {
        let resources = &mut stage.renderer.resources;
        let texture = resources.texture(&format!("{role:?}"), role);
        resources.supply_texture(texture, PreparedTexture::plain(rgba));
        material.with(role, texture)
    };
    let material = with(material, Role::Diffuse, [120, 120, 120, 255]);
    let material = with(material, Role::Normal, [128, 128, 255, 255]);
    let mut material = with(material, Role::Gloss, [30, 30, 0, 255]);
    material.effects.y = share;
    let material = stage.renderer.resources.material(material);
    let plate = stage.model("plate", plate(Vec2::splat(1.0)), material);
    let part = Instance {
        rail,
        ..thing(1, plate, at(0.0, 1.5, 0.0))
    };
    let frame = Frame {
        camera: Camera::looking_at(DVec3::new(0.0, 1.5, -3.0), DVec3::new(0.0, 1.5, 0.0)),
        sky: noon(),
        instances: &[part],
        line_dust: Some(dust),
        ..Frame::default()
    };
    // the program for this kind of surface is made beside the pictures, and the one for all kinds doesn't know of the rails
    let mut redness = 0;
    for _ in 0..150 {
        let [r, g, _] = stage.shoot(&frame).middle();
        redness = r - g;
        if redness > 20 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(if on { 20 } else { 0 }));
    }
    Some(redness)
}

#[test]
fn a_part_is_dusty_by_its_height_over_its_rails() {
    let dust = red();
    let Some(low) = redness(true, Some(0.0), 0.0, &dust) else {
        return;
    };
    let of = |on, rail, share| redness(on, rail, share, &dust).expect("the card is still there");
    assert!(low > 20, "{low}");
    assert!(of(true, Some(-5.0), 0.0) < 5, "6.5 m over the rails");
    assert!(of(true, Some(0.0), -1.0) < 5, "its material takes none");
    assert!(of(true, None, 0.0) < 5, "not a part of a line");
    assert!(of(false, Some(0.0), 0.0) < 5, "switched off");
    // another model whose material asks for it stands as high as the dust says
    assert!(of(true, None, 1.0) < 5);
    let mut near = dust;
    near.params.w = 1.0;
    assert!(redness(true, None, 1.0, &near).expect("the card is still there") > 20);
}
