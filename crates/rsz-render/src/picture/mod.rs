// SPDX-License-Identifier: MPL-2.0
//! What is worked out from the picture itself: ambient occlusion, reflections of the scene, motion blur, and which things are hidden
//! behind others.
//!
//! Nothing of it is there yet. The surfaces ask `shaders/picture/surface.wgsl` once
//! [`Switches::OCCLUSION`](crate::effects::Switches) or `REFLECTIONS` is on; the lists of what is drawn ask [`Occluders`].

use std::marker::PhantomData;

use glam::Vec3;

use crate::effects::Effect;
use crate::settings::Quality;
#[cfg(test)]
use crate::shaders::Program;

/// How much is worked out from the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureSettings {}

impl PictureSettings {
    /// Those of a level of quality.
    pub fn of(_quality: Quality) -> Self {
        Self {}
    }

    /// With each number in the range the effects take.
    pub(crate) fn checked(self) -> Self {
        self
    }
}

impl Default for PictureSettings {
    fn default() -> Self {
        Self::of(Quality::default())
    }
}

/// What the application says about it in a frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct PictureInput<'a> {
    #[doc(hidden)]
    pub nothing: PhantomData<&'a ()>,
}

/// The effects.
#[derive(Debug, Default)]
pub(crate) struct Picture {
    occluders: Occluders,
}

impl Picture {
    /// What was found to hide other things.
    pub fn occluders(&self) -> &Occluders {
        &self.occluders
    }
}

impl Effect for Picture {
    fn name(&self) -> &'static str {
        "picture"
    }
}

/// Things which hide other things from the camera.
#[derive(Debug, Default)]
pub(crate) struct Occluders;

impl Occluders {
    /// Whether nothing is seen of what is in a ball. The place is from the camera. It is asked for each thing in the view and then for
    /// each part of it, thousands of times in a frame.
    pub fn hides(&self, _centre: Vec3, _radius: f32) -> bool {
        false
    }
}

/// The programs of this effect, for the tests which check them all.
#[cfg(test)]
pub(crate) const PROGRAMS: &[Program] = &[];
