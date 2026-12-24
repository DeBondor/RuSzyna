// SPDX-License-Identifier: MPL-2.0
//! Models which bend by bones: src/bending.rs.

mod common;

use common::*;
use std::sync::Arc;

use glam::{DVec3, Mat4, Vec2, Vec3, Vec4};
use rsz_model::eu07m::{LightVertex, Rigged};
use rsz_model::rig::{Animator, Clip, ClipPart, Pose, Rig, Skin, TurnTrack, VertexWeights};
use rsz_model::{Geometry, Kind, Model, Passes, Submodel, SubmodelId, Vertex};
use rsz_render::frame::Instance;
use rsz_render::material::ModelMaterials;
use rsz_render::mesh::PrepareOptions;
use rsz_render::*;

/// Rows of corners along the arm.
const ROWS: usize = 25;

/// An arm 4 m high and 0.5 m wide which faces the south. Its lower half follows one bone, its upper half another which hangs on the
/// first in the middle, and around the middle both. The clip "nod" turns the upper one by a quarter to the west within a second.
fn arm() -> Rigged {
    let corners: Vec<Vertex> = (0..ROWS * 2)
        .map(|index| Vertex {
            position: Vec3::new(
                if index % 2 == 0 { 0.25 } else { -0.25 },
                (index / 2) as f32 * 4.0 / (ROWS - 1) as f32,
                0.0,
            ),
            normal: Vec3::NEG_Z,
            uv: Vec2::ZERO,
            tangent: Vec4::new(1.0, 0.0, 0.0, 1.0),
        })
        .collect();
    let weights = corners
        .iter()
        .map(|corner| {
            let upper = ((corner.position.y - 1.7) / 0.6).clamp(0.0, 1.0);
            VertexWeights {
                bones: [0, 1, 0, 0],
                weights: [1.0 - upper, upper, 0.0, 0.0],
            }
        })
        .collect();
    let indices: Vec<u32> = (0..ROWS as u32 - 1)
        .flat_map(|row| [0, 1, 3, 0, 3, 2].map(|corner| row * 2 + corner))
        .collect();
    let mut model = Model::default();
    let mut mesh = Submodel::new(
        "arm",
        Kind::Mesh(Geometry::new(corners, Some(indices)).expect("sound triangles")),
    );
    mesh.passes = Passes::Opaque;
    mesh.diffuse = Vec3::new(0.9, 0.1, 0.1);
    mesh.max_distance_squared = 1e8;
    let mesh = model.add(None, mesh);
    let lower = model.add(None, Submodel::new("lower", Kind::Group));
    let mut upper = Submodel::new("upper", Kind::Group);
    upper.transform = Mat4::from_translation(Vec3::Y * 2.0);
    let upper = model.add(Some(lower), upper);
    let mut rig = Rig::new(&model);
    let skeleton = rig.add_skeleton(&model, mesh, &[lower, upper]);
    rig.skins.push((mesh, Skin { skeleton, weights }));
    rig.clips.push(Clip {
        name: "nod".into(),
        duration: 1.0,
        parts: vec![ClipPart {
            rotation: TurnTrack::new(
                vec![0.0, 1.0],
                vec![
                    glam::Quat::IDENTITY,
                    // from up towards +x, the west, which is on the left
                    glam::Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2),
                ],
                false,
            ),
            ..ClipPart::new(upper, rig.rest()[upper.index()])
        }],
        ..Clip::default()
    });
    rig.release(&mut model);
    Rigged {
        model,
        rig,
        ..Rigged::default()
    }
}

/// Where the submodels are so many seconds into the clip.
fn posed(rigged: &Rigged, seconds: f64) -> Arc<[Mat4]> {
    let mut animator = Animator::default();
    assert!(animator.play(&rigged.rig, "nod", 0.0, Default::default()));
    let mut pose = Pose::new(&rigged.model);
    animator.apply(&rigged.rig, seconds, &mut pose);
    rigged
        .model
        .pose(&Default::default(), |id: SubmodelId| pose.motion(id))
        .into()
}

