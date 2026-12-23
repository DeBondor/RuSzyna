// SPDX-License-Identifier: MPL-2.0
//! Fog, clouds and light in the depth of the air: src/sky_volume.

mod common;

use common::*;
use glam::{DVec3, Vec3};
use rsz_render::frame::{Fog, GroundFog, Lamp};
use rsz_render::*;

#[test]
fn the_beam_of_a_headlight_is_seen_in_the_fog() {
    let brightness = |beams, visibility| {
        let mut stage = Stage::new(
            (96, 64),
            Settings {
                beams,
                ..plain_settings()
            },
        )?;
        // it stands on the left and shines past the camera
        let lamp = Lamp::headlight(
            DVec3::new(8.0, 0.0, 14.0),
            Vec3::new(-1.0, 0.0, -0.15),
            Vec3::ONE,
            2.0,
        );
        let picture = stage.shoot(&Frame {
            camera: north(),
            sky: night(),
            lamps: &[lamp],
            fog: Fog {
                ground: Some(GroundFog {
                    visibility,
                    thickness: 50.0,
                }),
                level: -5.0,
                ..Fog::default()
            },
            ..Frame::default()
        });
        picture.save(&format!("beam {beams} {visibility}"));
        Some(picture.average(10..60, 28..36))
    };
    let Some(seen) = brightness(true, 300.0) else {
        return;
    };
    let other = |beams, visibility| brightness(beams, visibility).expect("there is a card");
    let (off, clear) = (other(false, 300.0), other(true, 50_000.0));
    assert!(seen > off + 15.0, "{seen} {off}");
    assert!(seen > clear + 15.0, "{seen} {clear}");
}
