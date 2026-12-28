// SPDX-License-Identifier: MPL-2.0
//! Things which stand for now but may change are sent once. They have to look as when they are sent with every frame.

mod common;

use common::*;
use glam::{DVec3, Vec3};
use rsz_render::frame::Instance;
use rsz_render::lamps::{DarkPlaces, LampEffectInput, LampEffectSettings, LightLevel, LightMeter};
use rsz_render::mesh::MeshVertex;
use rsz_render::*;

/// How a roof is given.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Given {
    WithEachFrame,
    Changing,
    Lasting,
}

/// A square roof half a metre thick: only what has an underside is a ceiling.
fn slab(half: f32) -> (Vec<MeshVertex>, Vec<u32>) {
    let (mut vertices, mut indices) = floor(half);
    let (under, first) = (vertices.clone(), vertices.len() as u32);
    vertices.extend(under.into_iter().map(|corner| MeshVertex {
        position: corner.position - Vec3::Y * 0.5,
        normal: Vec3::NEG_Y,
        ..corner
    }));
    let turned: Vec<u32> = indices.iter().rev().map(|index| first + index).collect();
    indices.extend(turned);
    (vertices, indices)
}

#[test]
fn a_roof_which_may_change_makes_no_place_dark() {
    let shoot = |given: Given| -> Option<(Picture, LightLevel)> {
        let settings = Settings {
            lamp_effects: LampEffectSettings {
                dark_places: DarkPlaces::Fine,
                ..LampEffectSettings::default()
            },
            ..plain_settings()
        };
        let mut stage = Stage::new((160, 90), settings)?;
        let grey = stage.colour([150, 150, 150, 255]);
        let ground = stage.model("ground", floor(150.0), grey);
        let roof = stage.model("roof", slab(14.0), grey);
        let roof = Instance::new(2, roof, at(0.0, 5.0, 0.0));
        let gpu = stage.renderer.gpu.clone();
        let scenery = &mut stage.renderer.scenery;
        scenery.add(&gpu, vec![Instance::new(1, ground, glam::DMat4::IDENTITY)], &[]);
        let alone = [roof.clone()];
        let mut instances: &[Instance] = &[];
        match given {
            Given::WithEachFrame => instances = &alone,
            Given::Changing => _ = scenery.add_changing(&gpu, vec![roof]),
            Given::Lasting => _ = scenery.add(&gpu, vec![roof], &[]),
        }
        let meter = LightMeter::default();
        meter.ask(&[DVec3::new(0.0, 1.5, 0.0)]);
        // under the roof from outside; it is overcast, so there is no sun to tell the difference
        let frame = Frame {
            camera: Camera::looking_at(DVec3::new(0.0, 2.0, -26.0), DVec3::new(0.0, 1.0, 0.0)),
            sky: sky::Sky {
                overcast: 1.0,
                ..noon()
            },
            instances,
            lamp_effects: LampEffectInput {
                meter: Some(&meter),
                ..LampEffectInput::default()
            },
            ..Frame::default()
        };
        for number in 0..60 {
            stage.draw(&Frame {
                cut: number == 0,
                ..frame
            });
        }
        // the meter answers when the card has done a frame, and this machine may be far ahead of the card
        for _ in 0..12 {
            let waited = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            waited.expect("the card goes on");
            stage.draw(&frame);
        }
        let picture = stage.read();
        picture.save(&format!("roof {given:?}"));
        Some((picture, meter.light(0)))
    };
    let Some((usual, light)) = shoot(Given::WithEachFrame) else {
        return;
    };
    let (changing, same) = shoot(Given::Changing).expect("there was a card before");
    let (lasting, dark) = shoot(Given::Lasting).expect("there was a card before");
    let others = [&changing, &lasting].map(|picture| picture.changed(&usual, 3));
    println!(
        "{others:?} pixels are others; the sky seen under it: {} {} {}",
        light.sky, same.sky, dark.sky
    );
    // a roof which lasts is one it is dark under
    assert!(
        others[1] > 300 && dark.sky < light.sky - 0.2,
        "{others:?}, {dark:?}"
    );
    assert!(others[0] < 5, "{} pixels", others[0]);
    assert!((same.sky - light.sky).abs() < 0.02, "{same:?} {light:?}");
}
