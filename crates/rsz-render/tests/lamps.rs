// SPDX-License-Identifier: MPL-2.0
//! What the light of lamps does: src/lamps.

mod common;

use common::*;
use std::sync::Arc;

use glam::{Mat4, Vec2, Vec3};
use rsz_model::{Kind, Light, Model, Submodel};
use rsz_render::frame::{Instance, SubmodelState};
use rsz_render::material::ModelMaterials;
use rsz_render::mesh::PrepareOptions;
use rsz_render::*;

/// A point of light which looks to the south, before a black board.
fn signal(stage: &mut Stage) -> ModelId {
    let black = stage.colour([10, 10, 10, 255]);
    let mut light = Submodel::new(
        "light",
        Kind::Light(Light {
            cos_falloff: 0.0,
            cos_hotspot: 0.5,
            ..Light::default()
        }),
    );
    light.diffuse = Vec3::new(1.0, 0.1, 0.1);
    light.transform = Mat4::IDENTITY;
    let mut model = Model::default();
    model.add(None, light);
    let mut prepared = PreparedModel::new(&model, &ModelMaterials::default(), &PrepareOptions::default());
    let (mut board, indices) = plate(Vec2::splat(1.0));
    for corner in &mut board {
        corner.position.z = 0.5;
    }
    prepared.add_mesh(&board, &indices, black);
    stage.supply("signal", prepared)
}

#[test]
fn a_lamp_is_seen_as_a_point_of_light_unless_something_hides_it() {
    let Some(mut stage) = Stage::new((96, 96), plain_settings()) else {
        return;
    };
    let signal = signal(&mut stage);
    let wall = stage.plate(Vec2::splat(1.0), [30, 30, 30, 255]);
    let states: Arc<[SubmodelState]> = Arc::from([SubmodelState {
        submodel: 0,
        emission: Some(1.0),
        ..SubmodelState::default()
    }]);
    let lit = Instance {
        states,
        ..thing(1, signal, at(0.0, 0.0, 200.0))
    };
    let mut brightness = |instances: &[Instance]| {
        let picture = stage.shoot(&Frame {
            camera: north(),
            sky: night(),
            instances,
            ..Frame::default()
        });
        (picture.average(44..52, 44..52), picture.pixel(48, 48))
    };
    let (dark, _) = brightness(&[]);
    let (seen, colour) = brightness(std::slice::from_ref(&lit));
    assert!(seen > dark + 60.0, "{seen} {dark}");
    assert!(colour[0] > colour[2], "it is red: {colour:?}");
    let (hidden, _) = brightness(&[lit, thing(2, wall, at(0.0, 0.0, 20.0))]);
    assert!(hidden < dark + 10.0, "{hidden} {dark}");
}