fn supplied(stage: &mut Stage, rigged: &Rigged) -> ModelId {
    let prepared = PreparedModel::rigged(rigged, &ModelMaterials::default(), &PrepareOptions::default());
    assert!(prepared.bends());
    stage.supply("arm", prepared)
}

const PLACE: DVec3 = DVec3::new(0.0, -2.0, 10.0);

fn frame(instances: &[Instance]) -> Frame<'_> {
    Frame {
        camera: north(),
        sky: noon(),
        instances,
        ..Frame::default()
    }
}

/// The red pixels: how many, and the middle of them.
fn red(picture: &Picture) -> (usize, Vec2) {
    let mut sum = Vec2::ZERO;
    let mut count = 0;
    for y in 0..picture.height {
        for x in 0..picture.width {
            if is_red(picture.pixel(x, y)) {
                sum += Vec2::new(x as f32, y as f32);
                count += 1;
            }
        }
    }
    (count, sum / count.max(1) as f32)
}

#[test]
fn an_arm_bends_as_its_clip_says() {
    let Some(mut stage) = Stage::new((200, 200), plain_settings()) else {
        return;
    };
    let rigged = arm();
    let model = supplied(&mut stage, &rigged);
    let shoot = |stage: &mut Stage, pose: Option<Arc<[Mat4]>>| {
        let instances = [Instance {
            pose,
            ..thing(1, model, at(PLACE.x, PLACE.y, PLACE.z))
        }];
        stage.shoot(&frame(&instances))
    };
    let rest = shoot(&mut stage, None);
    let begun = shoot(&mut stage, Some(posed(&rigged, 0.0)));
    let bent = shoot(&mut stage, Some(posed(&rigged, 1.0)));
    bent.save("bones bent");
    let ((many, straight), (also, half)) = (red(&rest), red(&bent));
    assert!(many > 800, "{many} pixels of the arm");
    assert!(rest.difference(&begun) <= 1, "at rest nothing bends");
    // 2 m of it lie to the west at a height of 2 m, which is where the camera looks
    assert!(also as f32 > many as f32 * 0.75, "{also} of {many} are left");
    assert!(
        half.x < straight.x - 8.0 && half.y > straight.y + 8.0,
        "{half} {straight}"
    );
    let scale = 200.0 / (2.0 * 10.0 * 22.5_f32.to_radians().tan());
    let end = (100.0 - 1.8 * scale) as usize;
    assert!(is_red(bent.pixel(end, 100)), "{:?}", bent.pixel(end, 100));
    assert!(!is_red(bent.pixel(100, (100.0 - 1.5 * scale) as usize)));
    // half of the way there it points up and aside
    let between = shoot(&mut stage, Some(posed(&rigged, 0.5)));
    let aside = (1.5 * scale * std::f32::consts::FRAC_1_SQRT_2) as usize;
    assert!(is_red(between.pixel(100 - aside, 100 - aside)));
}

#[test]
fn it_moves_in_the_picture_and_casts_its_shadow() {
    let Some(mut stage) = Stage::new((200, 200), plain_settings()) else {
        return;
    };
    let rigged = arm();
    let model = supplied(&mut stage, &rigged);
    let ground = stage.colour([150, 150, 150, 255]);
    let ground = stage.model("ground", floor(60.0), ground);
    let mut picture = |seconds: [f64; 2]| {
        for (number, seconds) in seconds.into_iter().enumerate() {
            let instances = [
                Instance {
                    pose: Some(posed(&rigged, seconds)),
                    ..thing(1, model, at(PLACE.x, PLACE.y, PLACE.z))
                },
                thing(2, ground, at(0.0, PLACE.y, 0.0)),
            ];
            if number == 0 {
                stage.shoot(&frame(&instances));
            } else {
                stage.draw(&frame(&instances));
            }
        }
        let scale = 200.0 / (2.0 * 10.0 * 22.5_f32.to_radians().tan());
        // the end of the arm half of the way down, and its foot
        let aside = (1.6 * scale * std::f32::consts::FRAC_1_SQRT_2) as usize;
        (
            stage.motion(100 - aside, 100 - aside),
            stage.motion(100, (100.0 + 1.5 * scale) as usize),
            stage.read(),
        )
    };
    let (end, foot, shot) = picture([0.45, 0.5]);
    assert!(foot.length() < 1e-4, "its foot stands still: {foot}");
    // it came from the upper right
    assert!(end.x > 0.003 && end.y < -0.003, "{end}");
    let (_, _, straight) = picture([0.0, 0.0]);
    shot.save("bones shadow");
    // the ground is lit but for the shadow, which lies elsewhere when the arm is bent
    let differs = (0..200 * 200)
        .filter(|index| {
            let (x, y) = (index % 200, index / 200);
            let (a, b) = (shot.pixel(x, y), straight.pixel(x, y));
            y > 105 && !is_red(a) && !is_red(b) && (a[1] - b[1]).abs() > 20
        })
        .count();
    assert!(differs > 20, "{differs} pixels of the shadow moved");
}

