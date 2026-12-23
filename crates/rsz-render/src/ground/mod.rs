// SPDX-License-Identifier: MPL-2.0
//! What lies on the ground and on things: snow with the marks of wheels and feet, puddles, ice, and the water of lakes and rivers.
//!
//! There is a plain cover by the weather alone, and plain water (`shaders/ground/plain.wgsl`, `water.wgsl`). For more the surfaces ask
//! `surface.wgsl` and `lake.wgsl` there once [`Switches`](crate::effects::Switches) `GROUND` or `LAKE` is on.

use std::marker::PhantomData;

use crate::effects::Effect;
use crate::settings::Quality;
#[cfg(test)]
use crate::shaders::Program;

/// What lies on the ground and on things.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundSettings {}

impl GroundSettings {
    /// Those of a level of quality.
    pub fn of(_quality: Quality) -> Self {
        Self {}
    }

    /// With each number in the range the effects take.
    pub(crate) fn checked(self) -> Self {
        self
    }
}

impl Default for GroundSettings {
    fn default() -> Self {
        Self::of(Quality::default())
    }
}

/// What the application says about it in a frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct GroundInput<'a> {
    #[doc(hidden)]
    pub nothing: PhantomData<&'a ()>,
}

/// The effects.
#[derive(Debug, Default)]
pub(crate) struct Ground {}

impl Effect for Ground {
    fn name(&self) -> &'static str {
        "ground"
    }
}

/// The programs of this effect, for the tests which check them all.
#[cfg(test)]
pub(crate) const PROGRAMS: &[Program] = &[];
