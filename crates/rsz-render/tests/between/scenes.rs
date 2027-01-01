// SPDX-License-Identifier: MPL-2.0
//! More scenes which move: what is behind a pane, the land seen from a cab, and shadows alone.

use glam::{DVec3, Vec2};
use rsz_render::frame::{Frame, Instance};
use rsz_render::*;

use crate::common::*;
use crate::subjects::{Subject, World};

/// All scenes a made picture is judged in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    /// One of those of the upscaler.
    Of(Subject),
    /// A train behind a pane which stands on the screen, with things on it.
    Glass,
    /// The wires and the land from a cab: its desk and its window frame stay where they are on the screen, all else rushes by.
    Cab,
    /// Shadows of things out of sight which run over land that stands still: nothing tells how they move.
    Shadow,
}

/// Those in which everything that moves is told.
pub const SCENES: [Scene; 6] = [
    Scene::Of(Subject::Wires),
    Scene::Of(Subject::Fence),
    Scene::Of(Subject::Train),
    Scene::Of(Subject::Rain),
    Scene::Glass,
    Scene::Cab,
];

/// The things of a scene.
pub struct Moving {
    scene: Scene,
    world: World,
    /// What goes along with the camera.
    near: Vec<(ModelId, DVec3)>,
}

impl Moving {
    pub fn new(stage: &mut Stage, scene: Scene) -> Self {
        let subject = match scene {
            Scene::Of(subject) => subject,
            Scene::Glass => Subject::Train,
            Scene::Cab => Subject::Wires,
            Scene::Shadow => Subject::Fence,
        };
        let world = World::new(stage, subject);
        let near = match scene {
            Scene::Of(_) => Vec::new(),
            Scene::Shadow => {
                let roof = {
                    let dark = stage.colour([60, 62, 66, 255]);
                    stage.model("roof", floor(2.0), dark)
                };
                (0..8)
                    .map(|index| (roof, DVec3::new(f64::from(index) * -9.0, 25.0, 0.0)))
                    .collect()
            }
            Scene::Glass => {
                let pane = stage.plate(Vec2::new(1.1, 0.5), [150, 190, 210, 90]);
                let dirt = stage.plate(Vec2::new(0.05, 0.03), [70, 60, 50, 200]);
                let mut near = vec![(pane, DVec3::new(0.0, 0.0, 1.5))];
                near.extend((0..12).map(|index| {
                    let (column, row) = (f64::from(index % 4), f64::from(index / 4));
                    (dirt, DVec3::new(column * 0.45 - 0.7, row * 0.28 - 0.3, 1.45))
                }));
                near
            }
            Scene::Cab => {
                let desk = stage.plate(Vec2::new(2.0, 0.35), [55, 60, 58, 255]);
                let post = stage.plate(Vec2::new(0.06, 1.2), [40, 42, 44, 255]);
                let dial = stage.plate(Vec2::new(0.07, 0.07), [225, 225, 210, 255]);
                let mut near = vec![
                    (desk, DVec3::new(0.0, -0.75, 1.0)),
                    (post, DVec3::new(0.5, 0.0, 1.1)),
                    (post, DVec3::new(-0.5, 0.0, 1.1)),
                ];
                near.extend(
                    (0..5).map(|index| (dial, DVec3::new(f64::from(index) * 0.2 - 0.4, -0.45, 0.98))),
                );
                near
            }
        };
        Self { scene, world, near }
    }

    /// The frame at a time.
    pub fn with<R>(&self, time: f64, cut: bool, then: impl FnOnce(&Frame<'_>) -> R) -> R {
        self.world.with(time, cut, |frame| {
            if let Scene::Of(_) = self.scene {
                return then(frame);
            }
            if self.scene == Scene::Shadow {
                let mut instances = frame.instances.to_vec();
                instances.extend(self.near.iter().zip(0_u64..).map(|((model, place), index)| {
                    Instance::new(1000 + index, *model, at(place.x + 15.0 * time, place.y, place.z))
                }));
                return then(&Frame {
                    camera: Camera::looking_at(DVec3::new(0.0, 3.0, 0.0), DVec3::new(0.0, 0.0, 12.0)),
                    instances: &instances,
                    ..*frame
                });
            }
            let camera = frame.camera;
            let mut instances = frame.instances.to_vec();
            instances.extend(self.near.iter().zip(0_u64..).map(|((model, place), index)| {
                // the camera looks to its own -z, and what it has before it was written as if that were z
                let here = glam::DMat4::from_rotation_translation(camera.rotation, camera.position)
                    * glam::DMat4::from_rotation_y(std::f64::consts::PI)
                    * at(place.x, place.y, place.z);
                Instance::new(1000 + index, *model, here)
            }));
            then(&Frame {
                instances: &instances,
                ..*frame
            })
        })
    }
}