#[test]
fn many_bend_each_in_its_own_way() {
    let Some(mut stage) = Stage::new((320, 200), plain_settings()) else {
        return;
    };
    let rigged = arm();
    let model = supplied(&mut stage, &rigged);
    // another model with bones which comes later moves the weights of the first in their buffer
    let second = PreparedModel::rigged(&rigged, &ModelMaterials::default(), &PrepareOptions::default());
    let instances: Vec<Instance> = (0..5)
        .map(|number| Instance {
            pose: Some(posed(&rigged, f64::from(number) * 0.25)),
            ..thing(
                number as u64,
                model,
                at(6.0 - 3.0 * f64::from(number), -2.0, 14.0),
            )
        })
        .collect();
    let before = stage.shoot(&frame(&instances));
    let other = stage.supply("another arm", second);
    let after = stage.shoot(&frame(&instances));
    // the noise of the last step differs from frame to frame by one
    assert!(before.difference(&after) <= 1);
    let with: Vec<Instance> = instances
        .iter()
        .map(|instance| Instance {
            model: other,
            ..instance.clone()
        })
        .collect();
    assert!(before.difference(&stage.shoot(&frame(&with))) <= 1);
    // evicted and supplied again it is what it was
    stage.renderer.resources.model_missing(model);
    assert!(red(&stage.shoot(&frame(&instances))).0 == 0);
    supplied(&mut stage, &rigged);
    assert!(before.difference(&stage.shoot(&frame(&instances))) <= 1);
}

#[test]
fn corners_of_a_lamp_are_seen_while_it_is_lit() {
    let Some(mut stage) = Stage::new((200, 200), plain_settings()) else {
        return;
    };
    let mut rigged = arm();
    let mesh = rigged.rig.skins[0].0;
    // the upper quarter shines when slot 3 is lit, the lowest when it is dark
    let corners = (0..ROWS * 2)
        .map(|index| match index / 2 {
            row if row >= 18 => LightVertex::Lit(3),
            row if row < 6 => LightVertex::Dark(3),
            _ => LightVertex::Always,
        })
        .collect();
    rigged.light_vertices.push((mesh, corners));
    let prepared = PreparedModel::rigged(&rigged, &ModelMaterials::default(), &PrepareOptions::default());
    let states = [false, true].map(|lit| {
        let mut states = Vec::new();
        prepared.light(3, lit, &mut states);
        prepared.light(4, lit, &mut states);
        assert_eq!(
            states.len(),
            2,
            "one part for the lamp when it is lit, one when it is dark"
        );
        Arc::from(states)
    });
    let model = stage.supply("lamp", prepared);
    let mut shoot = |states: Option<&Arc<[frame::SubmodelState]>>| {
        let mut instance = thing(1, model, at(PLACE.x, PLACE.y, PLACE.z));
        if let Some(states) = states {
            instance.states = Arc::clone(states);
        }
        let picture = stage.shoot(&frame(&[instance]));
        [140, 100, 60].map(|y| is_red(picture.pixel(100, y)))
    };
    assert_eq!(shoot(None), [true, true, false], "dark unless it is said");
    assert_eq!(shoot(Some(&states[0])), [true, true, false]);
    assert_eq!(shoot(Some(&states[1])), [false, true, true]);
}
