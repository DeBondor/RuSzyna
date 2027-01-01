// SPDX-License-Identifier: MPL-2.0
//! What is played, seen with a headset: both eyes at once, and a hand which points from wherever it is.

use rsz_core::Pose;
use rsz_core::glam::{DQuat, DVec3};
use rsz_input::xr::ControllerRay;
use rsz_render::{Camera, ExtraView, EyeInput, Renderer, Stats, Target, ViewTarget};

use super::views::Also;
use super::{HAND, Picture, Play};
use crate::camera::Shot;
use crate::xr::room::Glass;

/// The number of the picture of the right eye ([`ExtraView::id`]).
const RIGHT: u64 = 0x5_2157;

/// The two pictures of a headset.
#[derive(Clone, Copy, Debug)]
pub struct BothEyes<'a> {
    /// In the world, the left one first.
    pub cameras: [Camera; 2],
    /// What the lenses hide and what stands in the room, for each.
    pub inputs: [EyeInput<'a>; 2],
    /// What the left one is drawn into.
    pub left: Target<'a>,
    /// What the right one is drawn into.
    pub right: Target<'a>,
}

/// What a ray of a controller meets first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Met {
    /// A screen of a cab, which took the touch.
    Screen,
    /// A control of a cab, by the name its `.mmd` has for it.
    Control(String),
    /// Nothing a hand does something with from the seat.
    Nothing,
}

impl Play {
    /// Where the eyes are without a headset, level with the ground: the seat of whoever wears one. Only the way the body is turned is kept of
    /// the camera, for the head turns by itself (`opengl46renderer.cpp` does so with `pCamera.Angle`).
    pub fn seat(&self) -> Pose {
        let right = self.shot.rotation * DVec3::X;
        Pose {
            position: self.shot.position,
            rotation: DQuat::from_rotation_y((-right.z).atan2(right.x)),
        }
    }

    /// How the player with a headset looks at the interface and where they point, as seen from the seat. `None` without a headset.
    pub fn set_glass(&mut self, glass: Option<Glass>) {
        self.glass = glass;
    }

    /// Nearer than this nothing is drawn, metres.
    pub fn nearest(&self) -> f32 {
        if self.shot.inside.is_some() {
            Self::NEAREST.0
        } else {
            Self::NEAREST.1
        }
    }

    /// How far away the thing is the player points at, as it was found last, metres.
    pub fn picked_distance(&self) -> Option<f64> {
        self.picked.as_ref().map(|picked| picked.distance)
    }

    /// What is under the ray of a controller, given as seen from the seat, within the reach of a hand. With `touches` a screen takes it as a
    /// touch. Only whoever is at the controls has them.
    pub fn meet(&mut self, ray: &ControllerRay, touches: bool) -> Met {
        let ray = ray.in_world(&self.seat());
        if !(self.scene.drives || self.scene.stands) {
            return Met::Nothing;
        }
        if touches && self.touch_along(ray.origin, ray.direction) {
            return Met::Screen;
        }
        self.control_along(ray.origin, ray.direction, HAND)
            .map_or(Met::Nothing, Met::Control)
    }

    /// Where the player points from, and the way: with a controller, or from the eyes.
    pub(super) fn pointing(&self) -> (DVec3, DVec3) {
        match &self.glass {
            Some(glass) => {
                let glass = glass.in_world(&self.seat());
                (glass.from, glass.way)
            }
            None => (self.eye_of_picture().0, self.aim()),
        }
    }

    /// The camera the interface is laid over: its place, how it is turned, the half of its height and where its middle is 1 m ahead, and its
    /// width by its height.
    pub(super) fn flat(&self) -> Glass {
        match &self.glass {
            Some(glass) => glass.in_world(&self.seat()),
            None => Glass {
                eye: self.eye_of_picture().0,
                head: self.shot.rotation,
                rotation: self.eye_of_picture().1,
                half: self.half,
                shift: self.shift,
                aspect: self.aspect,
                from: self.shot.position,
                way: DVec3::NEG_Z,
            },
        }
    }

    /// Where the ears are, and how they are turned.
    pub(super) fn ears(&self) -> Shot {
        let flat = self.flat();
        Shot {
            position: flat.eye,
            rotation: flat.head,
            ..self.shot
        }
    }

    /// Draws the last scene for both eyes of a headset.
    pub fn draw_eyes(&mut self, renderer: &mut Renderer, both: &BothEyes<'_>, seconds: f64) -> Stats {
        self.draw_as(renderer, &both.left, (1.0, None), seconds, Also::Eyes(both))
    }
}

impl BothEyes<'_> {
    /// Draws both, of a picture which is made for the left one but for its camera.
    pub(super) fn render(&self, renderer: &mut Renderer, picture: Picture<'_>) -> Stats {
        let picture = Picture {
            camera: self.cameras[0],
            eye: self.inputs[0],
            ..picture
        };
        let mut right = ExtraView::new(RIGHT, self.cameras[1], ViewTarget::Picture(self.right));
        // the same light for both, or they would fight
        right.own_exposure = false;
        right.cut = picture.cut;
        right.eye = self.inputs[1];
        renderer.render_views(&picture, &self.left, &[right])
    }
}
